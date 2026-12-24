//! `DictionaryReader` — TKDB mmap reader.
//!
//! Binary format (little-endian; canonical spec: `docs/engine/binary-format.md`):
//!     Header: "TKDB" (4) || version u32 || count u32 || build_ts u32   (16 bytes)
//!     Offset table: count × u32 (absolute byte offset to each record)
//!     Records: bitmask u16 || frequency u32 || hanzi_len u8 || tl_len u8
//!              || syllable_count u8 || kautian_subtag u16 || walker_cost u16
//!              || hanji || tl
//!
//! `syllable_count` is the number of TL syllables in the entry, range 1..=4
//! (capped by `MAX_SYLLABLES` at builder side). `kautian_subtag` (v3) is the
//! per-row kautian subcollection provenance (0 for non-kautian rows).
//! `walker_cost` (v4) is the walker model's −ln p in milli-nats
//! (`dictionary/build/walker_lm.py`).
//!
//! `lookup` accesses by 1-based rowid. `passes_filter` is the 4-layer
//! (variant excl → khiin excl → kautian-subcollection gate → source-OR)
//! filter. dev (bit 10) is a normal toggleable source in the source-OR
//! mask (dictionary-supplement-file toggle, default on), no longer an unconditional floor.

use mmap_host::MmapHandle;

use crate::error::LexiconError;

const MAGIC: &[u8; 4] = b"TKDB";
const HEADER_SIZE: usize = 16;
const SUPPORTED_VERSION: u32 = 4;
/// bitmask(2) + frequency(4) + hanzi_len(1) + tl_len(1) + syllable_count(1)
/// + kautian_subtag(2) + walker_cost(2).
const RECORD_FIXED_PREFIX: usize = 13;

/// `DictionaryRecord::walker_cost` of a record that is not a dictionary word
/// (a learned phrase): no corpus probability, so the walker's user-entry cost
/// cap prices it (E1 plan D2). Defined by the sort that orders on it.
pub use ranking::WALKER_COST_UNPRICED;

/// Bit positions for the 12-source bitmask. Mirrors
/// `dictionary/common/source_bits.py::SOURCE_BITS` (positions 0-11) +
/// `IS_VARIANT_BIT` at bit 12. Drift causes silent filter divergence.
pub const KAUTIAN_BIT: u16 = 1 << 0;
pub const KHIIN_BIT: u16 = 1 << 9;
pub const VARIANT_BIT: u16 = 1 << 12;

/// kautian subcollection subtag (dictionary.bin v3) — a SEPARATE u16 per
/// record (NOT part of `bitmask`) recording which subcollections a kautian
/// row belongs to. Mirrors
/// `dictionary/common/source_bits.py::encode_kautian_subtag`: bit 0 = main,
/// bits 1..=10 = accent_mask (10 dialect columns), bit 11 = name, bit 12 =
/// alt_reading (又唸作); bits 13-15 reserved. Reserved bits are masked off on
/// read so a future writer cannot corrupt the filter AND.
pub const KAUTIAN_SUBTAG_USED_MASK: u16 = (1 << (KAUTIAN_SUBTAG_ALT_READING_BIT + 1)) - 1;
/// Subtag bit positions (mirror `source_bits.py::KAUTIAN_SUBTAG_*`). The
/// ENCODE side (`dictionary_filters::compute_filters`) packs the wire enable
/// mask from these so the subcollection bit layout lives in Rust only.
pub const KAUTIAN_SUBTAG_MAIN_BIT: u16 = 0;
pub const KAUTIAN_SUBTAG_ACCENT_SHIFT: u16 = 1;
pub const KAUTIAN_SUBTAG_ACCENT_COUNT: usize = 10;
pub const KAUTIAN_SUBTAG_NAME_BIT: u16 = 11;
pub const KAUTIAN_SUBTAG_ALT_READING_BIT: u16 = 12;

