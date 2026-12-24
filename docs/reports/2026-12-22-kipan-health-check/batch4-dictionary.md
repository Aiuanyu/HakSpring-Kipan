# Batch 4 — Hakfa dictionary build pipeline and data

Reviewer: read-only. All scratch work is in `/tmp/kipan-hc/` (`dictcheck.py`, `fin.py`, `glue.py`, `gl.py`, plus a patched copy of the pipeline in `rc/` and `rc2/`). Nothing in the repo was edited.

Note: `git status` showed ` M engine/two-line/src/lib.rs` while I worked. I did not touch it; some other session did.

## 0. What I verified, and how

| Claim | How | Result |
|---|---|---|
| Pipeline is deterministic for `dictionary.bin` inputs | Ran `extract_and_build.js` from a copy in `/tmp` against the current HakSpring checkout. Ran `--lect 四` and `--lect 平 --dump-records` twice each, and the full `--lect all` build twice. | Dumps byte-identical. Merged `hakspring.csv` byte-identical across the two runs. |
| Committed `hakspring.csv` equals a rebuild | Compared the rebuild (with `hakfa_unigrams.json`) to the committed CSV, sorted. | 168,662 rows in both. 9 rows differ each way (see F13). |
| `build_hakfa_gloss_db.py` deterministic | Ran it twice (patched `OUTPUT_DB` to `/tmp`). | **Not deterministic**: md5 differs (F7). |
| Data spot-check | `/tmp/kipan-hc/dictcheck.py`, `fin.py`, `glue.py` over `dictionary/sources/official/hakspring/data/hakspring.csv` (168,662 rows, 6 lects). It is the only dictionary data file in git besides the binaries in `assets/dictionaries/`. `hakfa_unigrams.json` is a word-count table. | See section 2. |

Not run: `fst-builder` (not built), so I did not compare `dictionary.bin`/`.fst` byte for byte. `engine/` was not rebuilt.

## 1. Findings (13)

### F1 — HIGH — Curated words (企盤, 客源翠, 備份 …) enter the dictionary as one fake syllable
- File: `dictionary/sources/official/hakspring/extract_and_build.js` step 2b, lines ~937–968 (the `curatedJsonPath` block). Source data: `HakSpring/data/curated/加詞-*.json`, which really holds multi-syllable words (`cur-4,企盤,kí pǎn,ki24 pan11`).
- What is wrong: the block treats `parts[2]` as one syllable. It does `parseSyllableTone(syll)` on the whole string, which strips spaces. It writes `tl: syll` (spaces kept, not `-`), `tl_num` from the fused string, `tl_abbrev: ''`, `syllable_count: 1` and `syllables: [notone]`.
- CONFIRMED on the committed CSV (and on a rebuild), 6 rows per lect:
  - `"企盤","kí pǎn","kipan6","kipan","",5000,1,64,四` (CSV row 140316)
  - `"客源翠","hàg ngiěn cui","hagngiencui6",…` (CSV row 140317)
  - Also 備份 / 儲存 / 字型 / 介面, in all 6 lects (36 rows), plus `喺 --he` (3 rows, `tl` begins with `--`).
- Effects:
  - `tl` contains spaces where every other row uses `-`.
  - `tl_num` carries one tone for the whole string: `kipan6`. That is wrong for a two-syllable word and is the fused string.
  - `syllable_count` is 1. Anything that reads that field for lattice or segmentation sees a 1-syllable word with 2–3 Hanji.
  - The inventory step adds the fake "syllables" `kipan`, `hagngiencui`, `pifun`, `cucun`, `siihin`, `giemien` (and `kipan1`…`kipan8`) to `syllables.fst`. The syllabifier is told these are legal single syllables.
  - `tl_abbrev` is empty, so abbreviation typing (`kp`) cannot reach these words.
- Suggested fix: send curated rows through the same path as cert/GIP rows: `processWordPhoneticPairs(word, display)` and the shared `parseSyllableTone` / `tokens.join('-')` / `deriveHakfaAbbrev` code. Better, extract the "pair → record" body (it is duplicated three times: cert loop, GIP loop, curated/supp) into one `makeRecord(word, phonetic, extra)`. Decide how 輕聲 `--he` (query `he0`) is represented; that needs the maintainer.
- Suggested test (add a post-build assertion in the script, also useful for F2):
  ```js
  for (const r of records) {
    const n = r.tl.split('-').filter(Boolean).length;
    if (/\s/.test(r.tl) || r.syllable_count !== Math.min(n, 4) || r.syllables.length !== n)
      throw new Error(`[Assertion] ${r.word}: tl="${r.tl}" count=${r.syllable_count}`);
  }
  ```
  Allow-list `--he`.

