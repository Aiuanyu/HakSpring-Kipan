#!/usr/bin/env python3
"""Check a built gloss.db against every row of the HakSpring source JSON.

    HAKSPRING_ROOT=… python3 tools/check_hakfa_gloss_db.py [path/to/gloss.db]

Deliberately shares no parsing with `build_hakfa_gloss_db.py`. It does not pair words with
readings; it checks what must hold however a cell is taken apart:

1. exact    a cell with one word and plain readings is in the database, reading for reading
2. present  every word of the other cells is there, and every syllable of the cell is used by one
            of its words (this is what a lost reading breaks)
3. extra    every database row is spelled, in order, by the syllables of a source cell that names
            its word in that lect (this is what an invented pair breaks)
4. clean    no tone numbers, no empty reading, no 此腔無此詞條, no duplicate (word, lect, reading)

Prints the exceptions; exit 1 when a rule fails outside the builder's own report (`--report`).
"""

import argparse
import csv
import io
import json
import os
import re
import sqlite3
import sys
import unicodedata
from collections import defaultdict
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
DATA = Path(os.environ.get("HAKSPRING_ROOT", REPO.parent / "HakSpring")) / "data"
LECTS = {"四": "xiien", "南": "namxiian", "海": "hoiliug", "大": "taibu", "平": "ngiaupin", "安": "zhioon"}
NOTES = r"[\u4e00-\u9fff「」]+(?:\d\.)?"  # any Hanji inside a reading cell is a note


def nfc(text):
    return unicodedata.normalize("NFC", text)


def tokens(text):
    """Syllables of a reading or of a whole reading cell."""
    text = re.sub(NOTES + r"|<[^>]*>|\d+\.", " ", text)
    return re.findall(r"[^\W\d_][^\W\d_\u0300-\u036f]*(?:[\u0300-\u036f]*[^\W\d_]*)*", nfc(text))


def words(cell):
    cell = re.sub(r"[﹝﹞]", "/", cell)
    return [w.strip() for w in re.split(r"[（）()【】／/]+", cell) if w.strip()]


def names(cell, word):
    parts = words(cell)
    listed = [p for part in parts for p in part.split("、")]
    joined = re.sub(r"[（(﹝][^（）()﹝﹞]*[）)﹞]", "", cell)
    return word in parts or word in listed or word == joined


def in_order(needle, haystack):
    it = iter(haystack)
    return all(any(t == h for h in it) for t in needle)


def swaps(cell_tokens, reading):
    """The syllables of `reading` all occur in the cell (a swap may take them out of order)."""
    return in_order(reading, cell_tokens) or set(reading) <= set(cell_tokens)


