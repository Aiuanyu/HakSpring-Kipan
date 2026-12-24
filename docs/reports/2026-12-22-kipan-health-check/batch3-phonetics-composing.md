# Batch 3 — phonetics / composing / lexicon / ranking (Kipan-only diff vs a5016bf0d)

Method: read `git diff a5016bf0d HEAD` for every file in scope plus `docs/hakfa/{tone-input,hpp-apostrophe,lect,candidates}.md`; cross-checked tables against `dictionary/sources/official/hakspring/data/hakspring.csv` (359,569 syllable tokens, script run read-only) and the vault `Hak/客語大補丸/01-音韻與拼音系統.md` plus `hakfa_lookup.py`. I did **not** run `cargo` (coordinator is running the suite); "CONFIRMED" below means traced exactly by hand or measured with a read-only python script, not executed in Rust.

## Headline

1. The f539de66f coordinate fix is correct as written. I traced every other coordinate-mapping seam in `separator_layers` (apostrophe, tone-marked multibyte letters, `'+=` mixed, `-` mixed, leading and trailing markers) and found no second off-by-N bug. Only low-severity ordering and coverage issues remain (F7, F8).
2. `hakfa_tables.rs` is mostly dead code, and its tables are incomplete and out of step with `two-line`'s copy. 2.2% of real dictionary syllables fail `two-line`'s table (F1, F2). Its tone code has a confirmed bug on `-ng` finals (F3) and a tone-digit scheme that conflicts with the engine's (F4).
3. Meinong tone 24→33 is applied to continuous candidates only. Next-word predictions are not rewritten (F5).
4. Doc drift: `tone-input.md` has wrong examples and swapped Hailu tone labels; `hpp-apostrophe.md` is stale on typed `'` and on rules 3 and 5 (F9–F11).

## Findings

### F1 — medium — `HAKFA_FINALS` / `HAKFA_INITIALS` reject 2.2% of real dictionary syllables, and two diverging copies exist
- Files: `engine/phonetics/src/hakfa_tables.rs:34-57` (finals), `engine/two-line/src/lib.rs:94-111` (second copy).
- Status: CONFIRMED (python replay of `split_initial_final` over `hakspring.csv` `tl`, tones stripped).
- The `two-line` table has 9 finals the phonetics one lacks: `iib iid iig iik iim iin iing iip iit`. Both tables lack many finals that occur in the data. Of 359,569 syllables, 7,887 (2.2%, 144 distinct) fail even the larger `two-line` table. Top misses:

| Syllable | Count | Lect |
|---|---|---|
| `ngiug` | 422 | 平 |
| `giung` | 400 | 四 |
| `iung` | 348 | 平 |
| `kiung` | 347 | 平 |
| `teen` | 331 | 安 |
| `hiung` | 316 | 平 |
| `liug` | 305 | 四 |
| `gioo` | 221 | 安 |
| `gued` | 173 | 四 |
| `ngion` | 135 | 四 |
| `giai` | 83 | 南 |

  Missing finals include `iung`, `iug`, `ion`, `ued`, `ioo`, `eeu`, `een`, `eem`, `iai`.
  Split by lect, the failures hit 安 3,360 and 平 1,127 hardest. Sixian (四) still has 909 failures.
- Impact: `two-line` uses `is_valid_hakfa_syllable_ascii` in `can_segment_hakfa_ascii` / `count_approx_hakfa_syllables`. A Sixian romanization such as `giung` or `liug` falls through to the "vowel groups" estimate. `hakfa_tables::is_valid_hakfa_syllable` has no engine caller (only the `lib.rs:43` re-export).
- Whether `iung`, `ion` etc. are real HPP finals or data noise: **needs maintainer**. They are in the shipped 教典 / 認證 data for Sixian, so the table is at best incomplete.
- Fix: stop hand-writing the table. Generate the inventory from the shipped syllable FST / `hakspring.csv` at build time, or make `two-line` depend on one shared table. Add a data-driven test.
- Test sketch (`engine/phonetics/tests/hakfa_inventory.rs`, skips if the csv is absent):
```rust
for row in csv_rows() { for syl in split_syllables(&row.tl) {
    assert!(is_valid_hakfa_syllable(&strip_tone(syl)), "{syl} ({})", row.lect);
}}
```

