#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Build the small Taigi dictionary the upstream tests type against.

The upstream engine, desktop, macOS and Linux tests and the end-to-end scenarios
type Taigi words (`taigi` → 台語) to pin the behaviour of the key path. Kipan
ships a Hakfa dictionary, which holds none of those words, so the tests load this
fixture instead: every upstream dictionary row whose syllables are all covered
(see `SYLLABLES`), built by the unchanged upstream pipeline. Nothing here is
shipped, and nothing under `assets/dictionaries/` is read or written.

`syllables.fst` is upstream's whole inventory, so a buffer cuts into syllables as
it does over the full dictionary. `one_syllable_words.csv` lists the fixture's
one-syllable words as typed in each input mode, for the cross-mode parity test.

The source is upstream's own merged CSV and corpus counts at the fork point, so
the output is byte-reproducible.

Usage (needs the git history, cargo, node, the taigi-converter
submodule and dictionary/requirements.txt):
  python3 dictionary/tools/build_taigi_fixture.py
"""

import csv
import io
import re
import subprocess
import sys
import tarfile
import tempfile
import unicodedata
from pathlib import Path

# Upstream commit whose `assets/dictionaries/` the tests were written for.
UPSTREAM_COMMIT = "a5016bf0d"
# Toneless TL syllables the tests type or expect. Add one when a test types a new
# word; the shorter syllables it starts with come along by themselves.
SYLLABLES = frozenset(
    """
    tai gi gua ka ga pa bun ho hoo ti tsiah png kat i a e si u
    ah ai bai be bue gin guan gun hinn huan iam inn jit kai kak kau keng khak khi kin kiu kok
    lai lang li lih ling m ma nge pang sai siam siann siau sinn siu tang tek thinn
    thong tioh ting tng tse tsin tsing tsiu tsiunn tsong tsue uan
    """.split()
)

REPO_ROOT = Path(__file__).resolve().parents[2]
FIXTURE_DIR = REPO_ROOT / "desktop" / "fixtures" / "taigi-dictionaries"
ONE_SYLLABLE_WORDS = "one_syllable_words.csv"
ONE_SYLLABLE_COLUMNS = (
    "hanzi",
    "tl",
    "frequency",
    "tl_num",
    "poj_num",
    "tps_num",
    "tps_notone_var",
)
ARTIFACTS = ("dictionary.bin", "dictionary.fst", "association.bin")
# `syllables.fst` is not among them: upstream's own is copied.
SYLLABLE_INVENTORY = "assets/dictionaries/syllables.fst"
BUILD_STEPS = ("create_dictionary_bin", "create_fst", "create_association_bin")


def export_upstream_dictionary(destination: Path) -> None:
    """Unpack upstream's `dictionary/` tree and syllable inventory at the fork point."""
    archive = subprocess.run(
        ["git", "archive", UPSTREAM_COMMIT, "dictionary", SYLLABLE_INVENTORY],
        cwd=REPO_ROOT,
        check=True,
        capture_output=True,
    ).stdout
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        tar.extractall(destination, filter="data")
    # The FST steps run the engine's `fst-builder` and the converter submodule.
    for sibling in ("engine", "taigi-converter"):
        (destination / sibling).symlink_to(REPO_ROOT / sibling)


def toneless_syllables(reading: str) -> list[str]:
    """The syllables of a TL reading, tone marks removed."""
    toneless = "".join(
        character
        for character in unicodedata.normalize("NFD", reading.lower())
        if not unicodedata.combining(character)
    )
    return [part for part in re.split(r"[-\s]+", toneless) if part]


def covered_syllables(readings: list[list[str]]) -> set[str]:
    """`SYLLABLES` with every dictionary syllable one of them starts with.

    `tsiah` also cuts as `tsia` + `h…`, `tsi` + `ah`: a fixture without the shorter
    syllables would pass a test the full dictionary fails (known-pitfalls.md,
    "Fixture rule").
    """
    inventory = {syllable for syllables in readings for syllable in syllables}
    unknown = SYLLABLES - inventory
    if unknown:
        raise SystemExit(f"not upstream syllables: {sorted(unknown)}")
    prefixes = {syllable[:end] for syllable in SYLLABLES for end in range(1, len(syllable))}
    return SYLLABLES | (prefixes & inventory)


def filter_dictionary(path: Path) -> list[dict[str, str]]:
    """Keep and answer the rows whose every syllable is covered."""
    with path.open(encoding="utf-8", newline="") as file:
        reader = csv.DictReader(file)
        columns = reader.fieldnames
        rows = [(row, toneless_syllables(row["tl"])) for row in reader]
    covered = covered_syllables([syllables for _, syllables in rows])
    kept = [row for row, syllables in rows if syllables and covered.issuperset(syllables)]
    write_rows(path, columns, kept)
    return kept


def write_rows(path: Path, columns, rows: list[dict[str, str]]) -> None:
    with path.open("w", encoding="utf-8", newline="") as file:
        writer = csv.DictWriter(file, columns, extrasaction="ignore", lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def filter_counts(path: Path, words: set[tuple[str, str]], prefixes: tuple[str, ...]) -> None:
    """Keep the corpus rows whose every word is a row of the filtered dictionary."""
    header, *lines = path.read_text(encoding="utf-8").splitlines()
    columns = header.split("\t")
    pairs = [
        (columns.index(f"{prefix}hanji"), columns.index(f"{prefix}tl")) for prefix in prefixes
    ]
    kept = [
        line
        for line in lines
        if all(
            (fields[hanji], fields[tl]) in words
            for fields in [line.split("\t")]
            for hanji, tl in pairs
        )
    ]
    path.write_text("\n".join([header, *kept]) + "\n", encoding="utf-8")


def main() -> None:
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        export_upstream_dictionary(root)
        dictionary = root / "dictionary"
        output = dictionary / "output"
        rows = filter_dictionary(output / "dictionary.csv")
        words = {(row["hanzi"], row["tl"]) for row in rows}
        shared = dictionary / "shared" / "data"
        filter_counts(shared / "word_unigrams.tsv", words, ("",))
        filter_counts(shared / "word_bigrams.tsv", words, ("prev_", "next_"))
        for step in BUILD_STEPS:
            subprocess.run([sys.executable, "-m", f"build.{step}"], cwd=dictionary, check=True)
        FIXTURE_DIR.mkdir(parents=True, exist_ok=True)
        for name in ARTIFACTS:
            (FIXTURE_DIR / name).write_bytes((output / name).read_bytes())
        inventory = root / SYLLABLE_INVENTORY
        (FIXTURE_DIR / inventory.name).write_bytes(inventory.read_bytes())
        write_rows(
            FIXTURE_DIR / ONE_SYLLABLE_WORDS,
            ONE_SYLLABLE_COLUMNS,
            [row for row in rows if len(toneless_syllables(row["tl"])) == 1],
        )
    print(f"{len(words)} words → {FIXTURE_DIR.relative_to(REPO_ROOT)}")


if __name__ == "__main__":
    main()