/// Wire layout: the user's kautian subcollection ENABLE bits ride the high
/// region of `enabled_sources_bitmask` (u32). bit 13 = active sentinel — when
/// 0 the engine SKIPS subcollection gating entirely (legacy / pre-UI default
/// = all subcollections on, zero behaviour change). bits 14..=26 = enable mask
/// in the SAME 13-bit layout as the subtag, so the filter test is one AND.
/// `u32::MAX` (the all-enabled sentinel) also carries bit 13 set; a real
/// platform mask (Phase 3 `compute_filters`) sets bit 13 + the 13 bits
/// explicitly and MUST never equal `u32::MAX`.
pub const WIRE_KAUTIAN_SUBCOLL_ACTIVE_BIT: u32 = 1 << 13;
pub const WIRE_KAUTIAN_SUBCOLL_SHIFT: u32 = 14;
pub const WIRE_KAUTIAN_SUBCOLL_MASK: u32 = KAUTIAN_SUBTAG_USED_MASK as u32;

/// Hakfa fork (客源翠企盤): lect code (腔) in the kautian subtag's reserved top bits,
/// 13-15 (1 = 四縣, 2 = 海陸, …; 0 = no lect, matches every lect). See `docs/hakfa/lect.md`.
/// It is NOT part of `KAUTIAN_SUBTAG_USED_MASK`, so it can never reach the subcollection AND.
pub const KAUTIAN_SUBTAG_LECT_SHIFT: u16 = 13;
/// Hakfa fork: Raoping sub-dialect variant bits in the kautian subtag (upstream accent slots 1 & 2).
/// Shown only while the corresponding sub-toggle (`Filter.zhuolan` / `Filter.taoyuan`) is on.
/// A shared Zhuolan+Taoyuan (`卓桃`) record sets both bits and passes when either toggle is on.
pub const KAUTIAN_SUBTAG_ZHUOLAN_BIT: u16 = 1;
pub const KAUTIAN_SUBTAG_TAOYUAN_BIT: u16 = 2;
pub const KAUTIAN_SUBTAG_RAOPING_MASK: u16 =
    (1 << KAUTIAN_SUBTAG_ZHUOLAN_BIT) | (1 << KAUTIAN_SUBTAG_TAOYUAN_BIT);
/// Hakfa fork: Zhuolan / Taoyuan wire bits ride bits 25 and 26 when kautian subcollection gating
/// is inactive (`WIRE_KAUTIAN_SUBCOLL_ACTIVE_BIT == 0`) or `u32::MAX`.
pub const WIRE_ZHUOLAN_BIT: u32 = 1 << 25;
pub const WIRE_TAOYUAN_BIT: u32 = 1 << 26;
/// Hakfa fork: a record that carries a lect (non-zero) and this subtag bit is a Meinong reading
/// of South Sixian (美濃), shown only while the Meinong switch is on (`Filter.meinong`, wire bit
/// 30). The bit is the upstream accent slot 3, which no Hakfa record uses otherwise.
pub const KAUTIAN_SUBTAG_MEINONG_BIT: u16 = 3;
pub const WIRE_MEINONG_BIT: u32 = 1 << 30;
pub const KAUTIAN_SUBTAG_LECT_MASK: u16 = 0b111 << KAUTIAN_SUBTAG_LECT_SHIFT;
/// Hakfa fork: the wanted lect rides wire bits 27-29 of `enabled_sources_bitmask`
/// (0 = all lects, the pre-lect behaviour; the `u32::MAX` sentinel also means all).
pub const WIRE_LECT_SHIFT: u32 = 27;
pub const WIRE_LECT_MASK: u32 = 0b111;

#[derive(Debug, Clone)]
pub struct DictionaryRecord {
    // Source-attribution bitmask (13 bits: 12 source bits + the variant-marker bit).
    pub bitmask: u16,
    // Selection frequency, used for candidate ranking (DESC).
    pub frequency: u32,
    // Optional — some syllables have no corresponding Hanji.
    pub hanji: Option<String>,
    pub tl: String,
    // Number of TL syllables in this key (1..=4).
    pub syllable_count: u8,
    pub kautian_subtag: u16,
    // Walker model cost, −ln p × 1000 (milli-nats) of this record's
    // `(hanji, tl_num)` in the segmented corpus; priced by the walker from E1 P3.
    pub walker_cost: u16,
}

