# New words: HakSpring first, Kipan right after

**A new word goes into HakSpring's data first; the dictionary build then brings it to Kipan. Whatever HakSpring can look up, Kipan can type.**

Never add a word to Kipan alone: `hakspring.csv` and the binaries are build output, and the next rebuild drops anything edited into them. How to add a word, which file it goes into, how an unreviewed reading is marked and later promoted, and the order the two PRs merge in are written once, in HakSpring's [`data/curated/README.md`](https://github.com/Aiuanyu/HakSpring/blob/main/data/curated/README.md) § 加新詞个通則. This page covers the Kipan half.

## Bringing Kipan up to date

After the HakSpring PR has merged:

```sh
HAKSPRING_ROOT=<HakSpring checkout at main> node dictionary/sources/official/hakspring/extract_and_build.js
HAKSPRING_ROOT=<same checkout> python3 tools/hakfa/coverage.py
```

The build needs `engine/target/debug/fst-builder` (`cargo build -p fst-builder --manifest-path engine/Cargo.toml`). Do not run `make dict`; that is the upstream Taigi pipeline. Commit `hakspring.csv` and the changed files in `assets/dictionaries/` as one `chore(dictionary)` commit on a branch named `chore/hakspring-<data version>`.

A Kipan PR may be built from a HakSpring branch to try it out. It then says so at the top, waits for the HakSpring PR, and is rebuilt if that PR changed in the meantime. `data_version.json` records only the version, so compare the binaries after rebuilding from `main`: the same data gives the same bytes, apart from `built_at`.

Look at the candidates before merging. A new word can push a homophone down, as every word shares its toneless key with others.

## Coverage check

`tools/hakfa/coverage.py` lists what HakSpring can look up and Kipan cannot type, by lect and by source. `--list` prints every word, `--reasons` also prints the accepted exceptions. It exits 1 when a word is missing and nobody has written down why, and 2 when it could not check: a source has no file, or `hakspring.csv` and the binaries do not match. Like the build, it reads the newest complete certification year and the newest dictionary date.

Accepted exceptions live in `tools/hakfa/coverage-exceptions.json`, each with its reason:

- `known_gaps`: a whole source Kipan does not take yet. Loanwords (外來語) are the only one.
- `words`: a single word in one lect. An entry that Kipan has since learned to type is reported as stale; delete it.
- Rows with no Hakfa word, and sentence patterns with `…`, are recognised by rule.

`unparsed` entries are real gaps waiting for a fix, not a decision to leave the word out.

The check covers headwords and plain readings. A row whose reading column holds several readings is checked for the word only.

## Watching for new data

`.github/workflows/hakspring-watch.yml` runs daily and by hand (*Run workflow*). When HakSpring's `main` has a newer `data_version` than `assets/dictionaries/data_version.json`, it rebuilds the dictionary, pushes `chore/hakspring-<data version>` and opens a draft PR with the row counts and the coverage result. It never merges, and it does nothing when that branch already has a PR, open or closed. A branch without one gets its PR on the next run; the branch itself is not touched again.

- It uses the built-in `GITHUB_TOKEN` only. Opening a PR needs *Settings → Actions → General → Allow GitHub Actions to create and approve pull requests*. While that is off, or when GitHub refuses for any other reason, the run fails on purpose and its summary carries a link that opens the PR from the rebuilt branch. It keeps failing daily until the PR exists.
- GitHub does not start CI for a PR opened by that token. Close and reopen the PR to start it.
- Scheduled runs start once the workflow is on `main`.
- HakSpring must bump `data_version` for a change to be noticed; its own rules require that.
