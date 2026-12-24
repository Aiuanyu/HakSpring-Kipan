#!/usr/bin/env python3
"""Put the typist's logs together: one table of all articles, and the lists
behind it. Prints Markdown; quotes single words only, never a sentence.

Every word the first list did not have, or had after its fifth cell, gets one
reason:

  variant   the dictionary writes the word with another form of a character
            (臺灣 for 台灣): the article's choice, not a mistake
  missing   the dictionary of this lect has no such word
  reading   it has the word, the plan's reading is not one it lists
  bug       it has the word under this very reading and did not offer it
  late      offered, after the fifth cell
"""

import argparse
import collections
import csv
import difflib
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
DICTIONARY = HERE.parents[2] / "dictionary/sources/official/hakspring/data/hakspring.csv"
LECTS = {"四": "四縣", "南": "南四縣", "海": "海陸", "大": "大埔", "平": "饒平", "安": "詔安"}
# The article's form -> the form the MOE lists recommend.
VARIANTS = str.maketrans({"台": "臺", "裏": "裡", "舖": "鋪", "峯": "峰", "啓": "啟"})


def entries():
    known = collections.defaultdict(set)
    with DICTIONARY.open(encoding="utf-8") as file:
        for row in csv.DictReader(file):
            known[row["lect"], row["word"]].add(row["tl_notone"].replace("'", ""))
    return known


def log(path):
    return [line.split("\t") for line in path.read_text(encoding="utf-8").splitlines()]


def share(part, whole):
    return f"{100 * part / whole:.1f}%" if whole else "—"


def reason(lect, word, letters, rank, known):
    if rank is not None:
        return "late" if rank >= 5 else None
    if (lect, word) in known:
        return "bug" if letters in known[lect, word] else "reading"
    if (lect, word.translate(VARIANTS)) in known:
        return "variant"
    return "missing"


def same(wanted, got):
    """How many characters of `wanted` stand in `got`, in order."""
    matcher = difflib.SequenceMatcher(None, wanted, got, autojunk=False)
    return sum(block.size for block in matcher.get_matching_blocks())


def wrong_words(wanted, got, words):
    """The words of `words`, cut from `wanted` in order, that `got` lacks."""
    right = [False] * len(wanted)
    matcher = difflib.SequenceMatcher(None, wanted, got, autojunk=False)
    for block in matcher.get_matching_blocks():
        right[block.a:block.a + block.size] = [True] * block.size
    at, wrong = 0, []
    for word in words:
        if not all(right[at:at + len(word)]):
            wrong.append(word)
        at += len(word)
    return wrong


def measure(name, folder, plan, known):
    lect = plan["lect"]
    out = collections.Counter()
    reasons, untyped, marks = collections.Counter(), collections.Counter(), collections.Counter()
    typed = []
    for fields in log(folder / f"{name}.word.tsv"):
        if fields[0] == "T":
            out["marks"] += 1
            if fields[1] != fields[2]:
                marks[fields[1], fields[2]] += 1
        elif fields[0] == "S":
            marks[fields[1], "symbol picker"] += 1
        elif fields[0] == "X":
            out["broken promises"] += 1
        elif fields[0] == "W":
            _, word, letters, _, rank, picks, keys, missed = fields[:8]
            rank = None if rank == "-" else int(rank)
            out["words"] += 1
            typed.append(word)
            out["glyphs"] += len(word)
            out["first"] += rank == 0
            out["five"] += rank is not None and rank < 5
            out["absent"] += rank is None
            out["whole words"] += rank is not None
            out["word glyphs"] += len(word) - len(missed)
            out["word keys"] += int(keys)
            out["word picks"] += int(picks)
            why = reason(lect, word, letters.replace(" ", ""), rank, known)
            if why:
                reasons[why, word] += 1
            untyped.update(missed)
    wanted = got = ""
    for fields in log(folder / f"{name}.leader.tsv"):
        if fields[0] == "W":
            wanted, got = wanted + fields[1], got + fields[3]
    for word in wrong_words(wanted, got, typed):
        if (lect, word) in known:
            out["unpicked wrong: another word"] += 1
        elif (lect, word.translate(VARIANTS)) in known:
            out["unpicked wrong: variant"] += 1
        else:
            out["unpicked wrong: missing"] += 1
    for way in ("leader", "guided"):
        for fields in log(folder / f"{name}.{way}.tsv"):
            if fields[0] != "W":
                continue
            wanted, got, missed = fields[1], fields[3], fields[7]
            out[f"{way} runs"] += 1
            out[f"{way} right runs"] += wanted == got
            out[f"{way} glyphs"] += same(wanted, got) if way == "leader" else len(wanted) - len(missed)
            out[f"{way} keys"] += int(fields[6])
            out[f"{way} picks"] += int(fields[5])
            # 臺 for 台 is the same word.
            out[f"{way} loose glyphs"] += same(wanted.translate(VARIANTS), got.translate(VARIANTS))
    return out, reasons, untyped, marks



