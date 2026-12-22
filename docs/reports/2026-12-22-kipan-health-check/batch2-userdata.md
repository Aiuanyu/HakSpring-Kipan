# Batch 2 — user-data sync / backup / ledger (Kipan-only diff vs a5016bf0d)

Reviewer: read-only. Nothing was built or run. All findings are **traced by reading code** (marked CONFIRMED-by-trace) unless stated SUSPECTED. Word identity = (Hanji, tl) is respected throughout the sync (keys are (word, tl) pairs); no identity bug found there.

## Findings

### B2-01 (high) Per-lect `.hakfa` v3 export/import loses the lect of every custom entry and leaks all lects' custom words into every lect's file
- `engine/userdata/src/backup.rs:133-139` (`export_backup` maps `CustomEntry{hanzi, origin:None, roman}` and drops `row.lect`; it reads `custom_dictionary.all_rows()` — the one file shared by all lects) and `backup.rs:186` (`import_backup` does `CustomDictionaryRow::new(...)` => lect hard-wired to 1).
- Scenario: user has custom word 客/`hag` in 海陸 (lect 2) and 大埔 (3). Export (`ExportBackup{lect:2, all_lects:false}`) writes both rows (no lect). Restore on a new device (`ImportBackup{lect:2}`) creates both as lect 1. `keystroke_rows` filters `entry.lect = 0 OR entry.lect = typing lect`, so after restore the custom words are invisible in 海陸/大埔 and appear in 四縣. Silent data corruption, no error.
- CONFIRMED by trace. Only the all-lects bundle (v4) round-trips lect correctly (`backup_bundle.rs` test covers only that path).
- Fix: either (a) make the single-lect export write only rows with `lect IN (0, requested)` plus a `lect` field in `CustomEntry` (serde default 1, so older files still read), and have `import_backup` honour it / the request's lect; or (b) refuse per-lect export on Hakfa and always export the bundle. Don't ship both.
- Test (see Test sketch T1).

