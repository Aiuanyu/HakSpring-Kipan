# Kipan whole-repo health check — 2026-12-22

Scope: the Kipan-only delta (`git diff a5016bf0d HEAD`, a5016bf0d = merge-base with upstream), at `f9d968060` (v0.7.1). Five read-only review batches ran in parallel (Sonnet), each writing a detailed report in this folder; findings were triaged, the clear ones re-verified and fixed on branch `fix/kipan-health-check-20261222` (Opus).

| Batch | Scope | Report |
|---|---|---|
| 1 | two-line converter, wasm, `hakfa-cli` | [batch1-two-line.md](batch1-two-line.md) |
| 2 | user data: lect sync, backup, CSV, ledger | [batch2-userdata.md](batch2-userdata.md) |
| 3 | phonetics tables, composing, lexicon, ranking | [batch3-phonetics-composing.md](batch3-phonetics-composing.md) |
| 4 | dictionary pipeline + data spot-check | [batch4-dictionary.md](batch4-dictionary.md) |
| 5 | Android / macOS Kipan UI and gloss lookup | [batch5-platforms.md](batch5-platforms.md) |

Batch reports mark each finding CONFIRMED (traced or run) or SUSPECTED. Only the items under "Fixed" below were re-run by the coordinator.

## 1. CI is red on `main`, and has been

Verified with `gh run list` / `gh run view --log-failed` on the v0.7.1 push:

| Workflow | Cause | Status after this branch |
|---|---|---|
| Engine | 27 failing tests. 26 are upstream Taigi-production-data tests (`*_prod`, `cross_mode_parity`, `predict_next`, `user_data_reads`, …) that assert Taigi words against the Hakfa dictionary. 1 is Kipan's own `lect_sync_real_dictionary` (stale fixture). Also: the engine is not `cargo fmt` clean. | Kipan test fixed. Taigi prod tests: **maintainer decision** (gate behind a feature / `#[ignore]` with a Kipan note / delete). |
| Desktop | `roster_defaults_and_keys` still expects 8 shortcut actions; Kipan has 11. | Fixed. |
| Android | Gradle cannot resolve plugin `org.gradle.toolchains.foojay-resolver-convention` 1.0.0 (`android/settings.gradle:12`). Last green: 2026-11-01. | Not fixed — needs a plugin version check. |
| Security | `cargo audit`: RUSTSEC-2026-0459 (libsqlite3-sys), -0649/-0650/-0659 (serde_json), -0486 (rustix). | Not fixed — a `cargo update` / deps PR (`/deps` skill). |
| macOS | Swift suite: 48 failures (candidate labels, settings store, shortcut actions, symbol picker, controller candidates). Reproduced locally (`make macos-libs && make -C macos test`: 773 tests, 48 failures). | Not triaged in depth. |

Engine locally (`cargo test --manifest-path engine/Cargo.toml --workspace --no-fail-fast`): 1,651 passed, 27 failed before this branch.

## 2. Fixed on this branch (verified)