pub struct DictionaryReader {
    handle: MmapHandle,
    record_count: u32,
    build_timestamp: u32,
    /// Hakfa fork: every record's lect code (subtag bits 13-15), indexed by `rowid - 1`; built once,
    /// on the first [`Self::lect_of`]. One byte per record, so a prefix scan can tell a row's lect
    /// without reading the record.
    lect_table: std::sync::OnceLock<Box<[u8]>>,
}

impl std::fmt::Debug for DictionaryReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DictionaryReader")
            .field("record_count", &self.record_count)
            .field("build_timestamp", &self.build_timestamp)
            .finish()
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Filter {
    /// All variant entries excluded when false.
    pub variant: bool,
    /// Khiin source excluded when false.
    pub khiin: bool,
    /// All sources enabled when true (skips per-source mask check).
    pub all_enabled: bool,
    /// Per-source enable bitmask (12 bits, low-order = source bit).
    pub enabled_mask: u16,
    /// kautian subcollection filtering active (wire bit 13). False ⇒ skip the
    /// subcollection gate entirely (legacy / all-on, zero behaviour change).
    pub kautian_subcoll_active: bool,
    /// Enabled kautian subcollections — 13-bit mask, SAME layout as the record
    /// subtag (main | accent[10] | name | alt_reading).
    pub kautian_subcoll_mask: u16,
    /// Hakfa fork: wanted lect code (wire bits 27-29). 0 = every lect passes.
    /// A record with lect 0 passes any lect, so non-Hakfa dictionaries are unaffected.
    pub lect: u8,
    /// Hakfa fork: Meinong readings pass (wire bit 30). `u32::MAX` also means yes.
    pub meinong: bool,
    /// Hakfa fork: Raoping Zhuolan / Taoyuan sub-dialect readings pass (wire bits 25 / 26 when
    /// kautian subcollection gating is inactive, or `u32::MAX`).
    pub zhuolan: bool,
    pub taoyuan: bool,
}

impl Filter {
    /// Decode a single 32-bit `enabled_sources_bitmask` (the wire format
    /// both platforms send) into the 3-axis filter. Variant + khiin gates
    /// ride bits 12 + 9 of the same mask; bits 0..=11 carry per-source
    /// enables. `u32::MAX` is the "all sources enabled" sentinel that
    /// short-circuits the per-source mask check inside
    /// [`DictionaryReader::passes_filter`].
    /// Pinned by `INVARIANT_LEX_FILTER_BITMASK` (audit §4); the layout
    /// must stay byte-identical to the platform encoder.
    pub fn from_enabled_bitmask(enabled_sources_bitmask: u32) -> Self {
        let all_enabled = enabled_sources_bitmask == u32::MAX;
        let kautian_subcoll_active =
            (enabled_sources_bitmask & WIRE_KAUTIAN_SUBCOLL_ACTIVE_BIT) != 0;
        let hakfa_raoping_wire = all_enabled || !kautian_subcoll_active;
        Self {
            variant: (enabled_sources_bitmask & (1 << 12)) != 0,
            khiin: (enabled_sources_bitmask & (1 << 9)) != 0,
            all_enabled,
            enabled_mask: (enabled_sources_bitmask & 0x0FFF) as u16,
            kautian_subcoll_active,
            kautian_subcoll_mask: ((enabled_sources_bitmask >> WIRE_KAUTIAN_SUBCOLL_SHIFT)
                & WIRE_KAUTIAN_SUBCOLL_MASK) as u16,
            meinong: (enabled_sources_bitmask & WIRE_MEINONG_BIT) != 0,
            zhuolan: hakfa_raoping_wire && (enabled_sources_bitmask & WIRE_ZHUOLAN_BIT) != 0,
            taoyuan: hakfa_raoping_wire && (enabled_sources_bitmask & WIRE_TAOYUAN_BIT) != 0,
            lect: if all_enabled {
                0
            } else {
                ((enabled_sources_bitmask >> WIRE_LECT_SHIFT) & WIRE_LECT_MASK) as u8
            },
        }
    }
}