### B2-02 (medium) CSV export loses data when one Hanji has two rows in the same lect; lect-0 rows are order-dependent and explode on re-import
- `engine/userdata/src/csv.rs:79-134` (`CustomDictionaryCSV::encode`).
  - `seen` is keyed by Hanji only, and inside the inner scan `xiien = &r.roman` (and 6/2/3/4/5) simply overwrites. Two custom rows `(客, hag-ga)` and `(客, hag-gia)` both lect 1 => only the last one in `rows` order is written. The other reading is lost on export (user thinks it's a backup).
  - A lect-0 (generic) row fills the six columns only "if empty", so the result depends on row order (lect-0 row first then lect-2 row: lect-2 overwrites; lect-2 first then lect-0: lect-2 kept). Unknown lect (>=7, e.g. a future lect or garbage from a bundle) is written into the 四縣 column when empty.
  - Re-import of a lect-0 row creates six lect-specific rows (cols 1-6), so generic -> six copies; counts against the 30 000 cap and the identity changes (not a round trip).
  - Complexity: for every distinct Hanji the inner loop scans all rows => O(n²); at the 30 000 cap that is ~9·10⁸ string compares on export (seconds to tens of seconds, on whatever thread serves `ExportCustomDictionary`). SUSPECTED for wall-clock, CONFIRMED for the algorithm.
- Fix: group rows into a `BTreeMap<&str, [Vec<&str>;6]>` in one pass; emit one CSV line per (Hanji, k-th reading) so no reading is dropped; write lect 0 as an extra `generic` column (decode already understands `generic`/`通用`) instead of fanning out; reject/skip unknown lects explicitly.
- Test T2.

### B2-03 (medium) CSV decode: UTF-8 BOM defeats header detection => garbage rows, no error
- `csv.rs:169-175`: `first_lower == "hanzi"`. `str::trim()` does not strip U+FEFF (not White_Space), and Excel/Numbers/LibreOffice "CSV UTF-8" saves add a BOM. The file the engine itself just produced, round-tripped through Excel, then starts `\u{feff}hanzi,xiien,...`.
- Failing input: `"\u{feff}hanzi,xiien,namxiian\n客,hag-ga,\n"`. Header not recognised => falls to the legacy branch: `columns.len() >= 3` => row (roman=`\u{feff}hanzi`, hanji=`xiien`, lect=`parse("namxiian")`->1), then (roman=`客`, hanji=`hag-ga`, lect 1). `decode` returns Ok with junk rows (it only errors when *no* row survives). Custom dictionary is polluted.
- CONFIRMED by trace (no BOM handling anywhere in `engine/userdata` or `engine/dispatch`).
- Fix: `let csv = csv.strip_prefix('\u{feff}').unwrap_or(csv);` at the top of `decode`.
- Also in the same block: an unknown header column maps to `Some(1)` (`csv.rs:180,194`), so a column such as `note`/`備註` is silently imported as 四縣 readings. Prefer `None` (skip) and/or report. (low)
- Test T2.

### B2-04 (medium) Lect sync: write errors are swallowed but counted as additions; reads that fail make copies look like the user's own picks
- `engine/dispatch/src/user_data/lect_sync.rs:346,351,356`: `let _ = ...learn_phrase_copies / record_copies(...)`. The report (already incremented) says `added_*` even if the transaction failed (disk full, locked DB, store not open, `FutureVersion`). `learn_phrase_copies` additionally drops any pair whose `derive_search_keys` is `None/empty` without reporting. Result: "added N" shown in the UI, nothing written, and every press repeats it (idempotence claim in tests holds only for the happy path).
- `lect_sync.rs:185-205,218-220`: `copied_pairs()/blocked_pairs()/all_rows()` `.unwrap_or_default()`. If the ledger read fails (store opening, busy), `copied` is empty => every copy is offered on as if the user picked it, so a failed read in one press breaks the "one press reaches the end state" invariant (copies ping-pong between lects and get copied into lects that had deliberately blocked them is *not* possible because `have` also reads blocked — but blocked reads use the same default). Safer: if any of the six reads is `None`, abort with an error (the function already returns `Option`).
- CONFIRMED by trace; failure injection not run.
- Fix: make `sync` return `Result<SyncReport, SyncError>`; on `None` read or `Err` write, return `ErrorCode::FailInvariant` (like the not-open case); count only what the store reports written (`record_copies` can return the number of inserted rows).
- Test T4.

### B2-05 (medium) Lect-sync copies can evict the user's own learned rows at capacity, and evicted copies are re-copied on every press
- Frequency: `capacity.enforce` deletes `ORDER BY count ASC, last_used ASC` (`engine/userdata/src/capacity.rs:79-85`; shipped cap 20 000 / batch 2 000, `frequency.rs:54-60`); `record_copies` inserts copies with `count 1, last_used = now`, then enforces (`frequency.rs:~150`). At the cap, older user-picked singletons (count 1) are deleted before the fresh copies. Learned phrases: `evict_past_cap` keeps `learn_count DESC, updated_at DESC` and protects only `last_inserted_id` (`learned_phrases.rs:503-524`), cap 2 000 — same effect, and a batch bigger than the room evicts other copies of the same batch.
- Consequences: (1) one sync press on a nearly full lect silently deletes the user's own old words (data loss, only evidence the user ever had); (2) an evicted copy is neither in `have` nor blocked, so the next press re-adds it (and evicts again) — `added_*` never reaches 0.
- CONFIRMED by trace (not run). Real-world reach: 2 000 learned-phrase cap is easy to reach with 5 source lects.
- Fix: in `*_copies`, never insert copies past the cap — count free room (`cap - COUNT(*)`) and insert at most that many (or drop existing *copy-ledger* rows first, never un-ledgered rows); report `skipped_full`.
- Test T3.

### B2-06 (medium, privacy) Block ledger keeps the text of everything the user deleted or wiped
- `engine/userdata/src/sync_ledger.rs:56-70` (`block_rows`), called from `frequency.rs:238` (`delete_all`), `learned_phrases.rs:453` (`delete_all`) and `learning_records.rs:235` (single delete). A "clear all learning data" or "forget this word" removes the row but inserts the same `(word, tl)` into `lect_sync_block` — the table is never cleared, never VACUUMed (`frequency.delete_all` VACUUMs, but the block rows were just inserted before it), and not covered by the `Reset` request. After a privacy wipe the SQLite file still holds every Hanji the user typed.
- Also: a wipe blocks *every* pair for lect sync forever, but `association.delete_all` deliberately does not (comment in `association.rs`, `lect_sync.rs:177-178`), so wipe semantics differ between stores. Needs maintainer decision.
- Fix: store `hex(sha256(word || 0x1f || tl))` (or a truncated 64-bit hash) in the block table instead of the text; sync compares hashes. Keep the wipe-blocks decision but document it. Add a test that after `delete_all`, no row in any table contains the word (`SELECT count(*) FROM lect_sync_block WHERE word = '台灣'` is 0, or the hash form).

### B2-07 (low-medium) `set_count` (Learning Records page) does not claim the row, contradicting the ledger's documented contract
- `sync_ledger.rs:3-5` says "A real pick, a count edit or a backup import ... makes the row the user's own". Claims exist in `record`(`frequency.rs:115`), `import_merge`(`frequency.rs:186`), `learn_phrase`, `touch_phrase`, `import_merge` (phrases), association `record`/`import_merge` — but `learning_records::set_count` (`learning_records.rs:197-222`) only does the `UPDATE`. Edited copy stays in `lect_sync_copy`, so a count the user deliberately set (e.g. 50) is never offered to other lects.
- CONFIRMED (grep: the only `sync_ledger` use in `learning_records.rs` is `block_rows`).
- Fix: in `set_count`'s transaction call `sync_ledger::claim(connection, text, tl)` (needs the row's identity from `RETURNING`). Test T5.

