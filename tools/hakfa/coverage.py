#!/usr/bin/env python3
"""List the words HakSpring can look up that Kipan cannot type, by lect and source.

    python3 tools/hakfa/coverage.py                       # against ../HakSpring
    HAKSPRING_ROOT=<checkout> python3 tools/hakfa/coverage.py
    python3 tools/hakfa/coverage.py --list                # every word, not a sample
    python3 tools/hakfa/coverage.py --reasons             # with every accepted exception

Exit status: 0 nothing unexplained, 1 a word is missing with no reason on record,
2 the check could not run. Rule and workflow: docs/hakfa/new-words.md.

"Can type" means the shipped dictionary has the word in that lect: this reads the CSV
the dictionary build writes next to the binaries, and refuses to run when their row
counts differ. It splits HakSpring's columns on its own, on purpose: sharing the
builder's parser would hide the builder's mistakes.
"""

import argparse
import csv
import io
import json
import os
import re
import sys
import traceback
import unicodedata
from collections import Counter, defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SHIPPED_CSV = ROOT / "dictionary/sources/official/hakspring/data/hakspring.csv"
PUA_MAP = ROOT / "dictionary/sources/official/hakspring/data/pua-map.json"
VERSION_FILE = ROOT / "assets/dictionaries/data_version.json"
EXCEPTIONS = Path(__file__).with_name("coverage-exceptions.json")

LECTS = "四南海大平安"
SOURCES = ("認證", "教典", "補字典", "加詞", "外來語")
# 南四縣 has neither: its certification words are 四縣 rows, and there is no loanword table.
NOT_PUBLISHED = {("認證", "南"), ("外來語", "南")}
CERT_LEVELS = ("基", "初", "中", "中高", "高")
SURNAMES = "data/supp/教典姓氏.csv"

BRACKET = re.compile(r"【([^】]*)】")
PAREN = re.compile(r"[（(﹝]([^）)﹞]*)[）)﹞]")
# Marks that open another reading in the reading column.
OTHER_READING = re.compile(r"又讀|俗音|合音|小稱變調讀|後字變調|特|文|白|、|\s/\s|【|】|（|）|\(|\)")


def nfc(text):
    return unicodedata.normalize("NFC", text)


class CannotRun(Exception):
    """The check has nothing sound to compare: exit status 2, never a list of missing words."""


def json_rows(path):
    content = json.loads(path.read_text(encoding="utf-8"))["content"]
    return list(csv.DictReader(io.StringIO(content.lstrip("\ufeff"))))


def shipped_words():
    """{lect: {word: {reading}}} of the shipped dictionary."""
    words = {lect: defaultdict(set) for lect in LECTS}
    count = 0
    with open(SHIPPED_CSV, encoding="utf-8") as file:
        for row in csv.DictReader(file):
            words[row["lect"]][row["word"]].add(nfc(row["tl"]))
            count += 1
    recorded = json.loads(VERSION_FILE.read_text(encoding="utf-8"))["record_count"]
    if count != recorded:
        raise CannotRun(f"{SHIPPED_CSV.name} has {count} rows, the shipped dictionary {recorded}: rebuild first")
    return words


def pua_map(hakspring):
    out = {}
    for path in (hakspring / "glyph_mapping.json", PUA_MAP):
        for code, char in json.loads(path.read_text(encoding="utf-8")).items():
            out[chr(int(code.removeprefix("U+"), 16))] = char
    return out


def headwords(cell):
    """(words of the lect itself, words inside 【】) of a headword column."""
    regional = [form for inner in BRACKET.findall(cell) for form in split_forms(inner)]
    return split_forms(BRACKET.sub("", cell)), regional


def split_forms(text):
    forms = [PAREN.sub("", text), *PAREN.findall(text)]
    # 、 and ／ list separate words; inside a saying (it has ， or ；) only ／ does.
    separator = r"／" if re.search("[，；]", text) else r"[、／/]"
    pieces = [piece for form in forms for piece in re.split(separator, form)]
    return [piece for piece in (re.sub(r"\s", "", p) for p in pieces) if piece]


def plain_reading(cell):
    """The reading when the column holds exactly one, else None."""
    # Digits are slips of the source column that the builder repairs, so not a plain reading.
    if OTHER_READING.search(cell) or re.search(r"[/…0-9」]|\.\.\.", cell):
        return None
    neutral = "--" if cell.startswith("--") else ""  # 輕聲 is written --he
    cell = cell.removeprefix("--")
    syllables = nfc(re.sub(r"[，,；;。\-]", " ", cell)).lower().split()
    return neutral + "-".join(syllables) if syllables else None


def source_files(hakspring, source, lect):
    """The files the dictionary build reads for this source: of the dated ones, only the newest."""
    if (source, lect) in NOT_PUBLISHED:
        return []
    data = hakspring / "data"
    if source == "認證":
        # The newest year with every level, as in the build: a half-published year is not used yet.
        years = {path.name[:3] for path in (data / "cert").glob(f"[0-9][0-9][0-9]{lect}*.json")}
        for year in sorted(years, reverse=True):
            files = [data / "cert" / f"{year}{lect}{level}.json" for level in CERT_LEVELS]
            if all(path.exists() for path in files):
                return files
        raise CannotRun(f"{data / 'cert'}: no year has every {lect} level")
    if source == "教典":
        files = sorted((data / "gip").glob(f"{'[0-9]' * 8}-{lect}.json"))[-1:]
    else:
        folder = {"補字典": "supp", "加詞": "curated", "外來語": "loanwords"}[source]
        files = [path for path in [data / folder / f"{source}-{lect}.json"] if path.exists()]
    if not files:
        raise CannotRun(f"{data}: no {source} file for {lect}")
    return files