impl DictionaryReader {
    pub fn open(path: &std::path::Path) -> Result<Self, LexiconError> {
        let handle = MmapHandle::open_readonly(path).map_err(|source| LexiconError::Mmap {
            path: path.display().to_string(),
            source,
        })?;
        let bytes = handle.as_slice();
        if bytes.len() < HEADER_SIZE {
            return Err(LexiconError::InvalidBinary(format!(
                "dictionary.bin: file too small ({} < {})",
                bytes.len(),
                HEADER_SIZE
            )));
        }
        if &bytes[..4] != MAGIC {
            return Err(LexiconError::InvalidBinary(
                "dictionary.bin: TKDB magic mismatch".into(),
            ));
        }
        let version = u32::from_le_bytes(bytes[4..8].try_into().expect("4 bytes"));
        if version != SUPPORTED_VERSION {
            let detail = if (1..SUPPORTED_VERSION).contains(&version) {
                format!(
                    "dictionary.bin: unsupported version {version} (expected {SUPPORTED_VERSION}; \
                     v1/v2/v3→v4 binary layouts are not compatible — rebuild dictionary.bin via \
                     `make dict` then redeploy artifacts in lockstep)"
                )
            } else {
                format!(
                    "dictionary.bin: unsupported version {version} (expected {SUPPORTED_VERSION})"
                )
            };
            return Err(LexiconError::InvalidBinary(detail));
        }
        let count = u32::from_le_bytes(bytes[8..12].try_into().expect("4 bytes"));
        let build_timestamp = u32::from_le_bytes(bytes[12..16].try_into().expect("4 bytes"));

        let min_size = HEADER_SIZE + (count as usize) * 4;
        if bytes.len() < min_size {
            return Err(LexiconError::InvalidBinary(format!(
                "dictionary.bin: offset table truncated ({} < {})",
                bytes.len(),
                min_size
            )));
        }
        Ok(Self {
            handle,
            record_count: count,
            build_timestamp,
            lect_table: std::sync::OnceLock::new(),
        })
    }

    /// Hakfa fork: the lect code of record `rowid` (0 = no lect, matches every lect; also 0 for an
    /// unreadable rowid, so the full record check decides). Reads two bytes of the record header,
    /// once per record for the life of the reader — not the record itself — so a prefix scan over
    /// tens of thousands of rows can drop the other lects' rows before it counts or hydrates them.
    pub fn lect_of(&self, rowid: u32) -> u8 {
        let table = self.lect_table.get_or_init(|| {
            let bytes = self.handle.as_slice();
            (0..self.record_count as usize)
                .map(|idx| {
                    let offset_pos = HEADER_SIZE + idx * 4;
                    let Some(offset) = bytes
                        .get(offset_pos..offset_pos + 4)
                        .map(|b| u32::from_le_bytes(b.try_into().expect("4 bytes")) as usize)
                    else {
                        return 0;
                    };
                    // bitmask(2) + frequency(4) + hanzi_len + tl_len + syllable_count, then the subtag.
                    let subtag_pos = offset + 9;
                    bytes
                        .get(subtag_pos..subtag_pos + 2)
                        .map(|b| {
                            (u16::from_le_bytes(b.try_into().expect("2 bytes"))
                                >> KAUTIAN_SUBTAG_LECT_SHIFT) as u8
                        })
                        .unwrap_or(0)
                })
                .collect()
        });
        rowid
            .checked_sub(1)
            .and_then(|idx| table.get(idx as usize).copied())
            .unwrap_or(0)
    }

    pub fn record_count(&self) -> u32 {
        self.record_count
    }

    pub fn build_timestamp(&self) -> u32 {
        self.build_timestamp
    }