### B2-08 (low-medium) Unknown lect codes create files and silently alias to base stores / corrupt the lexicon mask
- `paths.rs:40`: `other => Some(format!("lect{other}"))`. Any `lect` in a request or in a hostile/corrupt bundle section (`import_bundle` -> `stores_for(section.lect)`, `handle.rs` `settled_stores_for_lect`) opens three new SQLite files (`user_frequency.lect4000000000.db` ...) and spawns a `taigi-lect-learned-open` thread per lect; the map `opened.lects` is never pruned. A v4 file with 1 000 sections creates 3 000 files.
- `with_stores.rs:70`: `(lect << WIRE_LECT_SHIFT)` with `WIRE_LECT_SHIFT = 27` (3-bit lect field, bits 27-29): lect >= 8 spills into bits 30+ of `enabled_sources_bitmask`; `SyncLects.lects` is unvalidated.
- Fix: validate `lect ∈ {0} ∪ SHIPPED_LECTS` at `requested_lect`, `SyncLects`, `CountLearning`, and bundle sections (skip & count `lects_skipped`); drop the `lect{N}` fallback (or `debug_assert`). Test: bundle with `lect: 99` imports 0 and creates no file.

### B2-09 (low) Schema/version: `apply_schema` no longer stamps `user_version`; downgrade is a hard refusal
- `learned_phrases.rs:529-534`: the `pragma_update(user_version, ...)` was removed from `apply_schema`; the stamp now happens only in `rederive_search_keys_if_needed` (`finish_takeover`). New lect stores are opened by a detached thread (`handle.rs` `stores_for_lect`) and again by `settled_stores_for_lect` — two concurrent `finish_takeover` calls rederive twice (idempotent, wasteful). Any code path that opens a `LearnedPhraseStore` without `open_blocking()` (e.g. the async `open()` used by `UserDataStores::open` in `finish_open`) leaves `user_version` 0 and `taken_over` unset until the first `open_blocking`; I traced `finish_open` and `UserDataStores::open_blocking` only (not the platform shells).
- `SCHEMA_VERSION` 2 with `max_known_version = 2` (`database.rs:255`): a file stamped 2 is refused (`FutureVersion`) by any earlier Kipan build with max 1 — a user who installs an older Kipan after 0.7.x loses learned phrases availability (file untouched, store closed). Probably acceptable for a fork; needs maintainer.
- `rederive_search_keys_if_needed` reads ids in one `perform`, writes in a second (`learned_phrases.rs:~395-425`): a row evicted/learned in between gets orphan or missing keys; a roman whose derivation returns `None` keeps old keys but the version is bumped, so it is never retried. (nit/low)

### B2-10 (low) `learn_phrase` with `+`/`=` deletes other rows silently; every commit of a known phrase now rewrites its search keys
- `learned_phrases.rs:114-134`: when `canonical_tl` contains `+` or `=`, all rows with the same Hanji and same `tl/notone` key but a different `roman` are **deleted** (not ledgered, not blocked, not backed up). Two legitimately different readings that share a toneless key (e.g. `hòi` vs `hói`-type pairs) cannot coexist once one is learned with a connector. Needs maintainer: is "same notone key + same Hanji" really "the same reading" in HPP? Test `forced_separator_phrase_supersedes_prior_separator_variants` only covers the separator variants.
- `learned_phrases.rs:153-160`: for an already-known phrase (`learn_count != 1`) it now does `delete_search_keys` + `write_search_keys` on **every** commit (key path, writer queue). Cost is small per row but it is a per-keystroke-commit write amplification added to all users; if derivation rules are the reason, `rederive_search_keys_if_needed` already covers it.

