#!/usr/bin/env python3
"""Turn each article of `local/raw/` into a typing plan: words cut, each with the
letters a person types for it in the article's lect.

    <out>/raw/<id>.txt  ->  <out>/plan/<id>.tsv   (what the typist types)
                            <out>/plan/<id>.json  (where each reading is from)

The articles are taken to carry no romanization, so every reading here is
INFERRED from Kipan's dictionary (`hakspring.csv`):

  word       the whole word is there under this lect
  glyphs     it is not; put together from its characters, each with the reading
             it has most often in this lect
  ambiguous  as `glyphs`, but a character has several readings and none leads
  none       a character has no reading in this lect: typed as it stands

Words are cut to the longest: Kipan's own entries, and, for the words it lacks,
the entries of `jieba` (`pip install jieba opencc-python-reimplemented`).
"""

import argparse
import collections
import csv
import json
import re
import sys
from pathlib import Path

import jieba
import opencc

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
DEFAULT_OUT = HERE / "local"
DICTIONARY = ROOT / "dictionary/sources/official/hakspring/data/hakspring.csv"
MOE_BIT = 1
LECT_CODES = {"四": 1, "南": 6, "海": 2, "大": 3, "平": 4, "安": 5}
# Below this share of the words a character is in, its commonest reading is a guess.
LEADING_SHARE = 0.8
# jieba words rarer than this are names and noise.
LEAST_JIEBA_COUNT = 20
LONGEST_WORD = 8
# The Hakfa genitive; Chinese has the same character for 個, and words in it.
PARTICLE = "个"


def is_hanji(character):
    code = ord(character)
    return (0x3400 <= code <= 0x9FFF or 0xF900 <= code <= 0xFAFF
            or 0x20000 <= code <= 0x3FFFF or 0xE000 <= code <= 0xF8FF or character == "〇")


def syllables(row):
    """The toneless syllables of a row, one for each character, or None."""
    parts = [re.sub(r"\d", "", part).lower() for part in re.split(r"[-\s]+", row["tl_num"]) if part]
    return parts if len(parts) == len(row["word"]) and all(parts) else None


class Dictionary:
    def __init__(self, path):
        self.words = collections.defaultdict(lambda: collections.defaultdict(list))
        self.lects_of = collections.defaultdict(set)
        in_words = collections.defaultdict(lambda: collections.defaultdict(collections.Counter))
        # 饒平: the certification lists add the 卓蘭 and 桃園 readings, which the
        # list hides unless a user turns them on, and the CSV does not mark them.
        # The MOE dictionary has the reading of the lect at large.
        with path.open(encoding="utf-8") as file:
            rows = list(csv.DictReader(file))
        moe = {(row["lect"], row["word"]) for row in rows if int(row["bitmask"]) & MOE_BIT}
        for row in rows:
            self.lects_of[row["word"]].add(row["lect"])
            parts = syllables(row)
            if parts is None:
                continue
            is_side_reading = (row["lect"] == "平" and not int(row["bitmask"]) & MOE_BIT
                               and ("平", row["word"]) in moe)
            readings = self.words[row["lect"]][row["word"]]
            if parts not in [known for known, _ in readings]:
                readings.append((parts, 0 if is_side_reading else int(row["frequency"])))
            if not is_side_reading:
                for character, part in zip(row["word"], parts):
                    in_words[row["lect"]][character][part] += 1
        self.glyphs = in_words

    def readings(self, lect, word):
        """The commonest first; a character alone, and any word of 饒平, as
        most words read its characters."""
        found = self.words[lect].get(word, [])
        if len(word) == 1 or lect == "平":
            glyphs = self.glyphs[lect]
            found = sorted(found, key=lambda reading: -sum(
                glyphs[character][part] for character, part in zip(word, reading[0])))
        else:
            found = sorted(found, key=lambda reading: -reading[1])
        return [parts for parts, _ in found]

    def glyph(self, lect, character):
        """(reading, whether it leads), or (None, False)."""
        counts = self.glyphs[lect].get(character)
        if not counts:
            return None, False
        reading, count = counts.most_common(1)[0]
        return reading, count >= LEADING_SHARE * sum(counts.values())