def source_rows(hakspring, lect):
    for source in SOURCES:
        for path in source_files(hakspring, source, lect):
            for row in json_rows(path):
                yield source, row["客家語"], row["客語標音_顯示"]
    with open(hakspring / SURNAMES, encoding="utf-8-sig") as file:
        for row in csv.DictReader(file):
            if row["腔"] == lect:
                yield "教典姓氏", row["客家語"], row["客語標音_顯示"]


def survey(hakspring, shipped, exceptions):
    """[(lect, source, word, reading, kind, reason)], reason None when unexplained."""
    resolve = pua_map(hakspring)
    # The 【】 of a 四縣 row are 南四縣 words. Looking in 四 as well would hide one that 南 lost.
    regional_home = {"四": "南"}
    out, looked_up = [], Counter()
    listed = {(e["lect"], e["word"]): e["reason"] for e in exceptions["words"]}
    used = set()
    for lect in LECTS:
        seen = set()
        for source, word_cell, reading_cell in source_rows(hakspring, lect):
            word_cell = "".join(resolve.get(c, c) for c in word_cell.replace("\n", ""))
            own, regional = headwords(word_cell)
            if not own and not regional:
                own = [""]
            reading = plain_reading(reading_cell)
            for word, is_regional in [(w, False) for w in own] + [(w, True) for w in regional]:
                if (source, word, reading_cell) in seen:
                    continue
                seen.add((source, word, reading_cell))
                looked_up[lect, source] += 1
                home = regional_home.get(lect, lect) if is_regional else lect
                readings = shipped[home].get(word, set())
                if not readings:
                    kind = "word"
                elif len(own) == 1 and not is_regional and reading and reading not in readings:
                    kind = "reading"
                else:
                    continue
                reason = None
                if kind == "word" and (word in ("", "此腔無此詞條")):
                    reason = "empty"
                elif kind == "word" and "…" in word:
                    reason = "pattern"
                elif source in exceptions["known_gaps"]:
                    reason = f"gap:{source}"
                elif (lect, word) in listed:
                    reason = listed[lect, word]
                    used.add((lect, word))
                out.append((lect, source, word, reading_cell.strip(), kind, reason))
    stale = [key for key in listed if key not in used]
    return out, looked_up, stale


def run():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--hakspring", type=Path, default=os.environ.get("HAKSPRING_ROOT") or ROOT.parent / "HakSpring")
    parser.add_argument("--list", action="store_true", help="print every missing word")
    parser.add_argument("--reasons", action="store_true", help="print the accepted exceptions too")
    args = parser.parse_args()
    if not (args.hakspring / "data/data_version.json").exists():
        raise CannotRun(f"no HakSpring checkout at {args.hakspring}: set HAKSPRING_ROOT")
    exceptions = json.loads(EXCEPTIONS.read_text(encoding="utf-8"))
    missing, looked_up, stale = survey(args.hakspring, shipped_words(), exceptions)

    theirs = json.loads((args.hakspring / "data/data_version.json").read_text())["version"]
    ours = json.loads(VERSION_FILE.read_text())["hakspring_data_version"]
    print(f"HakSpring data {theirs}, Kipan dictionary built from {ours}" + ("" if theirs == ours else "  <- differ"))

    unexplained = [m for m in missing if m[5] is None]
    names = [*SOURCES, "教典姓氏"]
    print("\nUnexplained: looked up in HakSpring, not typed in Kipan (missing / looked up)")
    print("  " + "\t".join(["lect", *names]))
    for lect in LECTS:
        counts = Counter(m[1] for m in unexplained if m[0] == lect)
        print("  " + "\t".join([lect, *(f"{counts[s]}/{looked_up[lect, s]}" if looked_up[lect, s] else "-" for s in names)]))
    shown = unexplained if args.list else unexplained[:20]
    for lect, source, word, reading, kind, _ in shown:
        print(f"    {lect} {source} {word} [{reading}]" + ("  (word typed, this reading is not)" if kind == "reading" else ""))
    if len(shown) < len(unexplained):
        print(f"    … {len(unexplained) - len(shown)} more, --list shows all")

    print("\nAccepted, by reason")
    by_reason = defaultdict(list)
    for item in missing:
        if item[5]:
            by_reason[item[5]].append(item)
    for reason, items in sorted(by_reason.items(), key=lambda pair: -len(pair[1])):
        text = exceptions["known_gaps"][reason[4:]] if reason.startswith("gap:") else exceptions["reasons"][reason]
        counts = Counter(item[0] for item in items)
        print(f"  {reason}: " + " ".join(f"{lect}{counts[lect]}" for lect in LECTS if counts[lect]) + f"  - {text}")
        if args.reasons:
            for lect, source, word, reading, kind, _ in items:
                print(f"      {lect} {source} {word} [{reading}]" + ("  (reading)" if kind == "reading" else ""))
    for lect, word in stale:
        print(f"  stale exception, Kipan types it now (or HakSpring dropped it): {lect} {word}")
    return 1 if unexplained or stale else 0


def main():
    # Python itself exits 1 on an uncaught error, which here would read as "words are missing".
    try:
        return run()
    except CannotRun as error:
        print(error, file=sys.stderr)
    except Exception:
        traceback.print_exc()
    return 2


if __name__ == "__main__":
    sys.exit(main())