### F2 — HIGH — "word(alt reading)" with a spaced alternative glues two readings into one string (18+ rows, 饒平)
- File: `extract_and_build.js`, `expandParens` (lines ~234–285), final `else` branch ~278–282.
- Input shape: cert 饒平 `vùg hǎ(vùg kǎ)【…】` for headword 屋下. This is a paren glued to the last syllable, with a space inside the paren.
  - `expandTightSyllableParens` does not match, because its regex forbids whitespace inside the parens.
  - The "spaced" branch does not match, because it needs whitespace before `(`.
  - `mWord` is null, so control reaches `cleanP = phonetic.replace(/[（\(\)）]/g,'')`, which deletes the parentheses and concatenates both readings.
- CONFIRMED in the shipped CSV, all lect `平`, `bitmask` 2 (cert) unless noted. `tl` is one string with no separator between the two readings:

| CSV row | word | tl |
|---|---|---|
| 497 | 屋下 | `vùg-hǎvùg-kǎ` |
| 1768 | 電話 | `tién-fátién-fà` |
| 6310 | 表演 | `biàu-rhiěnbiàu-rhǎn` |
| 6478 | 垃圾 | `lèb-sèblà-sàb` |
| 9520 | 平等 | `pin-dènpiang-dèn` |
| 16958 | 揀食 | `gàn-shedgièn-shid` |
| 17641 | 牙膏 | `nga-gǎunga-gǒ` |
| 95340 | 臭尿馦 | `chiù-ngiáu-hěmchiù-náu-hiǎm` |
| 95498 | 溜走 | `tiù-zèuliù-zèu` |
| 122266 | 發性 | `bòd-siàngfàd-sìn` |
| 123468 | 輪食 | `lùn-siidlìn-sed` |
| 124917 | 綑綑碾 | `gùn-gùn-zhànkùn-kùn-chàn` |
| 128077 | 面藕藕 | `mièn-ngiǎu-ngiǎumièn-niǎu-niǎu` |
| 128287 | 冷泧泧 | `lěn-vèd-vèdlěn-vàd-vàd` |
| 128311 | 水泧泧 | `fì-vèd-vèdfì-vàd-vàd` |

  (`glue.py` found 19 饒平 rows with a syllable of more than 7 letters or two tone marks.) Each row has 2 Hanji but 3 or 4 `-` groups, and one "syllable" is a pair like `hǎvùg`. Typing `vugha` finds 屋下, but the committed romanisation is garbage. The expected output is the two rows `vùg-hǎ` and `vùg-kǎ`.
- The build prints no warning for these.
- Fix: in `expandParens`, add a branch for a headword without parens and a reading with a paren glued to a syllable but containing whitespace. Or loosen `expandTightSyllableParens`' regex to allow the content to have spaces and use `headwordLength` to decide between "replace one syllable" and "replace whole reading". Generalising: any `else` fallthrough that deletes parentheses should instead `readingProblems.push(...)` and drop the row.
- Test: the JS file exports nothing, so there is no test. Guard the CLI part with `if (require.main === module)` and export `processWordPhoneticPairs`:
  ```js
  assert.deepEqual(
    processWordPhoneticPairs('屋下', 'vùg hǎ(vùg kǎ)').map(p => p.phonetic).sort(),
    ['vùg hǎ', 'vùg kǎ']);
  ```
  plus the same for 垃圾 `lèb sèb(là sàb)`.
- Also add the cheap global assertion: `parsedSylls.length` must equal `headwordLength(word)` for every record, or be logged. See section 2(d), where 45 non-curated rows break this.

### F3 — HIGH (needs maintainer) — `HAKFA_FINALS` rejects 10,733 syllables of the shipped dictionary
- File: `engine/phonetics/src/hakfa_tables.rs` `HAKFA_FINALS` (lines ~48–74) versus the CSV.
- CONFIRMED by `dictcheck.py`/`fin.py`, which use the Rust tables parsed literally (25 initials, 104 finals) and strip tone marks. 10,111 rows (of 168,662) contain at least one syllable that `is_valid_hakfa_syllable` would reject. After removing the glue rows from F2, the top missing finals by syllable occurrences are:

| final (after longest-initial strip) | occurrences | lects | example |
|---|---|---|---|
| iung | 2,266 | all six | 用 `rhiung` |
| iug | 1,647 | 四南海大平 | 肉 `ngiùg` |
| iin | 1,296 | 四南平 | 身體 `síin-tì` |
| iid | 1,113 | 四南平 | 食 `siid` |
| ioo | 1,105 | 安 | 少 `shiôo` |
| een | 976 | 安 | 年 `nèen` |
| eeu | 388 | 安 | 條 `tèeu` |
| ion | 358 | 四南海大平 | 全部 `ciòn-pu` |
| eem | 245 | 安 | 喊 `hêem` |
| iim | 226 | 四南平 | 針 `zǐim` |
| iib | 212 | 四南平 | 十 `siib` |
| ued | 174 | 四南海平 | 國 `guèd` |
| eed | 172 | 安 | 八 `béed` |
| iem | 105 | all | 弇 `gièm` |
| iai | 86 | 南 | 世界 `sii-giai` |

  There are 51 distinct failing finals in total. Also `ň`/`ǹ` (the syllable "n" is not a final; `m`/`ng` are listed but `n` is not): 36 empty-final hits (你 `ň`/`hň`), plus `ainn`, `uainn`, `iaunn`, `iann`, `ioi`, `iod`, `iud`, `om` (a handful each).
- Why it matters: `canonicalize_hakfa_syllable` / `is_valid_hakfa_syllable` are the engine's syllable gate (the docs call them the authority). A user typing 用 (`iung`), 肉, 食, 十 (`siib`), 身 or any 詔安 `-een/-eeu/-ioo` word hits a table that says the syllable does not exist.
- I do not know whether the table is wrong or the data is. HPP stop finals are `b d g`, and `iid`/`iib`/`iig` in 四縣 look consistent with that. This needs the maintainer, and I did not judge phonetic correctness. Note one internal oddity: the table lists `iun` but not `iung`, and `iinn` but not `iin`. The doc comment in the table says "iun" too.
- I could not find callers outside `hakfa_tables.rs` in the time available (the grep with `--include` failed in zsh; re-run it). If there are none, this is dead validation. If there are, it is a live correctness bug.
- Test sketch (a data-driven Rust test over `assets/dictionaries/` or a pytest over `hakspring.csv`, run in CI; it fails today):
  ```python
  bad = [r for r in rows if any(not valid(strip(s)) for s in r['tl'].split('-'))]
  assert not bad, f"{len(bad)} rows have syllables outside HAKFA_INITIALS×HAKFA_FINALS"
  ```

### F4 — MEDIUM — `build_hakfa.sh --deploy` backs up the wrong thing and the flag is vestigial
- File: `dictionary/build_hakfa.sh` lines 35–51 versus `extract_and_build.js` `outDirs` (lines ~1128–1134).
- When `isShipLect` (the default, no `--lect` arg), the JS already writes `dictionary.bin`/`.fst`/`syllables.fst` straight into `assets/dictionaries/`, and `build_hakfa_association.py` copies `association.bin` there too (when the directory exists). By the time `--deploy` runs, the "original Taigi dictionary" it backs up to `backup_taigi/` is the new Hakfa one. CONFIRMED by reading. `assets/dictionaries/` in git contains the Hakfa files, so `backup_taigi/` is never a Taigi backup.
- So a build without `--deploy` already replaces the shipped assets, and `--deploy` only re-copies identical files.
- The header comment also says "TKDB v3" while the JS writes v4.
- Fix: delete the `--deploy` block and the false "backup" claim, or make the JS write only `output/hakfa` and let `--deploy` be the sole copier. State the real behaviour in the script header.

### F5 — MEDIUM — Cross-lect contamination in `association.bin`
- File: `dictionary/tools/build_hakfa_association.py` lines ~99–150.
- The builder reads all six lects of `hakspring.csv`. It never looks at the `lect` column.
  - `pair_counts` sums `freq` over six lects, so the count is inflated about 6× and is dominated by whichever lect has the most rows (饒平 34,554).
  - `pair_tl` and `dict_word_to_tl` take the first row that resolves. The CSV is sorted by frequency, so the reading shown in the next-word suggestion is whichever lect's row sorts first, regardless of the user's lect.
- Concrete scenario: 海陸 user selects 大, and the suggested next syllable carries a 四縣 diacritic (`gá` vs the 海陸 mark), because 四縣 sorts before 海陸 on frequency ties.
- Even without lects, `dict_char_to_tl` picks per-character readings by max frequency across lects.
- `association.bin` has no lect field (TKWA v2), so a fix means either one association file per lect (like `user_frequency.<id>.db`) or a lect byte in each entry. Needs a design decision. A minimal mitigation: build only from 四縣 rows and document it.
- Test sketch: build a tiny CSV with the same Hanji pair in two lects with different tones, and assert the entry for each lect has its own reading.

