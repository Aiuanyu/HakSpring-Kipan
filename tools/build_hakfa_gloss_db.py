#!/usr/bin/env python3
"""Build assets/dictionaries/gloss.db (SQLite), the Hakfa pocket dictionary.

Sources, read from a HakSpring checkout (`HAKSPRING_ROOT`, default `../HakSpring`):

- `data/cert/<year><lect><level>.json`  certification vocabulary (newest complete year)
- `data/gip/<date>-<lect>.json`         MOE Hakfa dictionary (newest date per lect)
- `data/gip/<date>-<lect>.csv`          same rows; only 相似詞 and 方言點, which the JSON lacks
- `data/sub-dialects-fill/南四縣.json`   Southern Sixian readings the certification left unmarked

One row per (word, lect, reading). A cell that lists several words and several readings is
taken apart into the pairs it states; a cell that cannot be paired for certain is written to the
report (`--report FILE`) and never guessed. The notation is documented in HakSpring's
`data/annotations.md`. Rules and schema: `docs/hakfa/gloss-db.md`.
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
from collections import Counter
from itertools import product
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
HAKSPRING_ROOT = Path(os.environ.get("HAKSPRING_ROOT", str(REPO_ROOT.parent / "HakSpring")))
OUTPUT_DB = REPO_ROOT / "assets" / "dictionaries" / "gloss.db"
PUA_MAP = REPO_ROOT / "dictionary/sources/official/hakspring/data/pua-map.json"

# (lect_id, display name, file key), in the project-wide order "四南海大平安".
LECT_ROSTER = [
    ("xiien", "四縣", "四"),
    ("namxiian", "南四縣", "南"),
    ("hoiliug", "海陸", "海"),
    ("taibu", "大埔", "大"),
    ("ngiaupin", "饒平", "平"),
    ("zhioon", "詔安", "安"),
]
CERT_LEVELS = ["基", "初", "中", "中高", "高"]
NO_ENTRY = "此腔無此詞條"

# Tone value -> combining mark, as in extract_and_build.js LECT_TONES. The JSON is already in
# tone marks; this covers 方言點 readings and the syllables upstream glued together (`cu11e31`).
ACUTE, GRAVE, CARON, CIRCUMFLEX, MACRON = "\u0301", "\u0300", "\u030c", "\u0302", "\u0304"
SIXIAN_TONES = {"24": ACUTE, "11": CARON, "31": GRAVE, "55": "", "2": GRAVE, "5": ""}
LECT_TONES = {
    "四": SIXIAN_TONES,
    "南": SIXIAN_TONES,
    "海": {"53": GRAVE, "24": ACUTE, "11": CARON, "33": MACRON, "55": "", "2": GRAVE, "5": ""},
    "大": {"33": MACRON, "113": CARON, "31": CIRCUMFLEX, "53": GRAVE, "21": CIRCUMFLEX,
           "54": GRAVE, "35": ACUTE, "2": GRAVE, "5": ""},
    "平": {"11": CARON, "55": "", "53": GRAVE, "24": ACUTE, "31": CIRCUMFLEX, "2": GRAVE, "5": ""},
    "安": {"11": CARON, "53": GRAVE, "31": CIRCUMFLEX, "55": "", "24": ACUTE, "43": GRAVE,
           "33": MACRON, "2": GRAVE, "5": ""},
}

# Notes in the MOE reading column. READING_NOTES introduce another reading of the word;
# SANDHI_NOTES a fused or sandhi form, kept but labelled so it is not taken for the citation form.
READING_NOTES = ["又俗音", "又讀", "又音", "俗音", "特殊音", "特", "又", "文", "白"]
SANDHI_NOTES = {
    "小稱變調讀": "小稱變調",
    "為後字變調": "後字變調", "後字變調又讀": "後字變調", "後字變調讀": "後字變調",
    "後字變調為": "後字變調", "後字變調": "後字變調",
    "合音讀": "合音", "合音": "合音",
}
NOTE_RE = re.compile(
    "(" + "|".join(sorted([*READING_NOTES, *SANDHI_NOTES], key=len, reverse=True)) + r")\s*\d*\s*\.?\s*")

# Labels a row can carry in `dialect_tags`, in display order.
TAGS = ["卓蘭", "桃園", "平鎮", "竹北", "六家", "高樹", "美濃", "內埔", "石岡", "小稱變調", "後字變調", "合音"]

OPEN, CLOSE = "(", ")"
COUNT_MISMATCH = "音節數摎字數對毋著"
KEPT = "（讀音照收）"


class Unpaired(Exception):
    """The cell does not say for certain which word goes with which reading."""


class PartlyPaired(Unpaired):
    """Some pairs are certain (`pairs`), the rest of the cell is not."""

    def __init__(self, pairs, reason):
        super().__init__(reason)
        self.pairs = pairs


# ── text helpers ──────────────────────────────────────────────────────────────────────────────

def headword_length(word: str) -> int:
    """Characters of `word` that are read: punctuation, spaces and ASCII are not."""
    return sum(ch > "\x7f" and (unicodedata.category(ch)[0] not in "PZC" or unicodedata.category(ch) == "Co")
               for ch in word)


def is_syllable(token: str) -> bool:
    return any(ch.isalpha() for ch in token)


def syllables(reading: str) -> list:
    return [t for t in re.split(r"[\s，,；;、…\-－。]+", reading) if is_syllable(t)]


def toneless(reading: str) -> str:
    return "".join(ch for ch in unicodedata.normalize("NFD", reading).lower() if "a" <= ch <= "z")


def edit_distance(a: str, b: str) -> int:
    row = list(range(len(b) + 1))
    for i, ca in enumerate(a, 1):
        previous, row[0] = row[0], i
        for j, cb in enumerate(b, 1):
            previous, row[j] = row[j], min(row[j] + 1, row[j - 1] + 1, previous + (ca != cb))
    return row[-1]


def tone_values_to_marks(text: str, lect: str) -> str:
    """`cu11e31` -> `cǔ è`. An unknown tone value stays, and is then rejected by `tidy_reading`."""
    tones = LECT_TONES[lect]
    text = re.sub(r"([a-z]) +(\d{1,3})(?=\s|$)", r"\1\2", text)
    values = "|".join(sorted(tones, key=len, reverse=True))

    def convert(match):
        base = unicodedata.normalize("NFD", match.group(1))
        base = "".join(ch for ch in base if not unicodedata.combining(ch))
        for vowel in "aoeuinm":
            if vowel in base:
                base = base.replace(vowel, vowel + tones[match.group(2)], 1)
                break
        return base + " "

    return re.sub(rf"([^\W\d_]+)({values})(?!\d)", convert, text)


def normalize_reading_cell(text: str, lect: str) -> str:
    text = re.sub(r"<br\s*/?>|[\r\n]+", " / " if "/" not in text else " // ", text)
    text = re.sub(r"</?\w+>", "", text)
    text = text.replace("（", OPEN).replace("）", CLOSE).replace("／", "/")
    text = re.sub(r"[ˊˇˋ]", "", text)
    text = re.sub(r"\.{2,}", "…", text)
    text = re.sub(r"\s+", " ", unicodedata.normalize("NFC", text)).strip()
    text = re.sub(r"(?<=\S) /(?=[^\s/])|(?<=[^\s/])/ (?=\S)", "/", text)
    return tone_values_to_marks(text, lect).strip() if re.search(r"\d", text) else text


def tidy_reading(reading: str) -> str:
    """Final spelling of one reading; Unpaired when it still holds something that is not one."""
    reading = re.sub(r"\s+", " ", reading)
    reading = re.sub(r"\s*([，；、])\s*", r"\1", reading)
    reading = re.sub(r"\s*(?:－－|──|--)\s*", " -- ", reading)
    reading = re.sub(r"\s*…\s*", "… ", reading).strip(" ，；、/。」】")
    letters = unicodedata.normalize("NFD", reading)
    if not re.fullmatch(r"[A-Za-z\u0300-\u036f \-，；、…]+", letters) or not syllables(reading):
        raise Unpaired("讀音欄有看毋懂个符號")
    return unicodedata.normalize("NFC", reading)


def split_top(text: str, separator: str) -> list:
    """Split on `separator` outside parentheses."""
    parts, depth, start = [], 0, 0
    for i, ch in enumerate(text):
        depth += (ch == OPEN) - (ch == CLOSE)
        if ch == separator and depth == 0:
            parts.append(text[start:i])
            start = i + 1
    return [p.strip() for p in [*parts, text[start:]]]


def top_groups(text: str) -> list:
    """(start, end) of each outermost parenthesis, `text[start] == '('`, `text[end - 1] == ')'`."""
    spans, depth, start = [], 0, 0
    for i, ch in enumerate(text):
        if ch == OPEN:
            start = i if depth == 0 else start
            depth += 1
        elif ch == CLOSE:
            depth -= 1
            if depth == 0:
                spans.append((start, i + 1))
    if depth:
        raise Unpaired("括號毋成對")
    return spans


# ── one word, one reading cell ────────────────────────────────────────────────────────────────

def readings_of(length: int, text: str) -> list:
    """Every reading `text` gives for a word of `length` characters.

    `/` and parentheses either swap one syllable (`kói cìi/sìi`, `shed(shid) pón`) or the whole
    word (`tiu zèu/liu zèu`, `nga gǎu(nga gǒ)`); the syllable count tells which.
    """
    text = text.strip()
    whole = re.split(r"\s+//?\s+", text)
    if len(whole) > 1:
        return [r for part in whole for r in readings_of(length, part)]

    groups = top_groups(text)
    if groups:
        out = []
        plain = "".join(text[a:b] for a, b in zip([0, *(e for _, e in groups)],
                                                 [*(s for s, _ in groups), len(text)]))
        out += readings_of(length, plain)
        swaps = {}  # `fièd(hièd) liu fièd(hièd) chog`: the same swap twice is one choice
        for start, end in groups:
            content = text[start + 1:end - 1].strip()
            if len(syllables(re.sub(r"\([^()]*\)", "", content))) == length:
                out += readings_of(length, content)
            elif len(syllables(content)) == 1:
                swaps.setdefault((re.search(r"[^\s()/]*$", text[:start].rstrip())[0], content), []).append(start)
            else:
                raise Unpaired("括號內个音節數對毋著")
        for (_, content), starts in swaps.items():
            swapped, position = "", 0
            for start, end in groups:
                swapped += text[position:start]
                if start in starts:
                    swapped = re.sub(r"[^\s/]+$", "", swapped.rstrip()) + content
                position = end
            out += readings_of(length, swapped + text[position:])
        return list(dict.fromkeys(out))

    if len(syllables(text.replace("/", ""))) == length and "/" not in text:
        return [tidy_reading(text)]
    if "/" in text:
        parts = [p.strip() for p in text.split("/")]
        if len(syllables(text)) == length and "" not in parts:
            tokens = [t.split("/") for t in text.split(" ")]
            options = [t for t in tokens if len(t) > 1]
            if len({len(t) for t in options}) == 1 and len({tuple(t) for t in options}) == 1:
                # The same alternation twice (`sǎ/siùg sǎ/siùg`) is one choice, not four readings.
                count = len(options[0])
                rows = [[t[i] if len(t) > 1 else t[0] for t in tokens] for i in range(count)]
            else:
                rows = product(*tokens)
            return [tidy_reading(" ".join(r)) for r in rows]
        if all(len(syllables(p)) == length for p in parts):
            return [tidy_reading(p) for p in parts]
    tokens = text.split(" ")
    if length and len(tokens) == 2 * length:
        # Two whole readings run together (`nêeu zû nêu zû`). Unlike halves are something else.
        halves = [" ".join(tokens[:length]), " ".join(tokens[length:])]
        first, second = map(toneless, halves)
        if 3 * edit_distance(first, second) <= max(len(first), len(second)):
            return [r for half in halves for r in readings_of(length, half)]
    raise Unpaired(COUNT_MISMATCH)


def pick_slash(text: str, index: int) -> str:
    """`rhiog/iog ê`, index 1 -> `iog ê`: take one side of every syllable-level slash."""
    return " ".join(t.split("/")[index] if "/" in t else t for t in text.split(" "))


# ── several words, several readings ───────────────────────────────────────────────────────────

def split_words(cell: str):
    """`A（B、C）` -> (`A`, [`B`, `C`]). Digits (`八（8）`) are not another word."""
    groups = re.findall(r"（([^（）]*)）", cell.replace("(", "（").replace(")", "）"))
    base = re.sub(r"[（(][^（）()]*[）)]", "", cell).strip()
    others = [w.strip() for g in groups for w in re.split(r"[、，,/／]", g)]
    return base, [w for w in others if w and not re.search(r"[A-Za-z0-9]", w)], len(groups)


def pair_cell(cell: str, text: str) -> list:
    """(word, reading) pairs a word cell and a reading cell state together."""
    base, others, group_count = split_words(cell)
    if not base:
        raise Unpaired("無詞目")
    if not others:
        if re.search(r"、", base) and "，" not in base and len(split_top(text, "、")) == len(base.split("、")):
            return [(w.strip(), r) for w, t in zip(base.split("、"), split_top(text, "、"))
                    for r in readings_of(headword_length(w), t)]
        try:
            return [(base, r) for r in readings_of(headword_length(base), text)]
        except Unpaired:
            # One word, one plain reading: the pair is certain, only the count is odd (`幾下` giá).
            if re.search(r"[()/、]", text):
                raise
            raise PartlyPaired([(base, tidy_reading(text))], COUNT_MISMATCH + KEPT) from None
    if group_count > 1:
        raise Unpaired("詞目有兩組以上个括號")

    groups = top_groups(text)
    if not groups:
        # One reading for two spellings (`乳（奶）` nen): only words of that very length share it.
        pairs, unread = [], []
        for word in [base, *others]:
            try:
                pairs += [(word, r) for r in readings_of(headword_length(word), text)]
            except Unpaired:
                unread.append(word)
        if unread:
            raise PartlyPaired(pairs, f"「{'、'.join(unread)}」無標讀音")
        return pairs

    # The parenthesis that lists the other words' readings; the rest are syllable variants.
    odd = None
    for (start, end), separator in product(reversed(groups), "、/"):
        listed = split_top(text[start + 1:end - 1], separator)
        if len(listed) != len(others):
            continue
        try:
            pairs = [(base, r) for r in readings_of(headword_length(base), f"{text[:start].rstrip()}{text[end:]}")]
        except Unpaired:
            continue
        try:
            for word, part in zip(others, listed):
                pairs += [(word, r) for r in readings_of(headword_length(word), part)]
            return pairs
        except Unpaired:
            # As many readings as words, in order: certain too, when each is a plain reading.
            if odd is None and not re.search(r"[()/]", "".join(listed)):
                odd = [p for p in pairs if p[0] == base] + [(w, tidy_reading(t)) for w, t in zip(others, listed)]
    if odd:
        raise PartlyPaired(odd, COUNT_MISMATCH + KEPT)
    start, end = groups[-1]
    try:
        pairs = [(base, r) for r in readings_of(headword_length(base), f"{text[:start].rstrip()}{text[end:]}")]
    except Unpaired:
        pairs = []
    raise PartlyPaired(pairs, "括號內个詞摎讀音對毋起來")


def pair_reading_only(cell: str, main_pairs: list, text: str) -> list:
    """A regional block with readings but no words: `盡尾（第一尾、最尾）` … `【zùi mí】`.

    When it mirrors the word cell it is paired like one. Otherwise each reading goes to the word
    whose main reading it is a clear variant of (at least half the letters shared, and closer than
    any other word); anything less certain is Unpaired.
    """
    _, others, _ = split_words(cell)
    if not others:
        return pair_cell(cell, text)
    if top_groups(text):
        try:
            return pair_cell(cell, text)
        except Unpaired:
            pass
    main = {}
    for word, reading in main_pairs:
        main.setdefault(word, []).append(toneless(reading))
    pairs, failed = [], []
    pieces = [text]
    if top_groups(text):
        start, end = top_groups(text)[-1]
        pieces = [f"{text[:start].rstrip()}{text[end:]}", text[start + 1:end - 1]]
    for piece in [p for t in pieces for p in split_top(t, "、")]:
        scored = []
        for word, keys in main.items():
            try:
                found = readings_of(headword_length(word), piece)
            except Unpaired:
                continue
            distance = min(edit_distance(toneless(found[0]), key) for key in keys)
            scored.append((distance, max(map(len, keys)), word, found, keys))
        best = min((s[0] for s in scored), default=None)
        chosen = [s for s in scored if s[0] == best and 2 * s[0] <= s[1]]
        if not chosen or len({tuple(s[4]) for s in chosen}) > 1:
            failed.append(piece)
            continue
        pairs += [(word, r) for _, _, word, found, _ in chosen for r in found]
    if failed:
        raise PartlyPaired(pairs, f"讀音「{'、'.join(failed)}」毋知係哪隻詞个")
    return pairs


# ── certification regional blocks 【】 ──────────────────────────────────────────────────────────

def split_blocks(text: str):
    return re.sub(r"【[^】]*】", "", text).strip(), [b.strip() for b in re.findall(r"【([^】]*)】", text)]


def is_wrapped(text: str) -> bool:
    return bool(re.fullmatch(r"[（(].*[）)]", text)) and len(top_groups(text.replace("（", OPEN).replace("）", CLOSE))) == 1


class Collector:
    """Pairs of one source row, plus what could not be paired."""

    def __init__(self):
        self.pairs = []  # (region, tag, word, reading)
        self.problems = []  # reason

    def add(self, region, tag, pairing, *args):
        try:
            found = pairing(*args)
        except Unpaired as error:
            found = getattr(error, "pairs", [])
            self.problems.append(str(error))
        self.pairs += [(region, tag, w, r) for w, r in found]
        return found


def cert_sixian_pairs(word_cell: str, reading_cell: str) -> Collector:
    """四縣 rows. Outside 【】 is (Northern) Sixian, 【】 Southern Sixian, 【（）】 Meinong."""
    out = Collector()
    word, word_blocks = split_blocks(word_cell)
    reading, reading_blocks = split_blocks(reading_cell)
    main = out.add("四", "", pair_cell, word, reading) if word or reading else []

    south_words = [b for b in word_blocks if not is_wrapped(b)]
    south_readings = [b for b in reading_blocks if not is_wrapped(b)]
    meinong_words = [b[1:-1].strip() for b in word_blocks if is_wrapped(b)]
    meinong_readings = [b[1:-1].strip() for b in reading_blocks if is_wrapped(b)]

    for i, block in enumerate(south_readings):
        # `裌仔【（掛裌仔）】` / `【gàb è (gua gàb è)】`: the Meinong reading sits in the Southern block.
        groups = top_groups(block)
        if len(meinong_words) > len(meinong_readings) and groups and groups[-1][1] == len(block):
            start, end = groups[-1]
            south_readings[i] = block[:start].strip()
            meinong_readings.append(block[start + 1:end - 1])

    def reading_only(region, tag, block):
        out.add(region, tag, pair_reading_only, word, main, block)

    def with_word(block_word, block):
        # `佢等` / `ǐ dén (ǐ nén)`: no second word in the word block, so the parenthesis is Meinong.
        groups = top_groups(block)
        if groups and groups[-1][1] == len(block) and not split_words(block_word)[1]:
            found = out.add("南", "", pair_cell, block_word, block)
            out.pairs[len(out.pairs) - len(found) + 1:] = [("南", "美濃", w, r) for w, r in found[1:]]
        else:
            out.add("南", "", pair_cell, block_word, block)

    if not south_words:
        base, others, _ = split_words(word)
        if len(south_readings) == 1 + len(others) > 1:
            for one, block in zip([base, *others], south_readings):
                out.add("南", "", pair_cell, one, block)
        else:
            for block in south_readings:
                groups = top_groups(block)
                if groups and groups[-1][1] == len(block) and not others and groups[-1][0]:
                    with_word(word, block)
                else:
                    reading_only("南", "", block)
    elif not south_readings and len(south_words) == 1:
        # `肚屎【肚笥】` dù sìi: one reading for both spellings.
        out.add("南", "", pair_cell, south_words[0], reading)
    elif len(south_readings) == len(south_words) + 1:
        reading_only("南", "", south_readings[0])
        for one, block in zip(south_words, south_readings[1:]):
            with_word(one, block)
    elif len(south_readings) == len(south_words):
        for one, block in zip(south_words, south_readings):
            with_word(one, block)
    else:
        out.problems.append("【】內个詞摎讀音數量無共樣")

    extra = len(meinong_readings) - len(meinong_words)
    if extra < 0:
        out.problems.append("【（）】內个詞摎讀音數量無共樣")
    else:
        for block in meinong_readings[:extra]:
            reading_only("南", "美濃", block)
        for one, block in zip(meinong_words, meinong_readings[extra:]):
            words, blocks = one.split("、"), split_top(block, "、")
            if len(words) != len(blocks):
                out.problems.append("【（）】內个詞摎讀音數量無共樣")
                continue
            for w, b in zip(words, blocks):
                out.add("南", "美濃", pair_cell, w, b)
    return out


def cert_raoping_pairs(word_cell: str, reading_cell: str) -> Collector:
    """饒平 rows. Outside 【】 is Hsinchu; 【A／B】 is Zhuolan／Taoyuan, 【A】 both."""
    out = Collector()
    word, word_blocks = split_blocks(word_cell)
    reading, reading_blocks = split_blocks(reading_cell)
    main = out.add("平", "", pair_cell, word, reading)
    if len(word_blocks) > 1 or len(reading_blocks) > 1:
        out.problems.append("【】毋只一組")
        return out
    if not word_blocks and not reading_blocks:
        return out

    words = split_top(word_blocks[0].replace("／", "/").replace("（", OPEN).replace("）", CLOSE), "/") if word_blocks else []
    readings = split_top(reading_blocks[0], "/") if reading_blocks else []
    regions = ["卓蘭", "桃園"]
    if len(words) > 2:
        out.problems.append("【】內毋只兩份")
        return out

    def add(tag, side_word, text):
        if side_word is None:
            out.add("平", tag, pair_reading_only, word, main, text)
        else:
            out.add("平", tag, pair_cell, side_word, text)

    def fits(side_word, text):
        try:
            if side_word is None:
                pair_reading_only(word, main, text)
            else:
                pair_cell(side_word, text)
            return True
        except Unpaired:
            return False

    sides = words if len(words) == 2 else [words[0] if words else None] * 2
    if len(readings) == 2 and (all(fits(w, t) for w, t in zip(sides, readings))
                               or not re.search(r"\S/\S", reading_blocks[0])):
        for tag, side_word, text in zip(regions, sides, readings):
            add(tag, side_word, text)
    elif len(readings) >= 2 and all(t.count("/") in (0, 1) for t in reading_blocks[0].split(" ")) \
            and all(fits(w, pick_slash(reading_blocks[0], i)) for i, w in enumerate(sides)):
        # `rhiog/iog ê`: the slash swaps syllables inside one reading.
        for i, side_word in enumerate(sides):
            add(regions[i], side_word, pick_slash(reading_blocks[0], i))
    elif len(readings) == 2:
        for tag, side_word, text in zip(regions, sides, readings):
            add(tag, side_word, text)
    elif len(readings) == 1 and len(words) < 2:
        add("卓蘭　桃園", sides[0], readings[0])
    elif len(readings) == 1:
        for tag, side_word in zip(regions, sides):
            add(tag, side_word, readings[0])
    elif not readings and len(words) == 1:
        add("卓蘭　桃園", words[0], reading)
    else:
        out.problems.append("【】內个詞摎讀音數量無共樣")
    return out


# ── MOE dictionary ────────────────────────────────────────────────────────────────────────────

def split_notes(text: str) -> list:
    """`文fǔn tǒng 白pǔn tǒng` -> [('', 'fǔn tǒng'), ('', 'pǔn tǒng')]; a sandhi form keeps its tag."""
    text = re.sub(r"「[^」]*」\s*合音", "", text)
    text = re.sub(r"小稱變調讀本調為\s*([^，]+)，", r"/ \1 小稱變調讀", text)
    parts = NOTE_RE.split(text)
    out = [("", parts[0])]
    for note, reading in zip(parts[1::2], parts[2::2]):
        # `後字變調又讀A 又讀B`: a plain 又讀 after a sandhi note starts afresh.
        out.append((SANDHI_NOTES.get(note, ""), reading))
    return [(tag, re.sub(r"^/\s|\s/$", "", r.strip()).strip()) for tag, r in out if is_syllable(r)]


def gip_pairs(word_cell: str, reading_cell: str) -> Collector:
    """One headword, one or more readings, so the pairing itself is never in doubt.

    A syllable count that differs from the headword is upstream's to fix: it is reported, and the
    reading kept when the row has no other.
    """
    out = Collector()
    # The parenthesis of a two-part saying explains the pun (`白咈（核）`); its reading repeats.
    word = re.sub(r"[（(﹝][^（）()﹝﹞]*[）)﹞]", "", word_cell).strip()
    if word != word_cell:
        reading_cell = re.sub(r"\s*\([^()]*\)", "", reading_cell)
    length = headword_length(word)
    odd = []
    for tag, text in split_notes(reading_cell):
        for whole in re.split(r"\s+/\s+", text):
            try:
                out.pairs += [("", tag, word, r) for r in readings_of(length, whole)]
            except Unpaired as error:
                try:
                    pair = ("", tag, word, tidy_reading(whole))
                except Unpaired as unreadable:
                    out.problems.append(f"{unreadable}：{whole}")
                    continue
                if tag:
                    out.pairs.append(pair)  # fused forms are shorter by nature
                else:
                    odd.append((pair, str(error)))
    if any(not p[1] for p in out.pairs):
        # Beside a whole reading this is a fragment upstream cut short (`又讀zîi gúd` of 排子骨).
        out.problems += [f"{error}：{pair[3]}" for pair, error in odd]
    else:
        out.pairs = [pair for pair, _ in odd] + out.pairs
        out.problems += [f"{error}{KEPT}" for _, error in odd]
    return out


PLACE_RE = re.compile(r"^【?(高樹|美濃|內埔|石岡|平鎮|卓蘭|竹北|六家)鎮?\u00ad?(?:又音|又讀)?\s*\|(.*)$", re.S)


def place_pairs(word: str, cell: str, lect: str) -> Collector:
    """方言點 `卓蘭|eu31　平鎮|eu31`: readings of the same headword at named places."""
    out = Collector()
    for part in re.split(r"[\u3000；]", cell):
        part = re.sub(r"<[^>]*>", "", part).replace("」", "").strip()
        if not part:
            continue
        match = PLACE_RE.match(part)
        if not match:
            out.problems.append(f"方言點看毋懂：{part}")
            continue
        place, text = match.groups()
        text = re.sub(r"（[^）]*）|】", "", text)
        text = re.sub(r"^\s*特[／/]", "", text)
        for one in dict.fromkeys(t.strip() for t in re.split(r"[\n、／]|又俗音|俗音|又讀|又音|特", text)):
            if not one:
                continue
            try:
                reading = tidy_reading(tone_values_to_marks(one.replace("\u00a0", " "), lect))
                if len(syllables(reading)) != headword_length(word):
                    raise Unpaired("音節數摎字數對毋著")
                out.pairs.append(("", place, word, reading))
            except Unpaired as error:
                out.problems.append(f"方言點 {place}|{one}：{error}")
    return out


# ── definitions and synonyms ──────────────────────────────────────────────────────────────────

def clean_brackets(text: str) -> str:
    return re.sub(r"【.*?】|\(.*?\)|（.*?）", "", text).strip()


def plain_definition(text: str) -> str:
    return re.sub(r"<br\s*/?>", "\n", text).strip()


def short_gloss(definition: str) -> str:
    """The first sentence, which is what the panels show today."""
    text = re.sub(r"^[1-9]\.\s*|^\([1-9]\)\s*", "", definition)
    return re.split(r"[。例：\n]", text)[0].strip()


def synonym_words(text: str) -> set:
    out = set()
    for token in re.split(r"[,，、;；/]+", text):
        token = clean_brackets(token)
        if 1 <= len(token) <= 6 and not re.search(r"[。！？]", token):
            out.add(token)
    return out


def cert_synonyms(definition: str) -> set:
    out = synonym_words(short_gloss(definition))
    for match in re.finditer(r"(?:也|亦)可(?:說|稱|做|作)[為：:\s]*([^\n。；;]+)", definition):
        for word in re.split(r"[,，、;；/]+", match.group(1)):
            word = clean_brackets(word)
            if word and len(word) <= 8:
                out.add(word)
    return out


def gip_synonyms(definition: str, similar: str) -> set:
    out = synonym_words(short_gloss(definition))
    for word in re.split(r"[,，、;；/\s]+", similar):
        word = clean_brackets(word)
        if word and len(word) <= 8 and not re.search(r"[。！？]", word):
            out.add(word)
    return out


# ── sources ───────────────────────────────────────────────────────────────────────────────────

def read_json_table(path: Path) -> list:
    return list(csv.DictReader(io.StringIO(json.loads(path.read_text(encoding="utf-8"))["content"])))


def latest_cert_year(folder: Path) -> str:
    names = {p.name for p in folder.glob("*.json")}
    keys = [k for _, _, k in LECT_ROSTER if k != "南"]
    for year in sorted({n[:3] for n in names if n[:3].isdigit()}, reverse=True):
        if all(f"{year}{k}{level}.json" in names for k in keys for level in CERT_LEVELS):
            return year
    raise SystemExit(f"{folder}: no certification year with every lect and level")


def latest_gip_file(folder: Path, key: str) -> Path:
    files = sorted(folder.glob(f"*-{key}.json"))
    if not files:
        raise SystemExit(f"{folder}: no MOE dictionary file for {key}")
    return files[-1]


def load_pua_map(root: Path) -> dict:
    out = {}
    for path in (root / "glyph_mapping.json", PUA_MAP):
        for code, text in json.loads(path.read_text(encoding="utf-8")).items():
            out[int(code.removeprefix("U+"), 16)] = text
    return out


class GlossBuilder:
    def __init__(self, root: Path, full_gloss: bool = False):
        self.data = root / "data"
        self.full_gloss = full_gloss
        self.pua = load_pua_map(root)
        self.entries = {}  # (word, lect_id, reading) -> entry
        self.report = []  # (kind, lect, source, id, word cell, reading cell, reason)
        self.names = {key: (lect_id, name) for lect_id, name, key in LECT_ROSTER}

    def word_cell(self, text: str) -> str:
        return re.sub(r"\s*(?:<br\s*/?>|[\r\n])+\s*", "", text).replace("\u00a0", " ").strip().translate(self.pua)

    def note(self, kind, lect, source, row, reason):
        self.report.append((kind, lect, source, row["編號"], row["客家語"], row["客語標音_顯示"], reason))

    def note_problem(self, lect, source, row, reason):
        kind = "方言點無收" if reason.startswith("方言點") else "音節數有疑問" if KEPT in reason else "拆不成對"
        self.note(kind, lect, source, row, reason)

    def add(self, lect, pairs, definition, synonyms, source, headword):
        lect_id, lect_name = self.names[lect]
        for tag, word, reading in pairs:
            entry = self.entries.setdefault((word, lect_id, reading), {
                "lect_name": lect_name, "glosses": [], "other_glosses": [], "synonyms": set(), "sources": set(), "tags": [],
            })
            gloss = definition if self.full_gloss else short_gloss(definition)
            # `卵（春）` 蛋 lists 春 only as another way to say 卵: 春's own rows define it first.
            glosses = entry["glosses" if word == headword else "other_glosses"]
            if gloss and gloss not in glosses:
                glosses.append(gloss)
            entry["synonyms"] |= synonyms
            entry["sources"].add(source)
            entry["tags"].append(tag)

    def usable(self, lect, source, row) -> bool:
        if row["客家語"].strip() in ("", NO_ENTRY):
            self.note("無詞條", lect, source, row, NO_ENTRY)
            return False
        if not row["客語標音_顯示"].strip():
            self.note("無讀音", lect, source, row, "來源讀音欄空白")
            return False
        return True

    def read_cert(self):
        folder = self.data / "cert"
        year = latest_cert_year(folder)
        fill_file = self.data / "sub-dialects-fill" / "南四縣.json"
        fill = {(e["來源檔"], e["編號"]): e
                for e in json.loads(fill_file.read_text(encoding="utf-8"))["entries"]}
        for key in [k for _, _, k in LECT_ROSTER if k != "南"]:
            for level in CERT_LEVELS:
                stem = f"{year}{key}{level}"
                for row in read_json_table(folder / f"{stem}.json"):
                    if self.usable(key, stem, row):
                        self.add_cert_row(key, stem, row, fill)

    def add_cert_row(self, key, stem, row, fill):
        word = self.word_cell(row["客家語"])
        reading = normalize_reading_cell(row["客語標音_顯示"], key)
        definition = plain_definition(row["華語詞義"])
        synonyms = cert_synonyms(definition)
        if key == "四":
            result = cert_sixian_pairs(word, reading)
        elif key == "平":
            result = cert_raoping_pairs(word, reading)
        else:
            result = Collector()
            result.add(key, "", pair_cell, word, reading)
        for reason in result.problems:
            self.note_problem(key, stem, row, reason)
        for region in dict.fromkeys(p[0] for p in result.pairs):
            self.add(region, [p[1:] for p in result.pairs if p[0] == region],
                     definition, synonyms, f"認證-{stem}", split_words(split_blocks(word)[0])[0])
        if key == "四" and "【" not in word + reading:
            self.add_south_fill(stem, row, fill.get((stem, row["編號"])), definition, synonyms)

    def add_south_fill(self, stem, row, entry, definition, synonyms):
        """The certification marks Southern Sixian only sometimes; no mark does not mean "same"."""
        if entry is None or entry["待確認"]:
            self.note("南四縣無讀音", "南", stem, row, "認證無標南四縣音，附表也無（抑係待確認）")
            return
        result = Collector()
        result.add("南", "", pair_cell, self.word_cell(entry["詞目"]), normalize_reading_cell(entry["讀音"], "南"))
        for reason in result.problems:
            self.note_problem("南", f"{stem}（南四縣附表）", row, reason)
        self.add("南", [p[1:] for p in result.pairs], definition, synonyms, f"認證-{stem}（南四縣附表）",
                 split_words(self.word_cell(entry["詞目"]))[0])

    def read_gip(self):
        for _, _, key in LECT_ROSTER:
            path = latest_gip_file(self.data / "gip", key)
            with open(path.with_suffix(".csv"), encoding="utf-8-sig", newline="") as handle:
                raw_rows = list(csv.DictReader(handle))
            rows = read_json_table(path)
            squeeze = lambda text: re.sub(r"\s", "", text)  # noqa: E731
            if [squeeze(r["詞目"]) for r in raw_rows] != [squeeze(r["客家語"]) for r in rows]:
                raise SystemExit(f"{path.name}: the CSV and the JSON do not list the same headwords")
            for row, raw in zip(rows, raw_rows):
                if self.usable(key, path.stem, row):
                    self.add_gip_row(key, path.stem, row, raw)

    def add_gip_row(self, key, stem, row, raw):
        if re.search(r"\d", re.sub(NOTE_RE, "", row["客語標音_顯示"])):
            self.note("來源殘留數字調", key, stem, row, "已轉調符")
        reading = normalize_reading_cell(
            NOTE_RE.sub(lambda m: f" {m.group(1)}", row["客語標音_顯示"]), key)
        result = gip_pairs(self.word_cell(row["客家語"]), reading)
        if result.pairs and raw["方言點"].strip():
            places = place_pairs(result.pairs[0][2], raw["方言點"], key)
            result.pairs += places.pairs
            result.problems += places.problems
        for reason in result.problems:
            self.note_problem(key, stem, row, reason)
        definition = plain_definition(row["華語詞義"])
        for headword in dict.fromkeys(p[2] for p in result.pairs):
            self.add(key, [p[1:] for p in result.pairs], definition,
                     gip_synonyms(definition, raw["相似詞"]), "教典", headword)

    def rows(self):
        """Lect order, words in order of appearance, general readings before regional ones."""
        lect_order = {lect_id: i for i, (lect_id, _, _) in enumerate(LECT_ROSTER)}
        first_seen = {}
        for word, lect_id, _ in self.entries:
            first_seen.setdefault((word, lect_id), len(first_seen))
        out = []
        for order, ((word, lect_id, reading), e) in enumerate(self.entries.items()):
            # A reading that some source gives without a place is not limited to that place.
            tags = [] if "" in e["tags"] else sorted({t for tag in e["tags"] for t in tag.split("　")}, key=TAGS.index)
            glosses = list(dict.fromkeys(e["glosses"] + e["other_glosses"]))
            glosses = glosses if self.full_gloss else glosses[:1]
            out.append(((lect_order[lect_id], first_seen[word, lect_id], bool(tags), order), (
                word, lect_id, e["lect_name"], reading, "\n".join(glosses),
                ",".join(sorted(e["synonyms"])), "、".join(sorted(e["sources"])), "　".join(tags))))
        return [row for _, row in sorted(out, key=lambda item: item[0])]

    def build(self):
        self.read_cert()
        self.read_gip()
        return self.rows()


SCHEMA = """
PRAGMA page_size = 4096;
CREATE TABLE entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    word TEXT NOT NULL,
    lect_id TEXT NOT NULL,
    lect_name TEXT NOT NULL,
    reading TEXT NOT NULL,
    gloss TEXT,
    synonyms TEXT,
    source TEXT,
    dialect_tags TEXT
);
CREATE TABLE synonyms (
    keyword TEXT NOT NULL,
    word TEXT NOT NULL,
    lect_id TEXT NOT NULL,
    PRIMARY KEY(keyword, word, lect_id)
);
CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"""


def read_data_version(root: Path) -> str:
    """The HakSpring data version, compared at packaging time by check_hakfa_gloss_version.py."""
    path = root / "data" / "data_version.json"
    try:
        version = json.loads(path.read_text(encoding="utf-8")).get("version")
    except (OSError, ValueError) as error:
        sys.exit(f"error: cannot read the HakSpring data version from {path}: {error}")
    if not version:
        sys.exit(f"error: {path} has no version")
    return str(version)


def write_database(path: Path, rows: list, data_version: str):
    path.parent.mkdir(parents=True, exist_ok=True)
    partial = path.with_name(path.name + ".partial")
    partial.unlink(missing_ok=True)
    synonyms = sorted({(s, row[0], row[1]) for row in rows for s in row[5].split(",") if s and s != row[0]})
    conn = sqlite3.connect(partial)
    conn.executescript(SCHEMA)
    conn.executemany(
        "INSERT INTO entries (word, lect_id, lect_name, reading, gloss, synonyms, source, dialect_tags)"
        " VALUES (?, ?, ?, ?, ?, ?, ?, ?)", rows)
    conn.executemany("INSERT INTO synonyms (keyword, word, lect_id) VALUES (?, ?, ?)", synonyms)
    conn.execute("INSERT INTO meta (key, value) VALUES ('hakspring_data_version', ?)", (data_version,))
    conn.executescript("""
        CREATE INDEX idx_entries_word ON entries(word);
        CREATE INDEX idx_entries_lect ON entries(lect_id);
        CREATE INDEX idx_synonyms_keyword ON synonyms(keyword);
    """)
    conn.commit()
    conn.execute("VACUUM")
    conn.close()
    partial.replace(path)
    return len(synonyms)


def main(argv=None):
    parser = argparse.ArgumentParser(description="Build assets/dictionaries/gloss.db")
    parser.add_argument("--gloss", choices=["first", "full"], default="first",
                        help="definition length: the first sentence (default) or the whole text")
    parser.add_argument("--output", type=Path, default=OUTPUT_DB)
    parser.add_argument("--report", type=Path, help="write what was left out or looks wrong upstream (TSV)")
    parser.add_argument("--only", help="keep only these words (comma-separated), for the test fixture")
    args = parser.parse_args(argv)

    data_version = read_data_version(HAKSPRING_ROOT)
    builder = GlossBuilder(HAKSPRING_ROOT, full_gloss=args.gloss == "full")
    rows = builder.build()
    if args.only:
        keep = set(args.only.split(","))
        rows = [row for row in rows if row[0] in keep]
    synonym_count = write_database(args.output, rows, data_version)
    size = args.output.stat().st_size / (1024 * 1024)
    print(f"✓ {args.output}: {len(rows)} readings, {synonym_count} synonyms, {size:.2f} MB, HakSpring data {data_version}")
    for kind, count in Counter(r[0] for r in builder.report).most_common():
        print(f"  {kind}: {count}")
    if args.report:
        with open(args.report, "w", encoding="utf-8", newline="") as handle:
            writer = csv.writer(handle, delimiter="\t")
            writer.writerow(["類", "腔", "來源", "編號", "詞目", "標音", "說明"])
            writer.writerows(builder.report)
    return 0


if __name__ == "__main__":
    sys.exit(main())
