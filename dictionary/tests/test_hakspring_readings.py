"""One row of `hakspring.csv` holds one reading, one syllable per `-`.

Two ways the build used to break that:

* a certification reading with a second whole-word reading glued on, 屋下 `vùg hǎ(vùg kǎ)`, lost its
  parentheses and became `vùg-hǎvùg-kǎ`, with `hǎvùg` as a syllable;
* a curated word of several syllables, 企盤 `kí pǎn`, was stored as one syllable `kipan`.

Either puts a made-up syllable into `syllables.fst`, which every lect shares.
"""

from __future__ import annotations

import csv
import unicodedata
from pathlib import Path

DATA = Path(__file__).resolve().parents[1] / "sources/official/hakspring/data/hakspring.csv"
TONE_MARKS = set("\u0300\u0301\u0302\u0304\u030c")
CURATED = 1 << 6

with DATA.open(encoding="utf-8", newline="") as f:
    ROWS = list(csv.DictReader(f))


def _readings(lect: str, word: str) -> set[str]:
    return {r["tl"] for r in ROWS if r["lect"] == lect and r["word"] == word}


def _syllables(row: dict[str, str]) -> list[str]:
    return [s for s in row["tl"].split("-") if s]


def test_every_row_is_split_into_single_syllables():
    bad = [
        (r["lect"], r["word"], r["tl"])
        for r in ROWS
        if any(c.isspace() for c in r["tl"])
        or int(r["syllable_count"]) != min(len(_syllables(r)), 4)
        or any(
            sum(c in TONE_MARKS for c in unicodedata.normalize("NFD", s)) > 1 for s in _syllables(r)
        )
    ]
    assert not bad, bad[:10]


def test_a_second_reading_in_parentheses_is_its_own_row():
    for word, readings in {
        "屋下": {"vùg-hǎ", "vùg-kǎ"},
        "平等": {"pin-dèn", "piang-dèn"},
        "牙膏": {"nga-gǎu", "nga-gǒ"},
        "電話": {"tién-fá", "tién-fà"},
        "冷泧泧": {"lěn-vèd-vèd", "lěn-vàd-vàd"},
    }.items():
        listed = _readings("平", word)
        assert readings <= listed, (word, listed)
        assert all(tl.count("-") == len(word) - 1 for tl in listed), (word, listed)


def test_a_curated_word_keeps_its_syllables():
    rows = {
        (r["lect"], r["word"]): r
        for r in ROWS
        if int(r["bitmask"]) == CURATED and r["word"] in ("企盤", "客源翠")
    }
    assert len(rows) == 12
    kipan = rows["四", "企盤"]
    assert (kipan["tl"], kipan["tl_num"], kipan["tl_abbrev"], kipan["syllable_count"]) == (
        "kí-pǎn",
        "ki2-pan6",
        "kp",
        "2",
    )
    assert rows["四", "客源翠"]["tl_abbrev"] == "hngc"


def test_a_meinong_reading_of_the_last_syllable_keeps_the_others():
    # 𫣆兜【𠊎等】 / én déu【ngǎi dén(nén)】: the parentheses hold only the syllable that changes.
    readings = _readings("南", "𠊎等")
    assert "nén" not in readings, readings
    assert {"ngǎi-dén", "ngǎi-nén"} <= readings, readings


def test_a_character_in_parentheses_takes_only_its_own_syllable():
    # 三年無洗身－－慢（㿸）恁多 is nine characters read as nine syllables, 㿸 included.
    assert _readings("大", "㿸") == {"màn"}
    assert _readings("大", "三年無洗身－－慢恁多") == {"sām-ngiěn-mǒ-sê-shīn-màn-ân-dō"}


def test_words_the_source_once_gave_too_few_syllables():
    # Repaired in HakSpring data 2026120401.
    for lect, word, readings in (
        ("安", "因由", {"rhǐn-rhiù", "rhǐm-rhiù"}),
        ("南", "瓦析仔", {"ngà-sàg-è"}),
        ("大", "搣衰人", {"mêd-sōi-ngǐn"}),
        ("大", "怙杖顛倒怙撐", {"gù-chông-diēn-dò-gù-càng"}),
        ("平", "十字路口", {"shib-síi-lú-kièu"}),
    ):
        assert _readings(lect, word) == readings, (lect, word)


def test_a_synonym_in_tortoise_shell_brackets_leaves_the_headword():
    # gip-16094 蚊腳－－無髀﹝比﹞ `mún giôg -- mǒ bî (bî)`
    assert _readings("大", "蚊腳－－無髀") == {"mún-giôg-mǒ-bî"}
    assert not [r["word"] for r in ROWS if set("﹝﹞") & set(r["word"])]