def load():
    year = max(p.name[:3] for p in (DATA / "cert").glob("*高.json"))
    files = [(p, p.stem[3]) for p in sorted((DATA / "cert").glob(f"{year}*.json"))]
    for key in LECTS:
        files.append((sorted((DATA / "gip").glob(f"*-{key}.json"))[-1], key))
    for path, key in files:
        rows = csv.DictReader(io.StringIO(json.loads(path.read_text(encoding="utf-8"))["content"]))
        for row in rows:
            word = re.sub(r"\s*(?:<br\s*/?>|[\r\n])+\s*", "", row["客家語"]).strip()
            yield path, key, row["編號"], word, re.sub(r"\s+", " ", row["客語標音_顯示"]).strip()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("db", nargs="?", default=REPO / "assets/dictionaries/gloss.db")
    parser.add_argument("--report", help="the builder's --report file; rows listed there are excused")
    args = parser.parse_args()

    excused = set()
    if args.report:
        for row in csv.DictReader(open(args.report, encoding="utf-8"), delimiter="\t"):
            excused.add((row["來源"].removesuffix("（南四縣附表）"), row["編號"]))
    glyphs = {}
    for path in (DATA.parent / "glyph_mapping.json", REPO / "dictionary/sources/official/hakspring/data/pua-map.json"):
        glyphs |= {int(k[2:], 16): v for k, v in json.loads(path.read_text(encoding="utf-8")).items()}

    rows = sqlite3.connect(f"file:{args.db}?mode=ro", uri=True).execute(
        "SELECT word, lect_id, reading, dialect_tags, source FROM entries").fetchall()
    db = defaultdict(set)
    for word, lect, reading, _, _ in rows:
        db[word, lect].add(tuple(tokens(reading)))

    problems = defaultdict(list)
    cells = defaultdict(list)  # (lect, word) -> token lists of the cells naming it
    counted = defaultdict(int)
    for path, key, number, word, reading in load():
        word = word.translate(glyphs)
        if word in ("", "此腔無此詞條") or not reading:
            continue
        where = (path.stem, number)
        here = tokens(re.sub(r"[ˊˇˋ]", "", reading))
        lects = [LECTS[key]] + ([LECTS["南"]] if key == "四" and path.stem[0] == "1" else [])
        parts = {p for w in words(word) for p in [w, *w.split("、")] if not re.search(r"[A-Za-z0-9]", p)}
        whole = re.sub(r"[（(﹝][^（）()﹝﹞]*[）)﹞]", "", word)
        for lect in lects:
            for part in parts | {whole}:
                cells[lect, part].append(here)
        if re.search(r"\d", re.sub(r"\d\.", "", reading)):
            counted["digits"] += 1  # glued tone numbers; spelled out by the builder, listed in its report
            for lect in lects:
                for part in parts:
                    cells[lect, part].append(None)
            continue

        notation = re.search(r"[（()）【】/、，﹝]", word + reading)
        if not notation:
            counted["exact"] += 1
            for piece in re.split(NOTES, reading):
                spelled, half = tuple(tokens(piece)), len(tokens(piece)) // 2
                found = db[word, lects[0]]
                if spelled and spelled not in found and where not in excused and not (
                        {spelled[:half], spelled[half:]} <= found):  # two readings run together
                    problems["exact"].append((*where, word, piece))
        else:
            counted["notation"] += 1
            used = set()
            for part in parts | {whole}:
                for lect in lects:
                    for found in db.get((part, lect), ()):
                        used |= set(found)
            missing = [t for t in here if t not in used]
            if missing and where not in excused:
                problems["present"].append((*where, word, reading, missing))

    # Readings that come from outside the JSON cells: 方言點 and the Southern Sixian fill.
    fill = defaultdict(set)
    for entry in json.loads((DATA / "sub-dialects-fill/南四縣.json").read_text(encoding="utf-8"))["entries"]:
        for part in {p for w in words(entry["詞目"]) for p in [w, *w.split("、")]}:
            fill[part.translate(glyphs)].add(tuple(tokens(entry["讀音"])))
    places = {"平鎮", "竹北", "六家", "高樹", "內埔", "石岡"}
    for word, lect, reading, tags, source in rows:
        mine = tokens(reading)
        named = cells.get((lect, word), [])
        if any(c is None or swaps(c, mine) for c in named):
            counted["row"] += 1
        elif lect == "namxiian" and any(swaps(c, mine) for c in fill.get(word, ())):
            counted["row (南四縣 fill)"] += 1
        elif "教典" in source and tags and named:
            counted["row (方言點)"] += 1
        else:
            problems["extra"].append((word, lect, reading, tags, source))
        if re.search(r"\d", reading) or not mine or word == "此腔無此詞條":
            problems["clean"].append((word, lect, reading))
    if len({(w, l, nfc(r)) for w, l, r, _, _ in rows}) != len(rows):
        problems["clean"].append(("duplicate rows",))

    print(f"{len(rows)} database rows;", ", ".join(f"{k} {v}" for k, v in counted.items()))
    for rule in ("exact", "present", "extra", "clean"):
        print(f"{rule}: {len(problems[rule])} exceptions")
        for item in problems[rule][:40]:
            print("   ", *item)
    return 1 if any(problems.values()) else 0


if __name__ == "__main__":
    sys.exit(main())
