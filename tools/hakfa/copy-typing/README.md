# Copy typing (照稿打)

Types real Hakfa articles through Kipan the way a person would — romanization without tones, candidates picked by their digits, marks by their keys — and compares what came out with the text. It measures the dictionary and the ranking on text nobody wrote for them. It is not a gate: nothing here runs in CI, and `cargo test` skips it when it has no plan to type.

```sh
python3 tools/hakfa/copy-typing/fetch.py       # articles.txt -> local/raw/   (needs the network, one page every 6 s)
pip install jieba opencc-python-reimplemented  # once, in a venv
python3 tools/hakfa/copy-typing/plan.py        # -> local/plan/   words cut, readings looked up
tools/hakfa/copy-typing/type.sh                # -> local/typed/  the typist (LEARN=1: local/typed-learned/)
python3 tools/hakfa/copy-typing/report.py      # tables and word lists (--learned for the other run)
```

**The articles are copyrighted.** Text, plans and logs stay in `local/`, which git ignores; the repository holds the addresses only. Quote single words from them, never a sentence — in a commit, a PR and an issue as well.

## Three ways to type

| Log | What the typist does |
|---|---|
| `word` | types a word, picks it wherever the list has it; if it is nowhere, picks the longest right piece and goes on, down to single characters |
| `leader` | types to the next mark in one go and takes whatever leads the list, unchecked |
| `guided` | types to the next mark in one go and picks the longest right piece each time |

Every word starts with nothing learned; with `LEARN=1` an article is typed with what its own beginning taught. Latin is typed past the input method, as in the English mode.

## What the numbers cannot say

- **The readings are Kipan's own.** The articles have no romanization, so `plan.py` infers it from Kipan's dictionary, and every plan says where each reading came from. A character read wrongly in the article's sense is still typed and found, so "word by word right" says that a character can be written, not that its reading is right.
- **The cut is a program's.** A wrong cut (`處理機｜構`) shows up as a word the dictionary lacks. Look a word up before proposing it for the dictionary.
- **饒平**: the dictionary also has the 卓蘭 and 桃園 readings, hidden unless turned on. The plan uses the reading of the lect at large.
