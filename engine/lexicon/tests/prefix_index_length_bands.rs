//! `PrefixIndex::lookup_prefix_shortest_first` /
//! `lookup_prefix_shortest_first_tps_readings` walk the FST in widening
//! entry-length bands and stop after the first band that fills `cap`
//! (`prefix_index.rs::collect_shortest_first`). These tests pin the
//! band mechanics against a full-scan oracle: the result must equal
//! "every surviving entry, ordered shortest key first (key byte order within
//! a length, ascending rowid within a key), truncated to `cap`" no matter
//! where the band edges fall.
//!
//! Fixture keys are deliberately NOT real readings — the walk has no
//! phonetic knowledge; the abbreviation keys live in their own family so
//! no per-key exclusion exists any more.

use std::collections::BTreeMap;

use crate::common::build_wire_index;
use test_support::fst_entry;

/// Full-scan oracle: every fixture rowid under `prefix`, bucketed by key
/// byte length, wire key order then ascending rowid within a bucket, truncated
/// to `cap`.
fn oracle(keys: &[(&str, u32)], prefix: &str, cap: usize) -> Vec<u32> {
    let mut wires: Vec<(Vec<u8>, usize, u32)> = keys
        .iter()
        .filter(|(key, _)| key.starts_with(prefix))
        .map(|(key, rowid)| (fst_entry(b"", key, 0), key.len(), *rowid))
        .collect();
    wires.sort();
    let mut buckets: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
    for (_, key_len, rowid) in wires {
        buckets.entry(key_len).or_default().push(rowid);
    }
    buckets.into_values().flatten().take(cap).collect()
}

/// Within one band the stream is byte order, not length order: `tl:taa`
/// (rowid 1) streams before the shorter `tl:ta` (rowid 2). A `cap` of 1
/// must still return the shorter key — the stop check runs after the
/// band, never inside it.
#[test]
fn cap_one_returns_shortest_key_even_when_a_longer_key_streams_first() {
    let keys = [("tl:taa", 1), ("tl:ta", 2)];
    let idx = build_wire_index("byte-vs-length", &keys);
    assert_eq!(idx.lookup_prefix_shortest_first("tl:t", 1), vec![2]);
    assert_eq!(
        idx.lookup_prefix_shortest_first("tl:t", 1),
        oracle(&keys, "tl:t", 1)
    );
}

/// The first band (typed prefix + 2 bytes) holds fewer survivors than
/// `cap`; the second band (+4) must be drained completely before the cap
/// is applied — inside it the 8-byte `tl:taang` streams before the
/// 7-byte `tl:tang`, and the shorter key must still take the slot.
#[test]
fn cap_filled_across_two_bands_matches_full_scan_oracle() {
    // Band 1 (key ≤ 6 bytes): `tl:ta`, `tl:ti` → 2 rowids.
    // Band 2 (key ≤ 8 bytes): `tl:taang`, `tl:tang` → 2 rowids.
    // Band 3 (key ≤ 12 bytes): `tl:tsiuntsai` — must never be reached.
    let keys = [
        ("tl:ta", 10),
        ("tl:ti", 12),
        ("tl:taang", 20),
        ("tl:tang", 21),
        ("tl:tsiuntsai", 30),
    ];
    let idx = build_wire_index("two-bands", &keys);
    let cap = 3;
    let got = idx.lookup_prefix_shortest_first("tl:t", cap);
    assert_eq!(got, oracle(&keys, "tl:t", cap));
    assert_eq!(got, vec![10, 12, 21]);
}

/// Fewer survivors than `cap` in every finite band: the unbounded final
/// band must still bring back the entries past the last finite ceiling
/// (+32 bytes), with nothing duplicated or dropped.
#[test]
fn total_below_cap_reaches_unbounded_band_without_duplicates() {
    let long_body = "a".repeat(60);
    let long_key = format!("tl:t{long_body}");
    let keys = [("tl:ta", 1), ("tl:tai", 2), (long_key.as_str(), 3)];
    let idx = build_wire_index("unbounded", &keys);
    assert_eq!(idx.lookup_prefix_shortest_first("tl:t", 100), vec![1, 2, 3]);
}