### B2-11 (low) Sync composes readings by joining pieces with `-` and hints with a TL syllabifier
- `lect_sync.rs:~129` `pieces.join("-")`, `lect_sync.rs:~92` `phonetics::api::tl_syllables(source_tl)`, `toneless_reading_key`. HPP readings carry `+`/`=` connectors (see B2-10) and stop finals `b d g`; joining pieces with `-` flattens whatever connector the target-lect dictionary row would have had, and `tl_syllables` is a TL tokenizer applied to an HPP reading. If it mis-splits, `source_hint` returns `None` (safe: more skips) or a wrong alignment (unsafe: wrong reading picked among several). **needs maintainer** (HPP syllable/connector rules); consider using the lexicon's own syllabifier for HPP (`hakfa_tables.rs`).

### B2-12 (nit) Doc drift
- `engine/protos/proto/user_data.proto` `SyncLects` comment: "copied when the target dictionary has the same Hanji with exactly ONE reading ... no such Hanji ... skipped" — code now composes words piecewise (`outcome()`), disambiguates by toneless hint, and counts `composed`. `CountLearning`: "empty = every built lect: 四縣, 南四縣, 海陸" but `SHIPPED_LECTS` is six lects.
- `backup.rs:2-3` header "learned phrases never travel (§50)" vs the bundle, which carries them.
- `import_bundle` accepts any `version >= 4` (future 5 silently read, unknown fields dropped); `is_bundle` same. Prefer `== BUNDLE_VERSION` or an explicit "newer than this build" refusal.
- `lect_sync.rs` header says "(USER 2026-10-25)" (fine); no personal identifiers found in the Rust sources.