def cut(text, lect, dictionary, simplify):
    """The best cut of a run of Hanji: few and long words, Kipan's first."""
    simple = simplify(text)
    if len(simple) != len(text):
        simple = text
    best = [(0.0, 0)] + [(float("-inf"), 0)] * len(text)
    for end in range(1, len(text) + 1):
        for start in range(max(0, end - LONGEST_WORD), end):
            size = end - start
            if text[start:end] in dictionary.words[lect]:
                worth = size * size
            elif size == 1:
                worth = 0.5
            elif PARTICLE not in text[start:end] and (
                    jieba.dt.FREQ.get(simple[start:end], 0) >= LEAST_JIEBA_COUNT):
                worth = 0.9 * size * size
            else:
                continue
            if best[start][0] + worth > best[end][0]:
                best[end] = (best[start][0] + worth, start)
    words, end = [], len(text)
    while end:
        start = best[end][1]
        words.append(text[start:end])
        end = start
    return words[::-1]


def read(word, lect, dictionary):
    readings = dictionary.readings(lect, word)
    if readings:
        others = [" ".join(parts) for parts in readings[1:]]
        return {"word": word, "read": readings[0], "from": "word", "others": others}
    parts, is_sure, missing = [], True, []
    for character in word:
        reading, leads = dictionary.glyph(lect, character)
        if reading is None:
            missing.append(character)
        parts.append(reading)
        is_sure &= leads
    source = "none" if missing else "glyphs" if is_sure else "ambiguous"
    elsewhere = sorted(dictionary.lects_of.get(word, ()), key="四南海大平安".index)
    return {"word": word, "read": parts, "from": source, "missing": missing, "lects": elsewhere}


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    arguments = parser.parse_args()
    sources = sorted((arguments.out / "raw").glob("*.txt"))
    if not sources:
        sys.exit(f"no article in {arguments.out / 'raw'}: run fetch.py, which says how to bring yours")
    dictionary = Dictionary(DICTIONARY)
    jieba.setLogLevel("ERROR")
    jieba.initialize()
    simplify = opencc.OpenCC("t2s").convert
    plans = arguments.out / "plan"
    plans.mkdir(exist_ok=True)

    for source in sources:
        lines = source.read_text(encoding="utf-8").splitlines()
        head = dict(re.match(r"# (\w+): (.*)", line).groups() for line in lines if line.startswith("# "))
        lect, body = head["lect"], [line for line in lines if not line.startswith("# ")]
        plan, words = [f"L\t{LECT_CODES[lect]}"], []
        for paragraph in body:
            for run in re.findall(r"\s+|[^\s]+", paragraph):
                for is_word, piece in pieces(run):
                    if not is_word:
                        plan.append(f"T\t{piece}")
                        continue
                    for word in cut(piece, lect, dictionary, simplify):
                        entry = read(word, lect, dictionary)
                        words.append(entry)
                        plan += planned(entry)
        (plans / f"{source.stem}.tsv").write_text("\n".join(plan) + "\n", encoding="utf-8")
        known = collections.Counter(entry["from"] for entry in words)
        record = {**head, "text": "".join(body), "words": words}
        (plans / f"{source.stem}.json").write_text(
            json.dumps(record, ensure_ascii=False, indent=1), encoding="utf-8")
        print(source.stem, lect, dict(known))


def pieces(run):
    """(is Hanji, text), in order."""
    for match in re.finditer(r"\s+|\S", run):
        if match.start() == 0:
            kind, start = None, 0
        now = is_hanji(match.group()[0])
        if kind is not None and now != kind:
            yield kind, run[start:match.start()]
            start = match.start()
        kind = now
    yield kind, run[start:]


def planned(entry):
    """The word as typed; a character with no reading stands as text."""
    if not entry.get("missing"):
        return [f"W\t{entry['word']}\t{' '.join(entry['read'])}"]
    lines = []
    for character, reading in zip(entry["word"], entry["read"]):
        lines.append(f"W\t{character}\t{reading}" if reading else f"T\t{character}")
    return lines


if __name__ == "__main__":
    main()