    /// Read a record by 1-based rowid. Returns `None` if rowid is out of
    /// range or the record bytes are malformed.
    pub fn record(&self, rowid: u32) -> Option<DictionaryRecord> {
        if rowid == 0 || rowid > self.record_count {
            return None;
        }
        let bytes = self.handle.as_slice();
        let idx = (rowid - 1) as usize;
        let offset_pos = HEADER_SIZE + idx * 4;
        let record_offset =
            u32::from_le_bytes(bytes[offset_pos..offset_pos + 4].try_into().ok()?) as usize;
        let record_end = if (idx + 1) < (self.record_count as usize) {
            let next_pos = HEADER_SIZE + (idx + 1) * 4;
            u32::from_le_bytes(bytes[next_pos..next_pos + 4].try_into().ok()?) as usize
        } else {
            bytes.len()
        };
        if record_end <= record_offset
            || record_end > bytes.len()
            || record_offset + RECORD_FIXED_PREFIX > record_end
        {
            return None;
        }
        let mut pos = record_offset;
        let bitmask = u16::from_le_bytes(bytes[pos..pos + 2].try_into().ok()?);
        pos += 2;
        let frequency = u32::from_le_bytes(bytes[pos..pos + 4].try_into().ok()?);
        pos += 4;
        let hanzi_len = bytes[pos] as usize;
        pos += 1;
        let tl_len = bytes[pos] as usize;
        pos += 1;
        let syllable_count = bytes[pos];
        pos += 1;
        // v3: kautian subcollection subtag (2 bytes). The RECORD_FIXED_PREFIX
        // bound checked above guarantees these 2 bytes are in range. Bits 13-15
        // carry the Hakfa lect code (KAUTIAN_SUBTAG_LECT_MASK); they are kept
        // here but can never reach the subcollection AND (its mask is 13 bits).
        let kautian_subtag = u16::from_le_bytes(bytes[pos..pos + 2].try_into().ok()?)
            & (KAUTIAN_SUBTAG_USED_MASK | KAUTIAN_SUBTAG_LECT_MASK);
        pos += 2;
        // v4: walker cost (2 bytes), inside the same RECORD_FIXED_PREFIX bound.
        let walker_cost = u16::from_le_bytes(bytes[pos..pos + 2].try_into().ok()?);
        pos += 2;
        if pos + hanzi_len + tl_len > record_end {
            return None;
        }
        let hanji = if hanzi_len == 0 {
            None
        } else {
            std::str::from_utf8(&bytes[pos..pos + hanzi_len])
                .ok()
                .map(str::to_string)
        };
        if hanzi_len > 0 && hanji.is_none() {
            return None;
        }
        pos += hanzi_len;
        let tl = std::str::from_utf8(&bytes[pos..pos + tl_len])
            .ok()?
            .to_string();

        Some(DictionaryRecord {
            bitmask,
            frequency,
            hanji,
            tl,
            syllable_count,
            kautian_subtag,
            walker_cost,
        })
    }

    /// kautian subcollection gate (DD6) — the SINGLE source of truth for both
    /// the filter (below) and the emitted `source_bitmask` (ranking tier) at
    /// every call site. When subcollection filtering is active AND this is a
    /// kautian-source row, the kautian bit (bit 0) is CLEARED unless at least
    /// one of the row's subcollections (main / accent / name / alt_reading) is enabled. Other
    /// source bits are never touched, so a multi-source row stays visible via
    /// its other sources and inherits the other source's ranking tier. Rows
    /// without the kautian bit, and the legacy/all-on case (`!active`), pass
    /// through unchanged.
    pub fn effective_source_bitmask(
        record_bitmask: u16,
        record_subtag: u16,
        filter: &Filter,
    ) -> u16 {
        if !filter.kautian_subcoll_active || (record_bitmask & KAUTIAN_BIT) == 0 {
            return record_bitmask;
        }
        if (record_subtag & filter.kautian_subcoll_mask) != 0 {
            record_bitmask
        } else {
            record_bitmask & !KAUTIAN_BIT
        }
    }

