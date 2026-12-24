#!/usr/bin/env python3
"""Refuse to package a pocket dictionary and a typing dictionary built from different HakSpring data.

    python3 tools/check_hakfa_gloss_version.py [--dictionaries DIR]

`gloss.db` records the HakSpring data version it was built from (`meta` table, written by
`build_hakfa_gloss_db.py`); the typing dictionary records its own in `data_version.json` (written by
`extract_and_build.js`). `gloss.db` is not tracked in git, so a leftover file from before a data
update looks fine until someone compares the two. Run by `macos/scripts/bundle-app.sh` and by the
Android Gradle packaging tasks.
"""

import argparse
import json
import sqlite3
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DICTIONARIES = REPO_ROOT / "assets" / "dictionaries"
VERSION_KEY = "hakspring_data_version"


class VersionProblem(Exception):
    """What is wrong, and how to put it right."""


def typing_version(path: Path) -> str:
    try:
        version = json.loads(path.read_text(encoding="utf-8")).get(VERSION_KEY)
    except (OSError, ValueError) as error:
        raise VersionProblem(f"cannot read the typing dictionary's version from {path}: {error}") from error
    if not version:
        raise VersionProblem(f"{path} has no {VERSION_KEY}. Rebuild the typing dictionary: bash dictionary/build_hakfa.sh --deploy")
    return str(version)


def gloss_version(path: Path) -> str:
    if not path.is_file() or path.stat().st_size == 0:
        raise VersionProblem(f"{path} is missing or empty. Build it: make gloss-db")
    conn = sqlite3.connect(f"{path.resolve().as_uri()}?mode=ro", uri=True)
    try:
        row = conn.execute("SELECT value FROM meta WHERE key = ?", (VERSION_KEY,)).fetchone()
    except sqlite3.DatabaseError:
        row = None  # built before the version was recorded, or not a database
    finally:
        conn.close()
    if not row or not row[0]:
        raise VersionProblem(f"{path} does not say which HakSpring data it was built from. Rebuild it: make gloss-db")
    return row[0]


def check(dictionaries: Path) -> str:
    """The shared version; raises VersionProblem when there is none."""
    typing = typing_version(dictionaries / "data_version.json")
    gloss = gloss_version(dictionaries / "gloss.db")
    if gloss != typing:
        raise VersionProblem(
            f"the two dictionaries come from different HakSpring data:\n"
            f"  typing dictionary (data_version.json)  {typing}\n"
            f"  pocket dictionary (gloss.db)           {gloss}\n"
            f"Rebuild gloss.db from HakSpring data {typing}:\n"
            f"  1. find the commit, in the HakSpring checkout:\n"
            f"       git log --oneline -S'{typing}' -- data/data_version.json   (the oldest line)\n"
            f"  2. check that commit out in a worktree, then here:\n"
            f"       HAKSPRING_ROOT=<worktree> make gloss-db\n"
            f"Or, to move the typing dictionary to {gloss} instead (it is committed, so in its own PR):\n"
            f"       HAKSPRING_ROOT=<HakSpring at {gloss}> bash dictionary/build_hakfa.sh")
    return typing


def main(argv=None):
    parser = argparse.ArgumentParser(description="Compare the data versions of gloss.db and the typing dictionary")
    parser.add_argument("--dictionaries", type=Path, default=DICTIONARIES)
    args = parser.parse_args(argv)
    try:
        version = check(args.dictionaries)
    except VersionProblem as problem:
        print(f"error: {problem}", file=sys.stderr)
        return 1
    print(f"✓ gloss.db and the typing dictionary both come from HakSpring data {version}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