/// Rowids whose little-endian bytes contain `0xFF` or sort differently
/// from their numeric value decode intact, and come back in numeric order.
#[test]
fn rowid_bytes_decode_intact_in_row_order() {
    // Wire order of the rowid tail: 256 = `00 01 00 00` < 255 = `FF 00 00
    // 00` < u32::MAX = `FF FF FF FF`.
    let keys = [
        ("tl:ta", u32::MAX),
        ("tl:ta", 255),
        ("tl:ta", 256),
        ("tl:tb", 7),
        ("tl:tb", 8),
    ];
    let idx = build_wire_index("rowid-bytes", &keys);
    let got = idx.lookup_prefix_shortest_first("tl:t", 100);
    assert_eq!(got, vec![255, 256, u32::MAX, 7, 8]);
    assert_eq!(got, oracle(&keys, "tl:t", 100));
}

/// TPS variant: the substitution-count tiebreak inside one key length
/// survives the band walk. Typed `tps:ㆬ`: the substituted `tps:ㄇㄧ`
/// (U+3107) byte-sorts BEFORE the literal `tps:ㆬㄧ` (U+31AC), yet with
/// `cap` cutting inside the 2-glyph group the literal reading must win
/// the slot.
#[test]
fn tps_substitution_tiebreak_survives_band_walk() {
    let keys = [("tps:ㄇㄧ", 1), ("tps:ㆬㄧ", 2), ("tps:ㆬㄧㄚ", 3)];
    let idx = build_wire_index("tps-subst", &keys);
    let hits = idx.lookup_prefix_shortest_first_tps_readings("tps:ㆬ", 1);
    assert_eq!(hits, vec![("tps:ㆬㄧ".to_string(), 2)]);
    let hits = idx.lookup_prefix_shortest_first_tps_readings("tps:ㆬ", 3);
    assert_eq!(
        hits,
        vec![
            ("tps:ㆬㄧ".to_string(), 2),
            ("tps:ㄇㄧ".to_string(), 1),
            ("tps:ㆬㄧㄚ".to_string(), 3),
        ]
    );
}

/// Hakfa fork: the rowid pre-filter drops a row BEFORE it counts toward `cap`, so the cap bounds the
/// rows a lect accepts and the other lects' rows (same keys, merged dictionary) cannot use it up.
#[test]
fn a_rejected_row_does_not_use_up_the_cap() {
    // Rowids 1-4 are another lect's rows under short keys; 5 and 6 are ours under longer ones.
    let keys = [
        ("tl:ta", 1),
        ("tl:ti", 2),
        ("tl:tu", 3),
        ("tl:te", 4),
        ("tl:tung", 5),
        ("tl:tiong", 6),
    ];
    let idx = build_wire_index("accepting", &keys);
    let ours = |rowid: u32| rowid >= 5;
    // Plain: the cap of 2 is spent on the two shortest keys, which are not ours.
    assert_eq!(idx.lookup_prefix_shortest_first("tl:t", 2).len(), 2);
    assert!(idx
        .lookup_prefix_shortest_first("tl:t", 2)
        .iter()
        .all(|r| *r < 5));
    // Accepting: the cap counts only accepted rows, so both of ours come back.
    let got = idx.lookup_prefix_shortest_first_accepting("tl:t", 2, &ours);
    assert_eq!(got, vec![5, 6]);
    // The same rows under a cap of 1: the shorter of ours.
    assert_eq!(
        idx.lookup_prefix_shortest_first_accepting("tl:t", 1, &ours),
        vec![5]
    );
}

/// The wire stores a rowid little-endian, so the set streams 256 before 1.
/// Every lookup hands one key's rows back by row number instead: the ranker
/// breaks a full tie by this order, and a row added or removed elsewhere in
/// the dictionary must not reshuffle tied words.
#[test]
fn rowids_of_one_key_come_back_in_row_order() {
    let keys = [
        ("tl:ta", 65_536),
        ("tl:ta", 256),
        ("tl:ta", 255),
        ("tl:ta", 1),
        ("tl:tai", 512),
        ("tl:tai", 3),
    ];
    let idx = build_wire_index("row-order", &keys);
    assert_eq!(idx.lookup_exact("tl:ta"), vec![1, 255, 256, 65_536]);
    assert_eq!(
        idx.lookup_prefix_shortest_first("tl:ta", 10),
        vec![1, 255, 256, 65_536, 3, 512]
    );
    assert_eq!(
        idx.lookup_prefix_shortest_first("tl:ta", 5),
        vec![1, 255, 256, 65_536, 3]
    );
    // Byte order puts the longer key first (its next byte sorts before 0xFF).
    assert_eq!(
        idx.lookup_prefix("tl:ta"),
        vec![3, 512, 1, 255, 256, 65_536]
    );
}