    /// Filter: variant exclusion → khiin exclusion → kautian subcollection gate
    /// → source-OR. `record_subtag` is `DictionaryRecord.kautian_subtag`
    /// (0 for non-kautian rows). The source-OR runs on the
    /// [`Self::effective_source_bitmask`] so a fully-disabled kautian row drops
    /// only its kautian contribution. dev (bit 10) is carried in
    /// `enabled_mask` like any other source.
    pub fn passes_filter(record_bitmask: u16, record_subtag: u16, filter: &Filter) -> bool {
        if !filter.variant && (record_bitmask & VARIANT_BIT) != 0 {
            return false;
        }
        if !filter.khiin && (record_bitmask & KHIIN_BIT) != 0 {
            return false;
        }
        // Hakfa fork: Meinong readings (a Hakfa record with the Meinong subtag bit) only while on.
        if !filter.meinong
            && (record_subtag & KAUTIAN_SUBTAG_LECT_MASK) != 0
            && (record_subtag & (1 << KAUTIAN_SUBTAG_MEINONG_BIT)) != 0
        {
            return false;
        }
        // Hakfa fork: Raoping sub-dialect readings (Zhuolan / Taoyuan / shared Zhuotao) pass only
        // when at least one of the record's Raoping variant bits is enabled.
        if (record_subtag & KAUTIAN_SUBTAG_LECT_MASK) != 0
            && (record_subtag & KAUTIAN_SUBTAG_RAOPING_MASK) != 0
        {
            let enabled_raoping = (if filter.zhuolan {
                1u16 << KAUTIAN_SUBTAG_ZHUOLAN_BIT
            } else {
                0
            }) | (if filter.taoyuan {
                1u16 << KAUTIAN_SUBTAG_TAOYUAN_BIT
            } else {
                0
            });
            if (record_subtag & enabled_raoping) == 0 {
                return false;
            }
        }
        // Hakfa fork: lect gate. A record with lect 0 (non-Hakfa data) matches every lect.
        if filter.lect != 0 {
            let record_lect = (record_subtag >> KAUTIAN_SUBTAG_LECT_SHIFT) as u8;
            if record_lect != 0 && record_lect != filter.lect {
                return false;
            }
        }
        if filter.all_enabled {
            return true;
        }
        let effective = Self::effective_source_bitmask(record_bitmask, record_subtag, filter);
        // dev (bit 10) is a normal toggleable source carried in `enabled_mask`
        // — no longer an unconditional floor (dictionary-supplement-file toggle, default on).
        (effective & filter.enabled_mask) != 0
    }
}

#[cfg(test)]
mod tests {
    //! kautian subcollection filter (v3) — pure-logic acceptance matrix
    //! driving `from_enabled_bitmask` / `effective_source_bitmask` /
    //! `passes_filter` via hand-built wire masks. Binary-layout round-trip
    //! lives in `tests/dictionary_reader_v4.rs`.
    use super::*;

    const TAIGITV: u16 = 1 << 1;

    // subtag / wire-subcoll shared 13-bit layout: bit 0 = main,
    // bits 1..=10 = accent, bit 11 = name, bit 12 = alt_reading.
    const SUB_MAIN: u16 = 1 << 0;
    const SUB_NAME: u16 = 1 << 11;
    fn sub_accent(i: u16) -> u16 {
        1u16 << (1 + i)
    }

    // Low source bits: kautian (0) + dev (10, always-on).
    const SRC_KAUTIAN_DEV: u32 = (1 << 0) | (1 << 10);

    /// Build a wire `enabled_sources_bitmask`: low source bits plus an
    /// optionally-active subcollection mask in the high region.
    fn wire(source_bits: u32, subcoll_active: bool, subcoll_mask: u16) -> u32 {
        let mut m = source_bits;
        if subcoll_active {
            m |= WIRE_KAUTIAN_SUBCOLL_ACTIVE_BIT;
        }
        m |= (subcoll_mask as u32 & WIRE_KAUTIAN_SUBCOLL_MASK) << WIRE_KAUTIAN_SUBCOLL_SHIFT;
        m
    }

    #[test]
    fn from_enabled_bitmask_decodes_subcoll_high_bits() {
        // Legacy (no high bits): inactive, mask 0, low-bit decode unaffected.
        let f = Filter::from_enabled_bitmask(SRC_KAUTIAN_DEV);
        assert!(!f.kautian_subcoll_active);
        assert_eq!(f.kautian_subcoll_mask, 0);
        assert_eq!(f.enabled_mask, (1 << 0) | (1 << 10));

        // Active + main|name enabled.
        let f = Filter::from_enabled_bitmask(wire(SRC_KAUTIAN_DEV, true, SUB_MAIN | SUB_NAME));
        assert!(f.kautian_subcoll_active);
        assert_eq!(f.kautian_subcoll_mask, SUB_MAIN | SUB_NAME);

        // u32::MAX → all_enabled + active + every subcollection bit.
        let f = Filter::from_enabled_bitmask(u32::MAX);
        assert!(f.all_enabled);
        assert!(f.kautian_subcoll_active);
        assert_eq!(f.kautian_subcoll_mask, WIRE_KAUTIAN_SUBCOLL_MASK as u16);
    }

