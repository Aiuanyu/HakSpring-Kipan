"""Tests for check_hakfa_gloss_version.py, on databases written by the real builder."""

import contextlib
import io
import json
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_hakfa_gloss_db as gloss  # noqa: E402
import check_hakfa_gloss_version as checker  # noqa: E402


class VersionTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.db = self.folder / "gloss.db"
        self.typing("2026120401")

    def typing(self, version):
        (self.folder / "data_version.json").write_text(json.dumps({"hakspring_data_version": version}))

    def run_check(self):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = checker.main(["--dictionaries", str(self.folder)])
        return code, out.getvalue() + err.getvalue()

    def test_same_version_passes(self):
        gloss.write_database(self.db, [], "2026120401")
        code, text = self.run_check()
        self.assertEqual(code, 0, text)
        self.assertIn("2026120401", text)

    def test_different_versions_fail_and_say_how_to_rebuild(self):
        gloss.write_database(self.db, [], "2026112117")
        code, text = self.run_check()
        self.assertEqual(code, 1)
        for part in ("2026120401", "2026112117", "make gloss-db", "dictionary/build_hakfa.sh"):
            self.assertIn(part, text)

    def test_a_database_from_before_the_version_was_recorded_fails(self):
        sqlite3.connect(self.db).execute("CREATE TABLE entries (word TEXT)")
        code, text = self.run_check()
        self.assertEqual(code, 1)
        self.assertIn("make gloss-db", text)

    def test_missing_files_fail(self):
        self.assertEqual(self.run_check()[0], 1)
        gloss.write_database(self.db, [], "2026120401")
        (self.folder / "data_version.json").unlink()
        self.assertEqual(self.run_check()[0], 1)

    def test_the_builder_wants_a_versioned_checkout(self):
        with self.assertRaises(SystemExit):
            gloss.read_data_version(self.folder)
        (self.folder / "data").mkdir()
        (self.folder / "data/data_version.json").write_text('{"version": "2026120401"}')
        self.assertEqual(gloss.read_data_version(self.folder), "2026120401")


if __name__ == "__main__":
    unittest.main()
