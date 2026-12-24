"""tools/hakfa/coverage.py: what counts as "HakSpring has it, Kipan cannot type it"."""

from __future__ import annotations

import csv
import importlib.util
import io
import json
from collections import defaultdict
from pathlib import Path

import pytest

TOOL = Path(__file__).resolve().parents[2] / "tools/hakfa/coverage.py"
spec = importlib.util.spec_from_file_location("hakfa_coverage", TOOL)
coverage = importlib.util.module_from_spec(spec)
spec.loader.exec_module(coverage)


@pytest.mark.parametrize(
    ("cell", "expected"),
    [
        ("tì ngiam", "tì-ngiam"),
        ("--he", "--he"),
        ("ngìd gá qiǎng，ia gá ì", "ngìd-gá-qiǎng-ia-gá-ì"),
        ("合音dúi kî sî", None),
        ("shòng dò / shòng fǔi", None),
        ("deen1 děen", None),
        ("", None),
    ],
)
def test_plain_reading(cell, expected):
    assert coverage.plain_reading(cell) == expected


def test_headwords_split_words_but_not_sayings():
    assert coverage.headwords("上到、上回【上擺】") == (["上到", "上回"], ["上擺"])
    assert coverage.headwords("日擎晴，夜擎雨／日枷晴，夜枷雨")[0] == ["日擎晴，夜擎雨", "日枷晴，夜枷雨"]


def write_source(root, name, rows):
    buffer = io.StringIO()
    writer = csv.writer(buffer)
    writer.writerows([["客家語", "客語標音_顯示"], *rows])
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"content": buffer.getvalue()}), encoding="utf-8")


def test_survey_reports_missing_words_readings_and_stale_exceptions(tmp_path):
    (tmp_path / "glyph_mapping.json").write_text("{}", encoding="utf-8")
    write_source(
        tmp_path,
        "data/curated/加詞-四.json",
        [["體驗", "tì ngiam"], ["規劃", "gúi vag"], ["日常", "ngìd sǒng"], ["緊…緊…", "gìn gìn"]],
    )
    surnames = tmp_path / coverage.SURNAMES
    surnames.parent.mkdir(parents=True)
    surnames.write_text("腔,客家語,客語標音_顯示\n", encoding="utf-8")
    shipped = {lect: defaultdict(set) for lect in coverage.LECTS}
    shipped["四"]["體驗"].add("tì-ngiam")
    shipped["四"]["規劃"].add("gúi-fag")
    exceptions = {"known_gaps": {}, "words": [{"lect": "四", "word": "體驗", "reason": "no-reading"}]}

    missing, looked_up, stale = coverage.survey(tmp_path, shipped, exceptions)

    assert [(m[2], m[4], m[5]) for m in missing] == [
        ("規劃", "reading", None),
        ("日常", "word", None),
        ("緊…緊…", "word", "pattern"),
    ]
    assert looked_up["四", "加詞"] == 4
    assert stale == [("四", "體驗")]


def test_every_exception_names_a_known_reason():
    exceptions = json.loads(coverage.EXCEPTIONS.read_text(encoding="utf-8"))
    assert {entry["reason"] for entry in exceptions["words"]} <= set(exceptions["reasons"])
    assert {"empty", "pattern"} <= set(exceptions["reasons"])