### F6 — MEDIUM — `walker_cost` tier thresholds are applied to the boosted frequency
- File: `dictionary/sources/official/hakspring/tkdb_v4.js` `walkerCost` (prior tiers at 50000/45000/40000/35000/30000) versus `boostFrequency` (adds up to +8000), both used in `extract_and_build.js`.
- `walkerCost(r.word, r.freq)` is called with the already-boosted frequency. A 高 (30000) word with a large corpus count becomes 38000 and gets the 35000-tier prior (0.15) instead of 0.05. A 中高 (35000) word can reach 43000 → the 40000-tier prior. A 中 (40000) word can reach 45000+ → the 初 prior. A GIP word (35000–35800 + boost) is pushed into the 40000/45000 tiers too.
- Also the ×0.8, ×0.5 (南 derived/pending) and ×0.98 scales shift tiers.
- Is this intended? The comment says "Lidstone Informed Prior by source". If intended, document it. If not, pass the unboosted tier (or the source bitmask) to `walkerCost`. Needs maintainer. SUSPECTED, not measured.
- Related: `walkerCost` returns `cost` clamped to `0xfffe`, and the fallback branch throws on out-of-range. `recordV4` (the v3→v4 CLI at the bottom of the file) calls `walkerCost(frequency)` with one argument, so `word` is a number and `[...word]` throws `TypeError: word is not iterable`. CONFIRMED by reading (the signature is `(word, frequency)`). The CLI is the only v3→v4 path, and it is dead code now (nothing in the repo produces v3), so this is a nit: delete `recordV4`/`upgradeFile`.
- Separate silent fallback: if `hakfa_unigrams.json` fails to parse, `tkdb_v4.js` prints a warning and switches to the Taigi-era baseline formula. Per AGENTS "No redundant fallback" this should be a hard error for the shipped build. A missing file also silently selects the baseline.

### F7 — MEDIUM — `gloss.db` build is non-deterministic and keyed by (word, lect) only
- File: `tools/build_hakfa_gloss_db.py`.
- Determinism: `synonym_rows` is a `set` of tuples, `list(synonym_rows)` is fed to `executemany`. String hashes vary per process, so row order in `synonyms` (rowid) changes every build. CONFIRMED: two runs gave md5 `99148cf0…` vs `fc76670c…` with identical counts (125,245 entries, 201,961 synonyms). The DB is untracked, so this only hurts reproducibility and diff-based checks. Fix: `sorted(synonym_rows)`.
- Identity: `entry_map` is keyed `(word, lect_id)`. This breaks Core Principle 6 (word identity = (Hanji, canonical reading)): all readings of a polyphone collapse to the first one seen and the first gloss. The first writer wins (`reading_hpp`, `gloss`), and only certification rows ever set `reading_hpp`. For GIP-only words the card shows the raw GIP reading column (e.g. `特là sàb 又俗音lèb sèb`).
- Latent: `cert_dir.glob(f"*{search_char}*.csv")` takes every year present. Today only `115*` exists in the HakSpring checkout, so it is harmless. As soon as `113*`/`114*` files coexist, `sorted()` puts the oldest first and its gloss wins, while `extract_and_build.js` uses the newest complete year only. SUSPECTED (not triggerable today).
- Silent skip: `if not word_col or not reading_col or not gloss_col: continue` drops a whole cert file with no message.
- Test sketch: with two fake cert CSVs for the same Hanji and different readings, assert two `entries` rows.

### F8 — MEDIUM — `hakfa_overlay.apply` corrupts a key when a Kipan-only entry later appears upstream
- File: `tools/i18n/hakfa_overlay.py` lines ~51–62.
- A Kipan-only key is declared as a full entry `{ "scope": …, "values": … }`. The "key exists upstream" branch assumes the overlay value is a flat `lang -> text` map. If upstream later adds the same key (the merge scenario the doc describes), the overlay entry is merged as language names.
- CONFIRMED by running it:
  ```
  overlay: {"k": {"scope": S, "values": {"hakha": "y"}}}   upstream: k = {"hanji": "x"}
  → values == {'scope': {...}, 'values': {'hakha': 'y'}, 'taiha': 'x'}
  ```
  No error is raised here. Whether `i18n_lib` validation rejects `scope`/`values` as languages later is outside this file.
- Fix: in the upstream-key branch, reject `isinstance(values, dict) and "scope" in values and "values" in values` with a message like "now exists upstream: reduce to a language map".
- Test (add to `test_hakfa_overlay.py`):
  ```python
  def test_full_entry_for_key_that_exists_upstream_rejected(self):
      self._write("i18n/hakfa/ns.json", {"namespace": "ns", "keys": {"k": {"scope": SCOPE, "values": {"hakha": "y"}}}})
      with self.assertRaises(ValueError):
          hakfa_overlay.apply("ns", _base({"k": {"hanji": "x"}}), self.root)
  ```