### F2 — low — `hakfa_tables.rs` is mostly dead code with `#[allow(dead_code)]` tables
- `HAKFA_ABBREV_INITIALS` and `HAKFA_TONE_NUM_TO_COMBINING` are marked dead. `strip_hakfa_tone_mark`, `canonicalize_hakfa_syllable` and `split_hakfa_initial_final` have no caller outside this file's tests. Only `is_valid_hakfa_syllable` is re-exported, and it is unused.
- The module header says it reserves tables for 海陸/大埔/饒平/詔安, but `HAKFA_TONE_NUM_TO_COMBINING` is Sixian-only.
- Suggested fix: delete it, or wire it and test it (see F1, F3, F4). It is a trap, because a later change will trust a table nobody has validated.

### F3 — medium (latent) — `strip_hakfa_tone_mark` turns every `-ng` finale with a grave into tone 4 (stop)
- File: `engine/phonetics/src/hakfa_tables.rs:~150-160`.
- Status: CONFIRMED by trace. Input `hòng`: NFD gives grave → tone `"2"`; `split_hakfa_initial_final("hong")` = (`h`, `ong`); `fin.ends_with('g')` is true, so tone becomes `"4"`. The condition `ends_with('g')` also matches `ng` finals (`ang eng ing ong ung iang iong uang`).
- Failing input: `canonicalize_hakfa_syllable("hòng")` returns `("hong","4")`, expected `("hong","2")`. Sixian 上聲 syllables ending in `ng` are very common.
- Contrast: `syllable.rs::num_face` and `normalization.rs:92` / `telex.rs:68` do guard `ng` correctly (`!coda.ends_with("ng")`). This function is the one place that forgot.
- Also, the "grave + stop → 4" rule is Sixian-only. Hailu 陰入 is unmarked and 陽入 is grave (vault `01` §二); Dapu and Zhao'an differ. **needs maintainer** if it is ever wired.
- Fix: `fin.ends_with("ng")` excludes `g`, and remove the lect-blind rule.
- Test:
```rust
assert_eq!(canonicalize_hakfa_syllable("hòng"), Some(("hong".into(), "2".into())));
assert_eq!(canonicalize_hakfa_syllable("fàd"),  Some(("fad".into(),  "4".into())));
```

### F4 — low — tone-digit tables in `hakfa_tables.rs` contradict the engine's TL digit scheme
- `HAKFA_TONE_NUM_TO_COMBINING` maps `5` → caron `ǎ`, `1` → acute, `2` → grave. The engine (`tl_tone_mark`, `permissive_tone`, `tone-input.md` table, and the CSV: `"gâi","gai5"`) maps `5` → circumflex `â`, `6` → caron, `2` → acute, `3` → grave.
- Latent only, since the table is unused (F2). It is the "carrying TL rules by analogy" trap in reverse: two digit schemes in one crate.
- Fix: delete (F2), or derive from `tables::tl_tone_mark`.

### F5 — medium — Meinong tone 24→33 is not applied to next-word predictions (or any roman outside `handle_fetch_at_pos`)
- File: `engine/composing/src/requests.rs:~273-282` (the only caller of `tone24_to_33`). `engine/nextword/src/filter.rs:253-266` (`shape_prediction`) builds `roman` from `m.tl` with no `renders_meinong_tones` branch. `nextword/*` only ever sets `meinong_tones: false` in tests.
- Status: CONFIRMED by grep. `tone24_to_33` is called from exactly one place.
- Scenario: Meinong tones on, lect 6. The candidate strip shows `giēn` (33). After a pick, the next-word strip (roman-only or both-scripts output) shows `gién` (24). `docs/hakfa/lect.md` says the rewrite happens "after the candidates are assembled" but is silent on predictions. The behaviour is inconsistent, and a roman-only commit of a prediction writes the 24 form.
- Fix: apply `config.renders_meinong_tones()` in `shape_prediction` (display only; the identity `tl` stays). Better, put one `display_roman(config, roman)` helper in `phonetics::api` and call it from both seams.
- Test: a `nextword` filter test with `meinong_tones: true, lect: 6`, asserting `roman` has `ā` where `tl` has `á`.

### F6 — low/medium — `lect 0` renders Meinong tones for all lects
- `protos/src/lib.rs:89`: `meinong_tones && lect ∈ {0,1,6}`. In lect 0 ("no lect sent", merged dictionary) Hailu/Dapu/Raoping/Zhao'an rows also get `á→ā`. Hailu 24 (上聲) and 33 (陽去) then collapse to the same glyph.
- Whether the shell can ever send lect 0 with `meinong_tones=true` in Kipan: the desktop path always sends `effective_lect`, so probably unreachable. SUSPECTED; low if unreachable.
- Fix: drop `0` from the match, or document why lect 0 is Sixian-only.

