"""The HakSpring extractor says so when it leaves a source row out.

Runs `extract_and_build.js` on a tiny made-up HakSpring checkout. A row the extractor cannot read
used to be able to vanish: the shipped CSV simply lacked the word and the build log said nothing.
"""

from __future__ import annotations

import csv
import io
import json
import shutil
import subprocess
from pathlib import Path

import pytest

SCRIPT = (
    Path(__file__).resolve().parents[1] / "sources/official/hakspring/extract_and_build.js"
)
HEADER = ["編號", "客家語", "客語標音_顯示", "客語標音_查詢"]
# Enough of js/variant-parser.js for a lect without 【】 variants.
PARSER = """module.exports.getLineVariants = line => ({
  main: { word: line.客家語, phonetic: line.客語標音_顯示 }, variants: [] });
"""


def _write(path: Path, rows: list[list[str]]) -> None:
    text = io.StringIO()
    csv.writer(text, lineterminator="\n").writerows([HEADER, *rows])
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"content": text.getvalue()}, ensure_ascii=False), encoding="utf-8")


def _build(root: Path, cert: list[list[str]], gip: list[list[str]]) -> tuple[set, str]:
    if shutil.which("node") is None:
        pytest.skip("node is not installed")
    (root / "js").mkdir()
    (root / "js/variant-parser.js").write_text(PARSER, encoding="utf-8")
    for level in ("基", "初", "中", "中高", "高"):
        _write(root / f"data/cert/115大{level}.json", cert if level == "基" else [])
    _write(root / "data/gip/20261020-大.json", gip)
    _write(root / "data/supp/補字典-大.json", [])
    dump = root / "records.json"
    done = subprocess.run(
        ["node", str(SCRIPT), "--lect", "大", "--dump-records", str(dump)],
        env={"HAKSPRING_ROOT": str(root), "PATH": str(Path(shutil.which("node")).parent)},
        capture_output=True,
        text=True,
        check=False,
    )
    assert done.returncode == 0, done.stderr
    records = json.loads(dump.read_text(encoding="utf-8"))
    return {(r["word"], r["tl"]) for r in records}, done.stdout.partition("⚠")[2]


def test_tortoise_shell_brackets_are_parentheses(tmp_path):
    pairs, warnings = _build(tmp_path, [], [["1", "蚊腳－－無髀﹝比﹞", "mún giôg -- mǒ bî (bî)", ""]])
    assert pairs == {("蚊腳－－無髀", "mún-giôg-mǒ-bî"), ("比", "bî")}
    assert warnings == ""


def test_a_row_that_is_left_out_is_reported(tmp_path):
    pairs, warnings = _build(
        tmp_path,
        [["1", "此腔無此詞條", "", ""], ["2", "赤腳", "", ""], ["3", "…兜", "...dēu", ""]],
        [
            ["1", "雙巴", "小稱變調讀sūng bá", ""],
            ["2", "大細", "tai553 se553", ""],
            ["3", "屋〔家〕", "vûg kā", ""],
            ["4", "人", "ngǐn", ""],
        ],
    )
    assert ("人", "ngǐn") in pairs
    for word in ("赤腳", "雙巴", "大細", "屋〔家〕"):
        assert warnings.count(word) == 1, (word, warnings)
    assert "「〔」" in warnings
    for quiet in ("此腔無此詞條", "…兜"):
        assert quiet not in warnings
