#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Build the small Taigi dictionary the desktop tests type against.

The upstream desktop, macOS and Linux tests type Taigi words (`taigi` → 台語)
to pin the behaviour of the key path. Kipan ships a Hakfa dictionary, which
holds none of those words, so the tests load this fixture instead: every
upstream dictionary row whose syllables all appear in `SYLLABLES`, built by the
unchanged upstream pipeline. Nothing here is shipped, and nothing under
`assets/dictionaries/` is read or written.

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

# Upstream commit whose `assets/dictionaries/` the desktop tests were written for.
UPSTREAM_COMMIT = "a5016bf0d"
# Toneless TL syllables the tests type. Add one when a test types a new word.
SYLLABLES = frozenset("tai gi gua ka ga pa bun ho hoo ti tsiah png kat i a e si u".split())

REPO_ROOT = Path(__file__).resolve().parents[2]
FIXTURE_DIR = REPO_ROOT / "desktop" / "fixtures" / "taigi-dictionaries"
ARTIFACTS = ("dictionary.bin", "dictionary.fst", "association.bin", "syllables.fst")
BUILD_STEPS = (
    "create_dictionary_bin",
    "create_fst",
    "create_syllables_fst",
    "create_association_bin",
)


def export_upstream_dictionary(destination: Path) -> None:
    """Unpack upstream's `dictionary/` tree at the fork point."""
    archive = subprocess.run(
        ["git", "archive", UPSTREAM_COMMIT, "dictionary"],
        cwd=REPO_ROOT,
        check=True,
        capture_output=True,
    ).stdout
    with tarfile.open(fileobj=io.BytesIO(archive)) as tar:
        tar.extractall(destination, filter="data")
    # The FST steps run the engine's `fst-builder` and the converter submodule.
    for sibling in ("engine", "taigi-converter"):
        (destination / sibling).symlink_to(REPO_ROOT / sibling)


def is_covered(reading: str) -> bool:
    """Whether every syllable of a TL reading, tone marks removed, is in `SYLLABLES`."""
    toneless = "".join(
        character
        for character in unicodedata.normalize("NFD", reading.lower())
        if not unicodedata.combining(character)
    )
    syllables = [part for part in re.split(r"[-\s]+", toneless) if part]
    return bool(syllables) and all(part in SYLLABLES for part in syllables)


def filter_dictionary(path: Path) -> set[tuple[str, str]]:
    """Keep the covered rows; answer their (hanji, tl) word keys."""
    with path.open(encoding="utf-8", newline="") as file:
        reader = csv.DictReader(file)
        columns = reader.fieldnames
        rows = [row for row in reader if is_covered(row["tl"])]
    with path.open("w", encoding="utf-8", newline="") as file:
        writer = csv.DictWriter(file, columns, lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)
    return {(row["hanzi"], row["tl"]) for row in rows}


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
        words = filter_dictionary(output / "dictionary.csv")
        shared = dictionary / "shared" / "data"
        filter_counts(shared / "word_unigrams.tsv", words, ("",))
        filter_counts(shared / "word_bigrams.tsv", words, ("prev_", "next_"))
        for step in BUILD_STEPS:
            subprocess.run([sys.executable, "-m", f"build.{step}"], cwd=dictionary, check=True)
        FIXTURE_DIR.mkdir(parents=True, exist_ok=True)
        for name in ARTIFACTS:
            (FIXTURE_DIR / name).write_bytes((output / name).read_bytes())
    print(f"{len(words)} words → {FIXTURE_DIR.relative_to(REPO_ROOT)}")


if __name__ == "__main__":
    main()