    #[test]
    fn effective_bitmask_legacy_passthrough() {
        let f = Filter::from_enabled_bitmask(SRC_KAUTIAN_DEV);
        assert_eq!(
            DictionaryReader::effective_source_bitmask(KAUTIAN_BIT, sub_accent(0), &f),
            KAUTIAN_BIT
        );
    }

    #[test]
    fn effective_bitmask_drops_kautian_when_subcoll_disabled() {
        // Active, only main enabled; accent-only kautian row → kautian cleared.
        let f = Filter::from_enabled_bitmask(wire(SRC_KAUTIAN_DEV, true, SUB_MAIN));
        assert_eq!(
            DictionaryReader::effective_source_bitmask(KAUTIAN_BIT, sub_accent(0), &f),
            0
        );
        // Headword row (main set) survives.
        assert_eq!(
            DictionaryReader::effective_source_bitmask(KAUTIAN_BIT, SUB_MAIN, &f),
            KAUTIAN_BIT
        );
    }

    #[test]
    fn effective_bitmask_multi_source_keeps_other_source() {
        // DD6: kautian dropped, taigitv preserved.
        let f = Filter::from_enabled_bitmask(wire(SRC_KAUTIAN_DEV, true, SUB_MAIN));
        assert_eq!(
            DictionaryReader::effective_source_bitmask(KAUTIAN_BIT | TAIGITV, sub_accent(0), &f),
            TAIGITV
        );
    }

    #[test]
    fn effective_bitmask_non_kautian_untouched() {
        let f = Filter::from_enabled_bitmask(wire(SRC_KAUTIAN_DEV, true, SUB_MAIN));
        assert_eq!(
            DictionaryReader::effective_source_bitmask(TAIGITV, 0, &f),
            TAIGITV
        );
    }

    // Hakfa fork: lect gate (wire bits 27-29, record subtag bits 13-15).
    const LECT_SIXIAN: u16 = 1 << KAUTIAN_SUBTAG_LECT_SHIFT;
    const LECT_HAILU: u16 = 2 << KAUTIAN_SUBTAG_LECT_SHIFT;

    fn wire_lect(lect: u32) -> u32 {
        wire(SRC_KAUTIAN_DEV, false, 0) | (lect << WIRE_LECT_SHIFT)
    }