### B2-13 (low) `scripts/merge_user_data.py` — not idempotent, misses per-lect files, bypasses caps/ledger
- `scripts/merge_user_data.py:27-34,70-77`: frequency/association merge **adds** counts (`target_count + count`); running it twice doubles every count (the engine's own `import_merge` uses `MAX`). No marker, no backup, no dry run, one `commit()` at end but other DBs are merged independently (partial state on exception).
- Only the base filenames are merged: `user_frequency.hoiliug.db`, `...taibu/ngiaupin/zhioon/namxiian.db`, `learned_phrases.<lect>.db`, `user_association.<lect>.db` (see `paths.rs`) are ignored => a user who learned in 海陸/大埔/... loses all of it when moving bundle id.
- `custom_dictionary` insert keeps `old_id`; a clash with an existing id raises `IntegrityError` mid-run. `lect` column not copied (old DB may have one) => everything becomes lect 1. Learned-phrase search keys are copied verbatim from the old DB, and the new DB is already `user_version 2` + taken over, so stale (pre-`ch-`) keys are never rederived. Cap not enforced (20 000 / 2 000 / assoc cap) until the next engine write. Running it while the IME is up writes into live SQLite files.
- Hard-codes the maintainer's two bundle ids (`tw.aiuanyu...`, `net.aiuanyu...`); app identifiers rather than personal data, but this is a one-off migration helper in a public repo — consider moving it to the maintainer's notes or deleting it after use (AGENTS.md "no personal identifiers" is borderline here; needs maintainer).

### B2-14 (nit) Backup parts joiner is global and unsequenced
- `handle.rs` `join_backup_parts`: one `pending_backup` for the whole process; parts carry no id or index check (a lost/duplicated middle part is concatenated; the failure only surfaces as `Unreadable` JSON after the last part). Two concurrent imports interleave. A new `part == 0` discards (tested). Add `expected = pending_parts + 1` check and clear on mismatch.

## What looked right (checked, no finding)
- Ledger flow A→B→A: copies are in `lect_sync_copy` so are not re-offered; a user pick/`import_merge`/`touch` claims and lifts the block; `have` includes blocked, and sources are read before any write, so one press reaches the end state (tests `a_copy_is_never_offered_on...`, `...user_deleted...`, `...picked_themselves...`).
- `record_copies` / `learn_phrase_copies` use `ON CONFLICT DO NOTHING` and only ledger rows actually inserted.
- Bundle round trip counts: `import_merge` keeps `MAX(count)`, importing twice adds nothing (tested).
- `custom_dictionary` migration: `ALTER TABLE ADD COLUMN lect ... DEFAULT 1` guarded by `has_column`; existing rows become lect 1 (behaviour: existing custom words vanish in other lects — documented by test `custom_entries_answer_in_sixian_only...`, maintainer decision).
- SQL injection: `block_rows` interpolates `table`/columns/`condition`, all literals owned by the stores; `guard` is parameterised.

## Test gaps (untested or only happy-path tested)
- No test for multi-lect CSV beyond a row round trip: header detection, BOM, lect-0 fan-out, same-lect duplicate readings, unknown header column, unknown lect (`csv.rs` tests: only legacy round trip + bad lines).
- No test that a single-lect (v3) backup preserves custom-entry lect (B2-01).
- No failure-path test for `sync` (store not ready, write error), and no capacity test with copies (B2-04/05).
- No test that `set_count` claims a copy (B2-07) and none that deletion/wipe leaves no text in the block ledger (B2-06).
- No test for an out-of-range lect (B2-08), for `import_bundle` with `version: 5`, or for sequencing of backup parts.
- Legacy `.taigi` v1/v2 import into a non-base lect (`ImportBackup{lect:2}`) is untested (readings folded POJ→TL, then lect-2 store).

## Ready-to-paste test sketches

**T1** `engine/userdata/tests/backup_bundle.rs` (or `backup.rs`)
```rust
#[test]
fn single_lect_backup_keeps_custom_entry_lects() {
    let (src, dst) = (open_stores(), open_stores());
    src.custom_dictionary.upsert(&CustomDictionaryRow::new_with_lect("hag", "客", 2)).unwrap();
    src.custom_dictionary.upsert(&CustomDictionaryRow::new_with_lect("hag", "客", 3)).unwrap();
    let bytes = export_backup(&src, "test", "0", 0).unwrap();
    import_backup(&dst, &bytes).unwrap();
    let lects: std::collections::BTreeSet<u32> =
        dst.custom_dictionary.all_rows().unwrap().iter().map(|r| r.lect).collect();
    assert_eq!(lects, [2, 3].into(), "lect must survive a v3 round trip");
}
```

**T2** in `csv.rs` tests
```rust
#[test]
fn multi_lect_csv_round_trip_bom_and_duplicate_readings() {
    let rows = [
        CustomDictionaryRow::new_with_lect("hag-ga", "客", 1),
        CustomDictionaryRow::new_with_lect("hag-gia", "客", 1), // second reading, same lect
        CustomDictionaryRow::new_with_lect("hag-ga", "客", 2),
    ];
    let back = CustomDictionaryCSV::decode(&CustomDictionaryCSV::encode(&rows), LIMIT).unwrap();
    let key = |r: &CustomDictionaryRow| (r.roman.clone(), r.hanji.clone(), r.lect);
    let mut want: Vec<_> = rows.iter().map(key).collect(); want.sort();
    let mut got: Vec<_> = back.iter().map(key).collect(); got.sort();
    assert_eq!(got, want, "no reading may be dropped");
    let bom = format!("\u{feff}{}", CustomDictionaryCSV::encode(&rows));
    assert_eq!(CustomDictionaryCSV::decode(&bom, LIMIT).unwrap().len(), want.len());
    let generic = [CustomDictionaryRow::new_with_lect("x", "字", 0)];
    assert_eq!(CustomDictionaryCSV::decode(&CustomDictionaryCSV::encode(&generic), LIMIT).unwrap().len(), 1);
}
```

**T3** `engine/userdata/tests/stores.rs`
```rust
#[test]
fn lect_sync_copies_never_evict_the_users_own_phrases_at_the_cap() {
    let store = LearnedPhraseStore::new(path, JournalMode::Delete, Arc::new(derive_custom_search_keys), 3);
    store.open_blocking();
    for h in ["甲", "乙", "丙"] { store.learn_phrase(h, "ka"); }
    store.learn_phrase_copies(&[("丁".into(), "ka".into())]).unwrap();
    let own: Vec<_> = store.all_rows().unwrap().into_iter().map(|r| r.hanji).collect();
    assert!(["甲","乙","丙"].iter().all(|h| own.contains(&h.to_string())));
}
```

**T4** `engine/dispatch/src/user_data/lect_sync.rs` tests: build a handle, `chmod 0444` (or drop the target directory) the 海陸 files after `stores_for_lect(2)`, run `sync(...)`, assert it returns an error / `added_words == 0` (currently it reports `added_words == 1`).

**T5** `engine/userdata/src/learning_records.rs` tests
```rust
#[test]
fn editing_a_copied_rows_count_makes_it_the_users_own() {
    let stores = open(dir);
    stores.frequency.record_copies(&[("台灣".into(), "tâi-uân".into())]).unwrap();
    let row = all(&stores, FREQUENCY).remove(0);
    set_count(&stores, FREQUENCY, &row, 5).unwrap();
    assert!(!stores.frequency.copied_pairs().unwrap().contains(&("台灣".into(), "tâi-uân".into())));
}
```

**T6 (privacy)** after `frequency.record("台灣","x")`, `delete_all()`: open the DB with raw rusqlite and assert `SELECT count(*) FROM lect_sync_block WHERE word LIKE '%台灣%'` is 0 (passes only after the hash fix).