### F9 — LOW — `translate_content_to_hakfa.py` leaves Taigi text without notice
- File: `tools/i18n/translate_content_to_hakfa.py` `update_content` (lines ~300–345).
- CONFIRMED: `features.displayModes` has 6 paragraphs in `i18n/content/features.json` but the script supplies 5. The sixth (`說明：本企盤介面講著个『諸夏字』…`) is silently untouched and its `tailo`/`poj` rows stay Taigi. The reverse (more updates than paragraphs) would raise `IndexError`.
- The script only writes the `hanji` field. `tailo`, `poj`, `en`, `ja` keep upstream Taigi/English values. For example `displayModes[4]` now says in `hanji` "客語各腔拼音" but its `en` still says "work with Pe̍h-ōe-jī and Tâi-lô". The doc `i18n-overlay.md` says `i18n/content/*.json` is "upstream; not covered by the overlay yet", yet this script rewrites it, so the next upstream merge will conflict on these files (changed in Kipan: 141 + 24 lines).
- Fix: assert `len(entry["paragraphs"]) == len(u["paragraphs"])` and that every id in the file is in the updates map, so a new upstream paragraph fails loudly.
- Idempotence is fine: `json.dumps(indent=2)` reproduces the committed files, and the Android/iOS copies are identical to `i18n/content/*.json`.

### F10 — LOW — Doc drift (docs/hakfa/lect.md, supp-dict.md)
All CONFIRMED against the code or a rebuild.
1. `lect.md` § Build says `--lect` "defaults to `四`; any other value fails". Code: the default is `all`, and all six lects build.
2. `lect.md` says inputs are `data/cert/113<lect><level>.json` and `data/gip/20250630-<lect>.json`. Code uses the newest complete cert year (115) and newest GIP date (20261020) (`latestCertYear`, `latestGipDate`).
3. `lect.md` and `supp-dict.md` say readings that differ only in tone are keyed by "headword + toneless spelling" and "collapse into one row". The code keys by `word|normTL` (toned), per Core Principle 6. The CSV has 473 supplement groups with the same lect + Hanji + toneless spelling and different toned spellings (e.g. `南 仔 e / é`, `南 下 ha / há`, `海 家 ga / gà`).
4. `supp-dict.md`: "Frequency … always below real dictionary words (≥ 19,000)". The CSV minimum for a non-supplement row is 15,000 (南 pending ×0.5; 1,123 rows below 19,000). Also the supplement formula omits the 擬音 (900), 沿襲 (1,200) and curated (5,000) tiers.
5. `lect.md`: "Certification already outranks MOE through frequency (30,000–50,000 vs. ≤ 20,000)". MOE rows are 35,000–36,000+ in the current build, higher than 認證 高 (30,000).
6. `lect.md` § Sub-lect readings is headed "(planned)" and says Kipan "does not derive readings itself". The code derives South Sixian readings (`ruleIen`, `buildSouthTable`) and the doc's own later section describes it.
7. Stale numbers: lect.md says 35 Meinong records, 7 merged; a rebuild logs 20 merged. South stand-ins: doc 625 words/635 rows/52 derived, 95.5% whole-word accuracy; rebuild logs 676 words/689 rows/59 derived, 96.2%/98.0%.
8. `build_hakfa.sh` header says TKDB v3; `build_hakfa_unigrams.py` docstring cites 16,653/23,071/"90萬字" while the committed JSON says 27,094 sentences/439,390 chars, and the JSON `description` string differs from what the script now writes (the committed `hakfa_unigrams.json` was not produced by the current script, or was hand-edited).
9. `platform-matrix.py` feature "腔別 (lects)" says "(Xiien / Namxiian / Hoiliug)" and matches only those 3 of 6 names (`Taibu`/`Ngiaupin`/`Zhioon` are not searched), so the count under-reports.

### F11 — LOW — `platform-matrix.py` skips by absolute path components
- File: `tools/hakfa/platform-matrix.py` `source_files`: `any(part in SKIP_PARTS for part in path.parts)`.
- `path` is absolute, so a checkout under any directory named `build`, `test`, `tests`, `target`, `proto`… (e.g. `/build/…`, `/tmp/test/…`, a CI workspace `…/build/repo`) makes every file skipped and the matrix all `-`; `--check` then reports "stale" or `--write` rewrites it empty. SUSPECTED for such paths, CONFIRMED by reading. Today `--check` passes (checkout is under `…/orca/workspaces/…`).
- Fix: `path.relative_to(ROOT).parts`.
- Test: `source_files` on a tmp tree rooted under `…/build/x/` expecting the files.
- Also `--write` raises an unhelpful `ValueError: not enough values to unpack` if the `<!-- matrix:begin -->` markers are missing (nit).