### F7 — low — `+`/`=` precedence is processing order, not typing order; hyphen+forced at the same position conflict
- File: `engine/composing/src/shadow.rs:268-350`. Markers are stripped in the fixed order `' + =`, and `forced_separators` dedups by position (first wins).
- Failing input: `a=+b` records `+` (space) even though `=` was typed first. `a-=b` / `a-+b` record both a `hyphen_runs` entry and a forced marker at the same shadow offset. Which one renders depends on the order `render_typed_separators` and `apply_forced_separators` are applied, and `continuous.rs:~1600` applies only the forced one.
- Status: SUSPECTED (traced, not run). Low value, because the input is unusual. Pin it with a test so the choice is deliberate.
- Test sketch (`shadow.rs` tests): `build_shadow_lattice_with_barriers("a=+b", …).forced_separators == [(1,'+')]`, with a comment on the intent.

### F8 — low — apostrophe handled inconsistently across the learned-phrase helpers
- `transition.rs::has_internal_separator` tests only `- + =`. `separator_phrases_from_last_pick` and `merge_both_scripts_runs` also treat `'` as a separator. `separators_for_raw` strips `'`.
- Effect: a single segment `n'gam` is not learned as a one-segment phrase, but `a` + `'b` across two segments is. `tone_digits_to_marks` (`phonetics/api.rs:~262`) and `rewrite_display` (`:~751`) split on `- space + =` but **not** `'`, although `TL_SYLLABLE_SEPARATORS` includes `'`. A token such as `da2'i` keeps its digit.
- Status: SUSPECTED (read, not run). Scenario: a custom entry with roman `da2'i` is stored without the tone mark. Decide whether `'` is a separator everywhere; if so add it to all three lists.
- Test: `tone_digits_to_marks("sui2'i")` (or whichever valid pair) must mark both syllables.