    #[test]
    fn lect_gate_keeps_only_the_wanted_lect() {
        let sixian = Filter::from_enabled_bitmask(wire_lect(1));
        assert_eq!(sixian.lect, 1);
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN | LECT_SIXIAN,
            &sixian
        ));
        assert!(!DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN | LECT_HAILU,
            &sixian
        ));
        let hailu = Filter::from_enabled_bitmask(wire_lect(2));
        assert!(!DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN | LECT_SIXIAN,
            &hailu
        ));
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN | LECT_HAILU,
            &hailu
        ));
    }

    #[test]
    fn meinong_readings_pass_only_while_the_switch_is_on() {
        let meinong = SUB_MAIN | (1 << KAUTIAN_SUBTAG_MEINONG_BIT) | LECT_SIXIAN;
        let off = Filter::from_enabled_bitmask(wire_lect(1));
        assert!(!off.meinong);
        assert!(!DictionaryReader::passes_filter(KAUTIAN_BIT, meinong, &off));
        // an ordinary South Sixian row of the same lect is unaffected
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN | LECT_SIXIAN,
            &off
        ));
        let on = Filter::from_enabled_bitmask(wire_lect(1) | WIRE_MEINONG_BIT);
        assert!(on.meinong);
        assert!(DictionaryReader::passes_filter(KAUTIAN_BIT, meinong, &on));
        // a record with no lect (non-Hakfa data) may use subtag bit 3 as upstream does
        let upstream_accent = SUB_MAIN | (1 << KAUTIAN_SUBTAG_MEINONG_BIT);
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            upstream_accent,
            &off
        ));
        // the all-enabled sentinel shows them
        assert!(Filter::from_enabled_bitmask(u32::MAX).meinong);
    }

    #[test]
    fn lect_zero_in_filter_or_record_matches_everything() {
        let any = Filter::from_enabled_bitmask(wire_lect(0));
        assert_eq!(any.lect, 0);
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN | LECT_SIXIAN,
            &any
        ));
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN | LECT_HAILU,
            &any
        ));
        // a record with no lect (non-Hakfa data) passes a lect filter
        let hailu = Filter::from_enabled_bitmask(wire_lect(2));
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN,
            &hailu
        ));
        // the u32::MAX sentinel means every lect
        let all = Filter::from_enabled_bitmask(u32::MAX);
        assert_eq!(all.lect, 0);
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN | LECT_HAILU,
            &all
        ));
    }

    #[test]
    fn lect_bits_never_reach_the_subcollection_gate() {
        // subcollection filtering on, only `name` enabled: a main-only Hailu row still drops
        // its kautian contribution, exactly as a main-only Sixian row does.
        let f = Filter::from_enabled_bitmask(
            wire(SRC_KAUTIAN_DEV, true, SUB_NAME) | (2 << WIRE_LECT_SHIFT),
        );
        assert!(!DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN | LECT_HAILU,
            &f
        ));
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_NAME | LECT_HAILU,
            &f
        ));
    }

    #[test]
    fn passes_filter_legacy_unchanged_behaviour() {
        // Legacy mask: accent-only kautian row passes (no gating) — zero
        // behaviour change until the platform sends the active sentinel.
        let f = Filter::from_enabled_bitmask(SRC_KAUTIAN_DEV);
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            sub_accent(0),
            &f
        ));
    }

    #[test]
    fn passes_filter_main_only_drops_accent_keeps_headword() {
        let f = Filter::from_enabled_bitmask(wire(SRC_KAUTIAN_DEV, true, SUB_MAIN));
        assert!(!DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            sub_accent(0),
            &f
        ));
        assert!(DictionaryReader::passes_filter(KAUTIAN_BIT, SUB_MAIN, &f));
        // DD6: word that is BOTH headword AND accent stays visible via main.
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            SUB_MAIN | sub_accent(0),
            &f
        ));
    }

    #[test]
    fn passes_filter_accent_enabled_matches_accent_row() {
        let f = Filter::from_enabled_bitmask(wire(SRC_KAUTIAN_DEV, true, sub_accent(3)));
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            sub_accent(3),
            &f
        ));
        assert!(!DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            sub_accent(0),
            &f
        ));
    }

    #[test]
    fn passes_filter_name_enabled_matches_name_row() {
        let f = Filter::from_enabled_bitmask(wire(SRC_KAUTIAN_DEV, true, SUB_NAME));
        assert!(DictionaryReader::passes_filter(KAUTIAN_BIT, SUB_NAME, &f));
        assert!(!DictionaryReader::passes_filter(KAUTIAN_BIT, SUB_MAIN, &f));
    }

    #[test]
    fn passes_filter_multi_source_disabled_kautian_survives_via_other() {
        // kautian + taigitv + dev enabled; only main subcollection on; row is
        // an accent-only kautian|taigitv entry → survives via taigitv (DD6).
        let src = (1 << 0) | (1 << 1) | (1 << 10);
        let f = Filter::from_enabled_bitmask(wire(src, true, SUB_MAIN));
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT | TAIGITV,
            sub_accent(0),
            &f
        ));
    }

    #[test]
    fn passes_filter_all_enabled_short_circuits() {
        let f = Filter::from_enabled_bitmask(u32::MAX);
        assert!(DictionaryReader::passes_filter(
            KAUTIAN_BIT,
            sub_accent(0),
            &f
        ));
    }
}
