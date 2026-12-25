"""tools/hakfa/coverage.py: what counts as "HakSpring has it, Kipan cannot type it"."""

from __future__ import annotations

import csv
import importlib.util
import io
import json
import os
import shutil
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parents[2]
TOOL = ROOT / "tools/hakfa/coverage.py"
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


def write_source(root, name, rows=()):
    buffer = io.StringIO()
    writer = csv.writer(buffer)
    writer.writerows([["客家語", "客語標音_顯示"], *rows])
    path = root / name
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"content": buffer.getvalue()}), encoding="utf-8")


def write_cert(root, year, rows_by_lect=None):
    for lect in "四海大平安":
        for level in ("基", "初", "中", "中高", "高"):
            rows = (rows_by_lect or {}).get(lect, ()) if level == "基" else ()
            write_source(root, f"data/cert/{year}{lect}{level}.json", rows)


@pytest.fixture
def hakspring(tmp_path):
    """A HakSpring checkout with every file the check reads, all of them empty."""
    root = tmp_path / "hakspring"
    write_cert(root, 115)
    for lect in coverage.LECTS:
        write_source(root, f"data/gip/20261020-{lect}.json")
        write_source(root, f"data/supp/補字典-{lect}.json")
        write_source(root, f"data/curated/加詞-{lect}.json")
        if lect != "南":
            write_source(root, f"data/loanwords/外來語-{lect}.json")
    (root / "glyph_mapping.json").write_text("{}", encoding="utf-8")
    (root / "data/data_version.json").write_text('{"version": "2026120401"}', encoding="utf-8")
    (root / "data/supp/教典姓氏.csv").write_text("腔,客家語,客語標音_顯示\n", encoding="utf-8")
    return root


def nothing_shipped():
    return {lect: defaultdict(set) for lect in coverage.LECTS}


NO_EXCEPTIONS = {"known_gaps": {}, "words": []}


def test_survey_reports_missing_words_readings_and_stale_exceptions(hakspring):
    write_source(
        hakspring,
        "data/curated/加詞-四.json",
        [["體驗", "tì ngiam"], ["規劃", "gúi vag"], ["日常", "ngìd sǒng"], ["緊…緊…", "gìn gìn"]],
    )
    shipped = nothing_shipped()
    shipped["四"]["體驗"].add("tì-ngiam")
    shipped["四"]["規劃"].add("gúi-fag")
    exceptions = {"known_gaps": {}, "words": [{"lect": "四", "word": "體驗", "reason": "no-reading"}]}

    missing, looked_up, stale = coverage.survey(hakspring, shipped, exceptions)

    assert [(m[2], m[4], m[5]) for m in missing] == [
        ("規劃", "reading", None),
        ("日常", "word", None),
        ("緊…緊…", "word", "pattern"),
    ]
    assert looked_up["四", "加詞"] == 4
    assert stale == [("四", "體驗")]


def test_the_newest_complete_certification_year_is_read(hakspring):
    write_cert(hakspring, 116, {"四": [["新詞", "xín cǐi"]]})
    write_source(hakspring, "data/cert/115四基.json", [["舊詞", "kiu cǐi"]])
    # One level of the year after: the build does not use it yet either.
    write_source(hakspring, "data/cert/117四基.json", [["未齊", "vi cě"]])

    missing, _, _ = coverage.survey(hakspring, nothing_shipped(), NO_EXCEPTIONS)

    assert [m[2] for m in missing] == ["新詞"]


def test_only_the_newest_dictionary_date_is_read(hakspring):
    write_source(hakspring, "data/gip/20270101-四.json", [["新詞", "xín cǐi"]])
    write_source(hakspring, "data/gip/20261020-四.json", [["舊詞", "kiu cǐi"]])

    missing, _, _ = coverage.survey(hakspring, nothing_shipped(), NO_EXCEPTIONS)

    assert [m[2] for m in missing] == ["新詞"]