def table_row(title, out):
    return [
        title, str(out["glyphs"]), str(out["words"]),
        share(out["first"], out["words"]), share(out["five"], out["words"]),
        share(out["whole words"], out["words"]), share(out["word glyphs"], out["glyphs"]),
        share(out["leader glyphs"], out["glyphs"]),
        share(out["leader loose glyphs"], out["glyphs"]),
        f"{out['leader right runs']}/{out['leader runs']}",
        share(out["guided glyphs"], out["glyphs"]),
        str(out["word keys"]), str(out["leader keys"]), str(out["guided keys"]),
    ]


HEAD = ["article", "glyphs", "words", "target 1st", "target in 5", "target offered whole",
        "word by word right", "in one go, unpicked", "same, variants aside", "runs all right",
        "in one go, picked", "keys word", "keys unpicked", "keys picked"]


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--dir", type=Path, default=HERE / "local")
    parser.add_argument("--learned", action="store_true", help="the run with LEARN=1")
    parser.add_argument("--list", type=int, default=40, help="words to list for each reason")
    arguments = parser.parse_args()
    folder = arguments.dir / ("typed-learned" if arguments.learned else "typed")
    known = entries()

    total, whys, missed, marks = (collections.Counter() for _ in range(4))
    where = collections.defaultdict(set)
    rows = []
    for file in sorted((arguments.dir / "plan").glob("*.json")):
        plan = json.loads(file.read_text(encoding="utf-8"))
        out, reasons, untyped, wrong = measure(file.stem, folder, plan, known)
        rows.append(table_row(f"{file.stem} {LECTS[plan['lect']]}", out))
        total += out
        marks += wrong
        for (why, word), count in reasons.items():
            whys[why, word] += count
            where[why, word].add(f"{plan['lect']}{file.stem}")
        for glyph, count in untyped.items():
            missed[plan["lect"], glyph] += count
        sources = collections.Counter(entry["from"] for entry in plan["words"])
        print(f"- {file.stem}: readings {dict(sources)}; reasons "
              f"{dict(collections.Counter(why for why, _ in reasons.elements()))}; "
              f"marks {dict(wrong)}; untyped {''.join(untyped.elements()) or 'none'}")
    rows.append(table_row("all", total))
    print()
    for line in [HEAD, ["---"] * len(HEAD), *rows]:
        print("| " + " | ".join(line) + " |")
    print(f"\nbroken promises: {total['broken promises']}; marks typed: {total['marks']}, "
          f"wrong: {dict(marks)}; untyped: {dict(missed)}")
    print("in one go, unpicked, words wrong: " + ", ".join(
        f"{name.split(': ')[1]} {count}" for name, count in total.items() if name.startswith("unpicked wrong")))
    for why in ("missing", "variant", "reading", "bug", "late"):
        found = [(count, word) for (known_why, word), count in whys.most_common() if known_why == why]
        print(f"\n{why}: {sum(count for count, _ in found)} times, {len(found)} words")
        print(", ".join(f"{word}×{count} ({' '.join(sorted(where[why, word]))})"
                        for count, word in found[:arguments.list]))


if __name__ == "__main__":
    main()
