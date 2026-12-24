# Pocket dictionary database (`gloss.db`)

The definitions behind the macOS lookup panel and the Android text-selection lookup. Built by `tools/build_hakfa_gloss_db.py` (`make gloss-db`, also part of `make build`) from a HakSpring checkout (`HAKSPRING_ROOT`, default `../HakSpring`); not tracked in git. It is not typing data: candidates come from `extract_and_build.js`.

## One row per reading

`entries` holds one row per (`word`, `lect_id`, `reading`) — project-wide word identity. 行 in Sixian is three rows: hǎng, hǒng, hen. Both apps deduplicate on the same triple.

| Column | Content |
|---|---|
| `reading` | HPP with tone marks, never tone numbers |
| `gloss` | first sentence of the definition; `--gloss full` stores the whole text |
| `synonyms` | comma-separated, belonging to *this* reading's definition |
| `source` | `教典`, `認證-<file>`; `（南四縣附表）` marks a HakSpring-derived Southern Sixian reading |
| `dialect_tags` | where the reading is used (`卓蘭`, `桃園`, `平鎮`, `竹北`, `高樹`, `美濃` …), or `小稱變調` / `後字變調` / `合音` for a form that is not the citation reading; empty = general |

`synonyms(keyword, word, lect_id)` is the reverse index. It does not know readings, so the query also checks the keyword against `entries.synonyms`.

Row order is display order: lect ("四南海大平安"), then the word's first appearance (certification before MOE), general readings before regional ones.

## Taking a cell apart

Notation: HakSpring `data/annotations.md`. The rule is that a pair is stored only when the cell states it; the syllable count decides what a `/` or a parenthesis swaps.

| Cell | Pairs |
|---|---|
| `發子（病子）` `bòd zìi (piang zìi)` | each word with its own reading |
| `開始` `kói cìi/sìi` · `溜走` `più zêu/liù zêu` | one syllable swapped · whole word swapped |
| `食飯` `shed(shid) pón` | another reading of the syllable before |
| Sixian `【…】` / `【（…）】` | Southern Sixian / Southern Sixian tagged `美濃` |
| Raoping `【A／B】` / `【A】` | `卓蘭`, `桃園` / both |
| MOE `又讀` `俗音` `特` `文` `白` | another reading |
| MOE CSV column 方言點 `卓蘭\|eu31` | a reading tagged with the place |

A Sixian certification row without `【】` does **not** mean Southern Sixian is the same (HakSpring `data/sub-dialects-fill/README.md`). Its Southern reading comes from `南四縣.json`; a row that file leaves pending gets no Southern entry.

## Report and check

```bash
python3 tools/build_hakfa_gloss_db.py --report /tmp/gloss-report.tsv
python3 tools/check_hakfa_gloss_db.py --report /tmp/gloss-report.tsv
```

The report lists what was left out (`拆不成對`, `方言點無收`, `南四縣無讀音`, `無讀音`) and what looks wrong upstream (`音節數有疑問`, `來源殘留數字調`). The check shares no parsing with the builder and compares every source row with the database in both directions.

## Data version

`gloss.db` is not tracked and is built from whatever HakSpring checkout is at hand, so it carries the data version it came from: `meta` row `hakspring_data_version`, copied from HakSpring `data/data_version.json`. The typing dictionary has its own in `assets/dictionaries/data_version.json`.

`tools/check_hakfa_gloss_version.py` compares the two and fails, with the rebuild steps, when they differ or when `gloss.db` is missing or has no version. `macos/scripts/bundle-app.sh` runs it first; on Android it hangs on the packaging tasks (`checkGlossVersion`), not on unit tests. After a typing-dictionary update, run `make gloss-db` on the same HakSpring data.

## Tests

- `tools/build_hakfa_gloss_db_test.py` — the notation table above, on real cells.
- `tools/check_hakfa_gloss_version_test.py` — the version check.
- `dictionary/tests/fixtures/gloss-fixture.sql` — a few real words, queried by macOS `GlossRepositoryTests` and Android `GlossSearchTest`. The file header says how to regenerate it.