def test_a_south_sixian_word_is_looked_for_in_south_sixian(hakspring):
    write_cert(hakspring, 115, {"四": [["𠊎兜【𠊎等】", "ngǎi déu"]]})
    shipped = nothing_shipped()
    shipped["四"]["𠊎兜"].add("ngǎi-déu")
    shipped["四"]["𠊎等"].add("ngǎi-dèn")

    missing, _, _ = coverage.survey(hakspring, shipped, NO_EXCEPTIONS)
    assert [m[2] for m in missing] == ["𠊎等"]

    shipped["南"]["𠊎等"].add("ngǎi-dèn")
    assert coverage.survey(hakspring, shipped, NO_EXCEPTIONS)[0] == []


def run_tool(hakspring, kipan):
    """The command itself, in a copy of the repository layout it reads."""
    tool = kipan / "tools/hakfa/coverage.py"
    return subprocess.run(
        [sys.executable, str(tool), "--hakspring", str(hakspring)], capture_output=True, text=True, encoding="utf-8"
    )


@pytest.fixture
def kipan(tmp_path):
    root = tmp_path / "kipan"
    (root / "tools/hakfa").mkdir(parents=True)
    shutil.copy(TOOL, root / "tools/hakfa")
    (root / "tools/hakfa/coverage-exceptions.json").write_text(
        json.dumps({"reasons": {}, **NO_EXCEPTIONS}), encoding="utf-8"
    )
    data = root / "dictionary/sources/official/hakspring/data"
    data.mkdir(parents=True)
    (data / "hakspring.csv").write_text("word,tl,lect\n講,góng,四\n", encoding="utf-8")
    (data / "pua-map.json").write_text("{}", encoding="utf-8")
    write_version(root, 1)
    return root


def write_version(kipan, count):
    path = kipan / "assets/dictionaries/data_version.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps({"hakspring_data_version": "2026120401", "record_count": count}), encoding="utf-8")


def test_exit_status_tells_a_missing_word_from_a_clean_run(hakspring, kipan):
    assert run_tool(hakspring, kipan).returncode == 0
    write_source(hakspring, "data/curated/加詞-四.json", [["規劃", "gúi vag"]])
    assert run_tool(hakspring, kipan).returncode == 1


def test_csv_and_binaries_out_of_step_is_exit_2(hakspring, kipan):
    write_version(kipan, 2)
    done = run_tool(hakspring, kipan)
    assert (done.returncode, done.stdout) == (2, "")
    assert "rebuild first" in done.stderr


@pytest.mark.parametrize(
    "pattern",
    ["data/cert/*", "data/gip/*", "data/curated/*", "data/loanwords/*", "data/supp/補字典*", "data/supp/教典姓氏.csv"],
)
def test_a_source_without_files_is_exit_2(hakspring, kipan, pattern):
    for path in hakspring.glob(pattern):
        path.unlink()
    assert run_tool(hakspring, kipan).returncode == 2


@pytest.mark.parametrize(("status", "passes"), [(0, True), (1, True), (2, False)])
def test_the_workflow_stops_when_the_check_could_not_run(tmp_path, status, passes):
    workflow = yaml.safe_load((ROOT / ".github/workflows/hakspring-watch.yml").read_text(encoding="utf-8"))
    (step,) = [s for s in workflow["jobs"]["rebuild"]["steps"] if s.get("name") == "Coverage and row changes"]
    subprocess.run(["git", "init", "-q", str(tmp_path)], check=True)
    (tmp_path / "tools/hakfa").mkdir(parents=True)
    (tmp_path / "tools/hakfa/coverage.py").write_text(f"raise SystemExit({status})\n", encoding="utf-8")
    env = {**os.environ, "RUNNER_TEMP": str(tmp_path), "GITHUB_STEP_SUMMARY": str(tmp_path / "summary.md")}
    done = subprocess.run(["bash", "-e", "-c", step["run"]], cwd=tmp_path, env=env, capture_output=True)
    assert (done.returncode == 0) is passes


def test_every_exception_names_a_known_reason():
    exceptions = json.loads(coverage.EXCEPTIONS.read_text(encoding="utf-8"))
    assert {entry["reason"] for entry in exceptions["words"]} <= set(exceptions["reasons"])
    assert {"empty", "pattern"} <= set(exceptions["reasons"])