| Commit | Fix | Verification |
|---|---|---|
| style(two-line) | `cargo fmt` of `engine/two-line` alone, so the fix diff stays readable | — |
| fix(two-line) | `extract_convertible_target` sliced at `idx + 1` after a 3-byte U+2028/U+2029 → panic across FFI. `can_segment_hakfa_ascii` was ~O(n⁴) (800 letters 5 s, 1,600 letters 78 s; Android passes 4,000 chars) → bounded by max syllable length, linear. Doc: multi-line `combinedText` uses a blank line. | 4 new tests; the U+2028 test panics on the old code; `cargo test -p two-line` 23/23 |
| fix(userdata) | CSV import strips a UTF-8 BOM (Excel "CSV UTF-8") — before, the header was missed and junk rows imported silently | new test fails without the fix; `cargo test -p userdata --lib` 46/46 |
| chore(demo) | `generate.sh` no longer hard-codes a maintainer home path (`KIPAN_OBS_DIR`, default under `$HOME`) | `bash -n` |
| docs | "Hakka" → "Hakfa" in comments and one Android test fixture (the MOE dictionary's English proper name and URLs left alone) | Android test not run |
| fix(macos) | gloss lookup: `sqlite3_bind_text` passed a temporary `NSString.utf8String` with `SQLITE_STATIC` (dangling pointer) → `SQLITE_TRANSIENT`; NULL text columns no longer trap | `swift test --filter GlossRepositoryTests` 3/3 against a real gloss.db (125,245 entries) |
| test(desktop) | shortcut roster test uses `ShortcutAction::ALL.len()` | `cargo test -p taigi-desktop-core --lib` 387/387 |
| test(dispatch) | `lect_sync_real_dictionary`: 下 now has two 海陸 readings with one toneless face, so 一下 is (correctly) skipped as ambiguous; fixture switched to 一擺 and asserts `rhid-bái` | passes |
| fix(android) | `GlossRepository` copied `gloss.db` only when absent: an app update never refreshed it and an interrupted copy stayed truncated forever. Now re-copies when the install's `lastUpdateTime` changes, via a temp file + rename | `:app:compileDebugKotlin` (see PR); no device test |

## 3. Open findings, ranked (need a decision or a dedicated PR)

High
1. **Dictionary data defects** (batch 4 F1, F2): curated words (企盤, 客源翠, 備份 …, 36 rows) enter as one fake syllable (`tl` with spaces, `syllable_count` 1) and add bogus syllables like `kipan` to `syllables.fst`; a 饒平 `x y(z w)` pattern glues two readings into one (`屋下` → `vùg-hǎvùg-kǎ`, 18+ rows), silently. Fix in `extract_and_build.js`, then `make dict` + `make build` + platform tests.
2. **Single-lect `.hakfa` backup loses each custom word's lect** (batch 2 B2-01): export drops `lect`, import hard-codes lect 1. Decide: carry `lect` in v3, or always export the v4 bundle.
3. **HPP finals table vs data** (batch 3 F1, batch 4 F3): `HAKFA_FINALS` rejects ~10.7k syllables of the shipped CSV (`iung`, `iug`, `iin`, `iid`, 詔安 `een`/`ioo` …), and two diverging copies of the tables exist (`engine/phonetics/src/hakfa_tables.rs`, `engine/two-line`). **Maintainer ruling** on which finals are real.

Medium
4. Lect sync swallows write errors but reports "added"; copies can evict the user's own rows at the cap and get re-added on every press (B2-04, B2-05).
5. Block ledger keeps the text of every deleted / wiped word; not cleared by reset (B2-06, privacy).
6. CSV export drops a second reading of the same Hanji per lect, fans a lect-0 row into six, O(n²) (B2-02).
7. Meinong 24→33 tone rewrite not applied to next-word predictions (batch 3 F5).
8. `tone-input.md` examples and 海陸 tone labels look wrong; `hpp-apostrophe.md` stale (batch 3 F9, F10) — **verify with the maintainer's lookup tool before editing**.
9. Android lookup "not found" text and web button use the original selection, not the typed query; DB reads on the main thread on both platforms; macOS converter can paste stale clipboard text (batch 5 F2, F3, F7).
10. Kipan-only UI strings hard-coded instead of the `i18n/hakfa/` overlay (`LearningRecordsPage` 26, `CustomDictionaryPage` 18, both lookup UIs) (batch 5 F8).
11. Two-line: when the current paragraph has no annotation, the converter falls back to the whole 4,000-char lookbehind (batch 1 F4) — documented as intended; decide whether to keep.

Low / housekeeping: see each batch report (wire-bit 25/26 collision, `merge_user_data.py` doubles counts, `build_hakfa.sh --deploy` backs up the wrong thing, non-deterministic `gloss.db`, pipelines hard-wire a sibling `../HakSpring` checkout, macOS `GlossRepositoryTests` pass vacuously without a gloss.db).

## 4. Questions for the maintainer

1. Taigi production tests in `engine/` — gate, ignore or delete? (Turns Engine CI green.)
2. HPP finals list: which of `iung iug iin iid een ioo eeu eem iai ued ion` are valid?
3. Per-lect backup: keep v3 with a `lect` field, or bundle-only?
4. The project's public contact address appears in UI strings as the contact address — intended public address? (Treated as intended; not changed.)
5. `AGENTS.md` itself contains local `/Users/<name>/…` paths (lines 135, 145, 146), which its own rule forbids for tracked files. Keep (maintainer instructions) or move to `CLAUDE.local.md`?

## 5. Not covered

iOS, Windows and Linux (still upstream behaviour); no device / emulator runs; `dictionary.bin` / `.fst` not rebuilt; macOS Swift failures and Android CI not root-caused.