### F12 — LOW — Pipelines hard-wire a sibling `../HakSpring` checkout (worktrees break)
- `extract_and_build.js`, `build_hakfa_unigrams.py`, `build_hakfa_gloss_db.py` honour `HAKSPRING_ROOT` but default to `REPO_ROOT/../HakSpring`. `lect-matrix.py` takes a data-directory argument, not the env variable. `tools/build_hakfa_dict.py` honours neither. In this worktree layout (`…/workspaces/HakSpring-Kipan/sevengill`) `../HakSpring` does not exist: CONFIRMED, `…/HakSpring-Kipan/` holds only `kokanee` and `sevengill`. `extract_and_build.js` then fails with a raw `Cannot find module '…/HakSpring/js/variant-parser.js'` at the top-level `require`, before any helpful message. `build_hakfa.sh` does not mention `HAKSPRING_ROOT`.
- Fix: one shared check that prints "set HAKSPRING_ROOT" up front. Make `lect-matrix.py` read the env variable too.

### F13 — LOW — Committed outputs lag the data, and some build outputs are time-dependent
- A rebuild of `hakspring.csv` with the current HakSpring data (`2026120401`) differs from the committed CSV in 9 rows each way (same row count 168,662). Examples: committed `因由` has two 1-syllable rows (`rhǐn`, `rhiù`; CSV rows 46091–46092) where the rebuild produces one 2-syllable row `rhǐn-rhiù`; committed `哩` curated frequency 1100 vs 5000; committed 搣衰人 has a 2-syllable and a 3-syllable row, rebuild only the 3-syllable one; committed 瓦析仔 `ngà-sàg` (2 syll for 3 Hanji) vs `ngà-sàg-è`. `assets/dictionaries/data_version.json` says `2026112117`.
- Either the data moved on after the last build or the CSV was built with an older script. The rebuild also fixes some of F2-class rows (十字路口, 怙杖顛倒怙撐, 瓦析仔), so the **committed data contains known-bad rows that the current script no longer emits**. Rebuilding would fix those but not F1/F2.
- Non-determinism that is by design: `data_version.json` carries `built_at: new Date().toISOString()`; `association.bin` embeds `build_ts = int(time.time())` (and ties are stable); `dictionary.bin` has the hard-coded `build_ts 20261007`. So `assets/dictionaries/association.bin` and `data_version.json` change on every build even when nothing changed, which creates noisy diffs. Consider SOURCE_DATE_EPOCH.

## 2. Data spot-check (per lect)

Script: `/tmp/kipan-hc/dictcheck.py` (HPP initials/finals parsed straight from `hakfa_tables.rs`), `fin.py`, `glue.py`. Source: `dictionary/sources/official/hakspring/data/hakspring.csv`, 168,662 rows: 平 34,554, 南 28,793, 海 26,608, 四 26,350, 安 26,245, 大 26,112.