### F9 — medium (docs) — `tone-input.md` examples and Hailu labels are wrong
- Checked against vault `01-音韻與拼音系統.md` and `hakfa_lookup.py` (run):
  - 四縣 `da + ⌃3 → dà（大）`: 大 is `tai` (tai55, no mark). The example is invalid.
  - 四縣 `da + ⌃2 → dá（單）`: 單 is `dán` / `dan`, not `da`.
  - 四縣 `si + ⌃6 → sǐ（死）`: 四縣 死 is `xì`; in Hailu 死 is `sí`. Wrong on both counts.
  - 海陸 五度 `⌃2⌃4 → á（24 陰去）` and `⌃1⌃1 → ǎ（11 上聲）`: swapped. Vault: Hailu 上聲 = 24 `á`, 陰去 = 11 `ǎ`.
  - Everything else (Sixian, Dapu, Raoping, Zhao'an digits and the stop-final single-digit rows) matches the vault tables.
- Fix: use real words from `hakfa_lookup.py`, and swap the Hailu labels.

### F10 — low (docs) — `hpp-apostrophe.md` is stale
- "Typed `'` as a syllable boundary on input: not done" is now false (`shadow.rs` `separator_layers`, test `apostrophe_splits_syllables_without_recording_hyphen_runs`). Also stale: "Two seams call it" now includes `push_boundary_parts`, `merge_both_scripts_runs` and `syllable_joiner_display`.
- The rule table says rule 3 is `e+u` and rule 5 is `o+i`. The code (`hpp.rs`) also has `e+e` and `o+o` (Zhao'an `ee`/`oo`), and the test is still named `the_eight_romaine_rules`, with nine rules. Whether Romaine has `ee`/`oo`, and so whether the 22,599/22,606 verification still holds: **needs maintainer**.
- Nit: in `hpp.rs` the `///` doc for `hpp_boundary` is attached above `tone24_to_33` (inserted in between). `hpp_boundary` has no doc, and `tone24_to_33` (a Meinong function) lives in the apostrophe module.

### F11 — low (docs) — `candidates.md` omits the nasal-tail rule; `RawCandidate.variant` comments are stale
- `shadow.rs:~664-676` adds `is_nasal_tail_prefix` (`dam` lists `da` too, for TL: `m n ng` tails), tested in `continuous_keys_tl_lattice.rs:231,252`. `candidates.md` documents only guard (e).
- `RawCandidate.variant` and `WalkerSlot0.variant` comments say "0 ordinary, 1 Meinong", but `record_to_candidate` emits 1 美濃, 2 卓蘭, 3 桃園, 4 卓桃. `lect.md` §「美」 mark mentions only `variant = 1`.

### F12 — low/medium — compound-learned abbreviation promotion is overridden by `abbrev_penalty` ordering
- Files: `engine/ranking/src/sort_key.rs:~170-190`, `engine/lexicon/src/continuous/candidate.rs:~376`.
- `CandidateSortKey` orders `tier, abbrev_penalty, preference_class, …`. An unselected compound-learned abbreviation (`is_compound_learned`, preference_class 1) gets `abbrev_penalty = 1`, so it ranks below every reading in its tier regardless of class. The comment says it is "promoted … so it is not crowded out by dictionary words under the output cap", but the test only compares it with dictionary *abbreviations*.
- Status: SUSPECTED (depends on whether a freshly learned row has `user_weight > 0`, which I did not trace).
- Test sketch (`sort_key.rs`):
```rust
let learned = CandidateRankFacts { is_compound_learned: true, ..cand_abbreviation(0,2,0.0,0,0) };
let cold_reading = cand(0,2,50.0,50,0);
// decide intent, then assert key(&learned) < or > key(&cold_reading)
```

### F13 — low — wire-bit collision between Zhuolan/Taoyuan (25/26) and the subcollection mask (14..26)
- `dictionary_reader.rs:69-96`: `WIRE_KAUTIAN_SUBCOLL_SHIFT = 14` plus the 13-bit mask covers wire bits 14–26. `WIRE_ZHUOLAN_BIT = 1<<25` and `WIRE_TAOYUAN_BIT = 1<<26` are the subcollection `name` (11) and `alt_reading` (12) bits.
- `from_enabled_bitmask` avoids it with `hakfa_raoping_wire = all_enabled || !subcoll_active`, and `encode_kautian_subcoll_wire` returns 0 when `lect != 0`.
- Remaining hole: `dictionary_filter_bitmask` with `lect == 0`, `kautian_subcollections: Some(..)` and `zhuolan: true` sets bit 25 and the ACTIVE bit. The reader then reads bit 25 as "name subcollection enabled" and ignores Zhuolan. Kipan ships one non-zero lect always, so it is latent.
- The `lexicon.proto:270` comment says lect values above 7 are "ignored (masked)". Masking `0xFF & 7 = 7` means "none", not ignored.
- Test sketch (`dictionary_filters.rs`):
```rust
let f = Filter::from_enabled_bitmask(dictionary_filter_bitmask(&DictionarySourceToggles{
    kautian:true, kautian_subcollections:Some(..), lect:0, zhuolan:true, ..Default::default() }));
assert!(f.zhuolan || !f.kautian_subcoll_active); // currently false/true → pins the collision
```

### F14 — nit — per-hit allocations in the partial-prefix scan
- `continuous/mod.rs:~1031-1041` collects up to `PARTIAL_PREFIX_SCAN_CAP` = 16,000 `(String, u32)` hits, cloning `fst_key` for each, then clones each hit again in the loop (`hits[position].clone()`). Up to 32k small allocations per keystroke on a one-letter prefix.
- Fix: carry `&str` / `Rc<str>`, or `std::mem::take` the hit. No behavioural change.

### F15 — nit — `Hakka` spelling in two comments
- `engine/composing/src/shadow.rs:654` and `engine/composing/tests/continuous_keys_tl_lattice.rs:99` write "Hakka"; AGENTS.md "Conventions" says use `hakfa`/`Hakfa` only.

## Coordinate-mapping audit (answer to the batch question)

`separator_layers` threads three maps: `hyphenless_to_canonical`, `splitless_to_hyphenless` (composed per marker) and `shadow_to_splitless`. After f539de66f every barrier is expressed as a hyphenless offset via `splitless_to_hyphenless[next_map[b]]` and projected with `rposition(|h| h <= barrier)`.
- Marker order `' + =` composes correctly. I traced `a'b+c`: barriers (1,'\''), (2,'+') in shadow `abc` come out right, including after the first strip shifts bytes.
- Multibyte tone-marked input (`fàd=sèu+bǎn`): each byte of a character maps to the character's end offset, so `rposition` lands on the character end (4 and 8), never mid-character.
- Hyphen barriers are computed before the other markers and live in hyphenless coordinates. The same coordinate space is used for the forced barriers, so `-` + marker mixes are consistent (see F7 for the dedup caveat).
- Leading marker (`'a`) yields barrier 0; trailing marker (`a+`) yields barrier = shadow length plus a forced entry that `rewrite_typed_boundaries` ignores (`k + 1 < tokens.len()`). No panic: `next_map` has `len+1` entries, and `unwrap_or(0)` is never hit because `shadow_to_hyphenless[0] == 0`.
- Tone digits: `permissive_tone::apply` treats any non-alphabetic char as a hard boundary, so `+ = '` all reset the digit segment correctly. The tone-digit-versus-separator combination has **no test** (see test gaps).
- `pending_snapshot_at_pos` and `handle_fetch_at_pos` slice `raw[list_start..caret]` by byte. If `caret` is ever not on a char boundary (pasted UTF-8 into the buffer), it panics. SUSPECTED, low. Use `raw.is_char_boundary(caret)` or `floor_char_boundary`.

## Test gaps

Missing coverage (none of the 10 tests in `continuous_separator_barrier.rs` has tone digits, tone marks or multibyte letters, leading/trailing markers, or `'` next to `=`/`+`):
1. `separator_layers` with tone-marked multibyte letters and mixed markers.
2. `strip_hakfa_tone_mark` on `ng` finals (F3).
3. `tone24_to_33` through next-word (F5).
4. `hpp_boundary` for `ee` / `oo` (nine rules, test says eight).
5. `dictionary_filter_bitmask` collision (F13).
6. `pending_snapshot_at_pos` / `before_caret` with caret at 0 and mid-multibyte.

Ready-to-paste sketches (expected values traced by hand, not run; `inv` built with `test_support::write_fst_set` as in the existing `apostrophe_splits_…` test):

```rust
// shadow.rs tests — multibyte + mixed markers keep barriers on char boundaries
#[test]
fn mixed_markers_with_tone_marks_map_to_shadow_char_boundaries() {
    let path = test_support::write_fst_set("inv_mixed.fst",
        ["tl:fad","tl:seu","tl:ban"].into_iter().map(|s| s.as_bytes().to_vec()).collect());
    let inv = SyllableInventory::open(&path).unwrap();
    let sl = build_shadow_lattice_with_barriers("fàd=sèu+bǎn", &inv, InputMode::Tl);
    assert_eq!(sl.barriers, vec![4, 8]);                         // fàd=4 bytes, sèu=4 bytes
    assert_eq!(sl.forced_separators, vec![(4, '='), (8, '+')]);
    assert!(sl.hyphen_runs.is_empty());
}

// hakfa_tables.rs — -ng finals are not stop tones (F3)
#[test]
fn ng_final_with_grave_is_tone_2_not_4() {
    assert_eq!(canonicalize_hakfa_syllable("hòng"), Some(("hong".into(), "2".into())));
    assert_eq!(canonicalize_hakfa_syllable("fàd"),  Some(("fad".into(),  "4".into())));
}

// nextword/filter.rs — Meinong tones reach predictions (F5)
#[test]
fn prediction_roman_follows_meinong_tones() {
    let cfg = AppConfig { meinong_tones: true, lect: 6, ..test_cfg() };
    let p = shape_prediction(row_with_tl("gién"), &cfg).unwrap();
    assert!(p.roman.contains('ē'));        // currently fails: stays "gién"
}

// hpp.rs — pin the two rules the doc table lacks
#[test]
fn zhao_an_ee_oo_take_an_apostrophe() {
    assert_eq!(hpp_boundary("se", "e"), "'");
    assert_eq!(hpp_boundary("go", "o"), "'");
}

// composing: before_caret boundary safety
#[test]
fn before_caret_at_zero_lists_nothing_and_does_not_panic() {
    // start continuous "gai", move caret 0, FetchAtPos{before_caret:true}
    // expect: empty ContinuousResponse (the `raw.is_empty()` early return), no panic.
}
```

## Needs maintainer
- Which finals are real HPP (`iung`, `iug`, `ion`, `ued`, `ioo`, `eeu`/`een`/`eem`, `iai`) versus data noise (F1).
- Whether Romaine's `applyApostropheRules` includes `e+e` and `o+o` (F10).
- Whether lect 0 + `meinong_tones` can reach the engine from any shell (F6).
- Whether "grave + stop final = tone 4" should be lect-aware if `hakfa_tables.rs` is ever wired (F3).
- Whether `+` should beat `=` (or typing order wins) when both are typed at the same boundary (F7).