| Check | 四 | 南 | 海 | 大 | 平 | 安 | Total |
|---|---:|---:|---:|---:|---:|---:|---:|
| (a) rows with ≥1 syllable outside HPP initial×final tables | 2,003 | 2,298 | 689 | 682 | 1,348 | 3,091 | 10,111 |
| (b) duplicate (lect, Hanji, tl) | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| (b') duplicate (lect, Hanji, tl_num) | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| (c) empty Hanji | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| (c) whitespace in Hanji | 0 | 1 | 0 | 0 | 0 | 0 | 1 |
| (c) PUA (U+E000–F8FF, planes 15/16) | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| (c) zero-width/BOM/NBSP/U+FFFD | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| (d) syllable count ≠ Hanji count (rows with Latin/punct. excluded) | 10 | 21 | 8 | 10 | 25 | 15 | 89 |
| (e) `tl_notone` ≠ stripped `tl` | 6 | 6 | 6 | 6 | 6 | 6 | 36 (all curated, F1) |
| (f) `syllable_count` ≠ min(len(tl split '-'), 4) | 1 | 1 | 0 | 0 | 1 | 0 | 3 (`--he`) |
| rows skipped by (d) because Latin/digit/punct. | 373 | 397 | 373 | 395 | 378 | 270 | 2,186 |

(a) — 10,733 syllable occurrences fall in 51 distinct finals: see F3 for the top 15 with counts and examples. About 20 of the 10,111 are glue rows (F2) or curated rows (F1) rather than table gaps.

(b) — Zero duplicates. The pipeline key is `word|toned-tl`, which guarantees it. Cross-lect duplicates (same Hanji and reading in different lects) are intended and not counted. 473 supplement groups share lect + Hanji + toneless spelling and differ only in tone (see F10 point 3).

(c) — Single sample (CSV row 117242, 南): `'一 □錢'`, `tl` `ìd-jiám-qiěn`. A space inside a Hanji headword. `cellWord` removes line breaks only. Also: 46 rows have the bare placeholder `□` as Hanji (e.g. 海 `□` = `giā`, `hām`; 平 10, 安 10, 大 9, 海 8, 南 8, 四 1), and 17 rows contain Bopomofo `ㄤ` (e.g. 平 `鼻ㄤㄤ`, `ㄤ鼻`). The PUA path deliberately rejects unmapped PUA characters because they render as boxes ("候選會變方框"), yet `□` rows (which also render as a box-like glyph) are kept. Needs maintainer: intended or not?

(d) — After removing headwords that contain Latin/digits/punctuation or `─` (歇後語 `──` is a my-check artefact: the pipeline counts it correctly), 45 non-curated rows remain, all listed by `glue.py`:
  - 18 are F2 glue rows (all 平),
  - 5 are `幾下 giá` (四 4405, 海 4406, 平 4408, 安 4409, 南 137866): a 合音 (contraction) reading attached to a 2-character headword, though `DROP_NOTES` says contractions are dropped. The source cert rows list `giá` as the reading itself (`幾下 giá【gia】`), so the drop does not apply. Needs maintainer,
  - 𠊎等 `nén` (南, row 6414, **frequency 47,727**, rank in the top ~600): the external HakSpring `variant-parser.js` splits cert `ngǎi dén(nén)` into a 南 variant `ngǎi dén` and a Meinong variant `nén`, and Kipan stores the lone `nén` as the full reading of the 2-character word, flagged as Meinong. Candidate for 𠊎等 → "nén" 1 syllable, 2 characters. CONFIRMED by tracing,
  - 第一尾 `tid-mí` (四 10099, 南 10238), 窟肚 `sùi-fùd-dù`, 屙膿合滑血 (5 lects), 赴毋會著, 做麼个, 頷頷子食/排子骨 (安, two reading fragments per word), 因由 (安, split into two 1-syllable rows), 搣衰人, 十字路口, 怙杖顛倒怙撐 (大),
  - `㿸` (大, row 106842): one Hanji with a 9-syllable reading `sām-ngiěn-mǒ-sê-shīn-màn-màn-ân-dō`, which looks like a gloss sentence rather than a reading.
  Several of these come from variant assignment (`assignVariantReadings`) or from source rows that differ in length. There is no build-time check that `syllables == headwordLength(word)`. That one assertion would have caught F1, F2, the 𠊎等 case and the 㿸 row. Recommend adding it as a logged warning with an allow-list.

## 3. Determinism and silent drops

Determinism (CONFIRMED unless stated):
- `extract_and_build.js`: stable. There is no iteration over unordered keys that affects output: `Map` insertion order, `Array.sort` is stable (Node ≥ 11), `syllableKeys` is `sort()`ed. Two `--lect all` builds produced byte-identical `hakspring.csv`. `fstLines` order is deterministic. Exceptions by design: `data_version.json.built_at`.
- `build_hakfa_association.py`: `grouped` is sorted by key, entries by count (stable, insertion order from CSV), cut to 30. Deterministic except `build_ts = int(time.time())` in the header.
- `build_hakfa_unigrams.py`: deterministic (`sorted(glob)`, `Counter` insertion order). `build_hakfa_gloss_db.py`: **not deterministic** (F7).
- Circular input: `hakfa_unigrams.json` is computed from `hakspring.csv` (the previous build's output), and `extract_and_build.js` reads the JSON to boost frequency and compute `walker_cost`. A clean checkout therefore depends on the committed JSON, and the result of the first build after a data change differs from the second. `build_hakfa.sh` does not run `build_hakfa_unigrams.py`, and no document states the required order.

Silent drops (rows removed without a log line):
1. `extract_and_build.js`: `if (parts.length < 4) continue;` (cert and GIP loops). Measured count with the current data: 0, but it is unlogged.
2. Any line that yields zero `pairs` is silent (151–469 rows per lect). I instrumented a copy: most are placeholders (`此腔無此詞條`, empty rows, headwords with `…`), which is fine. Real headwords are also dropped: 南 `流 liǔ`, `跳 tiau/tiǎu`, `畫 fa/vag`, `該 ge` (no 南四縣 evidence, counted only in the aggregate "完全無（毋收）" number); a log should name them.
3. `if (parsedSylls.length === 0) continue;` (cert, GIP): no log.
4. Curated and supplement blocks: `if (!word || !syll) continue;` and `if (map.has(...)) continue;` (an existing key wins silently over the supplement/curated row).
5. `readingProblems` is printed only at the end and deduped, so it is the one mechanism that works. It printed 2–17 problems per lect. These are rows removed or mis-split because of syntax that is not understood, listed for human review. One of them, `無 mo 句末表疑問時 ，變讀為mō 、mǒ` (平), shows a prose annotation reaching the reading parser.
6. `resolvePua` returns `null` for unmapped PUA and the build logs it. Currently 0 unmapped.
7. `build_hakfa_gloss_db.py`: cert files with a missing column are skipped silently (F7). `translate_content_to_hakfa.py`: extra or missing paragraphs and unmatched ids are silent (F9).
8. `build_hakfa_association.py` counts `skipped_count` for entries with no romanisation and prints one number.
9. `tools/build_hakfa_dict.py` is legacy and unreferenced: it reads only `113四*` plus `20250630-四`, splits CSV lines with `split(",")` (not quote aware), reads the data from `../HakSpring/data` without the env variable, writes TKDB v3, and silently skips missing files. Nothing in `Makefile`, `build_hakfa.sh` or docs calls it, and its output would not be loadable (v3 vs v4). Dead code: delete.

## 4. Smaller observations (nit)
- `translate_content_to_hakfa.py` writes `i18n/content/*.json` with no trailing newline (matches the committed files today).
- `extract_and_build.js` leaves the temp dir `hakfa-all-*` behind when a child lect build fails (the `rmSync` comes after the throw).
- `isCheckedCoda` in `extract_and_build.js` treats `p`/`t`/`k` finals as stop codas for default-tone assignment, and `parseSyllableTone` gives tone `4` to an unmarked checked syllable but `3` to a `grave` checked syllable and to 31 `grave` (四縣: both 31 and 2 are `grave`), so `tl_num` for `fàd` (2) and `fà` (31) are `fad3` vs `fa3`. Needs maintainer: the doc comment in `hakfa_tables.rs` numbers tones differently (`4` for 陰入), and `strip_hakfa_tone_mark` maps checked grave to `4`. The two tone-number schemes disagree (the JS gives grave+checked = `3`). I could not confirm which consumer reads `tl_num`. SUSPECTED.
- The project's public contact address appears as the UI contact string in `i18n/hakfa/home.json` (key `emailLink`, all six languages) and in generated Android/desktop strings and `engine/two-line/src/lib.rs`. AGENTS says no real emails in tracked files. It is probably the project's public contact address by design. Needs maintainer. Separately, `AGENTS.md` and `tools/hakfa/demo-video/generate.sh` contain `/Users/<name>/…` paths, which the same rule forbids (outside this batch's files, found by grep).

## 5. Test gaps and ready-to-paste tests

Nothing tests `extract_and_build.js` (1,409 lines of parsing rules: only `dictionary/tests/test_hakspring_variants.py`, 3 tests that read the committed CSV). `tools/build_hakfa_*.py`, `build_hakfa_association.py`, `lect-matrix.py`, `platform-matrix.py` and `translate_content_to_hakfa.py` have no tests.

1. **CSV invariants (pytest, no HakSpring checkout needed)** — would have caught F1, F2, F3 and the 𠊎等 row; add to `dictionary/tests/`:
```python
def test_every_row_is_well_formed():
    for n, r in enumerate(_all_rows(), 2):
        sy = r["tl"].split("-")
        assert all(sy) and " " not in r["tl"], (n, r)            # F1/F2 shapes
        assert int(r["syllable_count"]) == min(len(sy), 4), (n, r)
        assert r["tl_notone"] == "".join(strip_tone(s) for s in sy), (n, r)
        assert all(len(s) <= 9 for s in sy), (n, r)               # glued readings
def test_word_len_matches_syllables():
    ALLOW = {("四","喺"), ...}   # reviewed exceptions
    bad = [r for r in _all_rows() if is_pure_hanzi(r["word"]) and len(r["word"]) != len(r["tl"].split("-")) and (r["lect"], r["word"]) not in ALLOW]
    assert not bad, bad[:10]
```
2. **`expandParens` unit test** (needs the guarded `module.exports`): see F2.
3. **Overlay full-entry-for-existing-key** test: see F8.
4. **Association per-lect reading** test: tiny CSV with 大家 in 四 and 海 with different tone marks, assert the entry's `next_tl` follows the lect (or document that only 四縣 is used).
5. **`platform-matrix` path test**: create a temp tree under `…/build/x/ios/Sources/A.swift` containing `SyncLects`, point `ROOT` at it, assert the iOS cell is 1.

## 6. Priorities
1. F1 and F2 first: they put malformed rows (spaces, glued readings) into the shipped dictionary and the syllable inventory, and F2's pattern is silent. Add the (syllables == headword length) assertion.
2. F3 needs the maintainer's ruling on whether the finals table or the dictionary is wrong. It is the largest-volume anomaly (10.7k syllables), and `HAKFA_FINALS` is documented as the authority.
3. F4/F5/F6 are design clean-ups. F7–F13 are low risk.
