"""Tests for build_hakfa_gloss_db.py. Every cell below is copied from the HakSpring source data."""

import re
import sqlite3
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_hakfa_gloss_db as gloss  # noqa: E402

FIXTURE = Path(__file__).resolve().parents[1] / "dictionary/tests/fixtures/gloss-fixture.sql"


def pairs(function, word, reading, lect="四"):
    result = function(word, gloss.normalize_reading_cell(reading, lect))
    return [p[1:] if p[0] == "" else p for p in result.pairs] if isinstance(result, gloss.Collector) else result


class PairCellTest(unittest.TestCase):
    def check(self, word, reading, expected):
        self.assertEqual(gloss.pair_cell(word, gloss.normalize_reading_cell(reading, "四")), expected)

    def test_other_word_in_parentheses(self):
        self.check("發子（病子）", "bòd zìi (piang zìi)", [("發子", "bòd zìi"), ("病子", "piang zìi")])
        self.check("右片（右手片、右手析）", "iu pièn (iu sù pièn、iu sù sàg)",
                   [("右片", "iu pièn"), ("右手片", "iu sù pièn"), ("右手析", "iu sù sàg")])
        self.check("上擺（上到、上回）", "shòng bâi (shòng dò / shòng fǔi)",
                   [("上擺", "shòng bâi"), ("上到", "shòng dò"), ("上回", "shòng fǔi")])

    def test_slash_swaps_a_syllable_or_the_word(self):
        self.check("開始", "kói cìi/sìi", [("開始", "kói cìi"), ("開始", "kói sìi")])
        self.check("溜走", "più zêu/liù zêu", [("溜走", "più zêu"), ("溜走", "liù zêu")])
        self.check("增添（加添）", "zen/zén tiám (gá tiám)",
                   [("增添", "zen tiám"), ("增添", "zén tiám"), ("加添", "gá tiám")])
        self.check("連連續續", "lien lien sǎ/siùg sǎ/siùg",
                   [("連連續續", "lien lien sǎ sǎ"), ("連連續續", "lien lien siùg siùg")])

    def test_parentheses_without_another_word_are_another_reading(self):
        self.check("食飯", "shed(shid) pón", [("食飯", "shed pón"), ("食飯", "shid pón")])
        self.check("牙膏", "nga gǎu(nga gǒ)", [("牙膏", "nga gǎu"), ("牙膏", "nga gǒ")])
        self.check("血流血濯", "fièd(hièd) liu fièd(hièd) chog",
                   [("血流血濯", "fièd liu fièd chog"), ("血流血濯", "hièd liu hièd chog")])

    def test_number_word_is_not_another_word(self):
        self.check("八（8）", "bàd", [("八", "bàd")])

    def test_one_reading_for_two_spellings(self):
        self.check("乳（奶）", "nen", [("乳", "nen"), ("奶", "nen")])

    def test_unclear_cell_keeps_only_what_is_certain(self):
        with self.assertRaises(gloss.PartlyPaired) as caught:
            gloss.pair_cell("甲乙（丙、丁戊、己）", "ab ga (ab)")
        self.assertEqual(caught.exception.pairs, [("甲乙", "ab ga")])


class RegionalBlockTest(unittest.TestCase):
    def sixian(self, word, reading):
        return pairs(gloss.cert_sixian_pairs, word, reading)

    def raoping(self, word, reading):
        return pairs(gloss.cert_raoping_pairs, word, reading, "平")

    def test_egg_and_its_meinong_word(self):
        self.assertEqual(self.sixian("卵【（春）】", "lòn【(nòn)】【(cún)】"),
                         [("四", "", "卵", "lòn"), ("南", "美濃", "卵", "nòn"), ("南", "美濃", "春", "cún")])

    def test_southern_block(self):
        self.assertEqual(self.sixian("發狂【發青瞑】", "bòd kǒng【bòd qiáng miáng】"),
                         [("四", "", "發狂", "bòd kǒng"), ("南", "", "發青瞑", "bòd qiáng miáng")])
        self.assertEqual(self.sixian("康健（健康）", "kóng kien (kien kóng)【kóng kian】【kian kóng】"),
                         [("四", "", "康健", "kóng kien"), ("四", "", "健康", "kien kóng"),
                          ("南", "", "康健", "kóng kian"), ("南", "", "健康", "kian kóng")])
        # The block is 最尾, not the headword 盡尾.
        self.assertIn(("南", "", "最尾", "zùi mí"),
                      self.sixian("盡尾（第一尾、最尾）", "qin mí (tid mí、zui mí)【zùi mí】"))

    def test_synonym_and_meinong_inside_a_southern_block(self):
        self.assertEqual(self.sixian("佢兜人（佢兜儕）【佢等】", "gǐ déu ngǐn (gǐ déu sǎ)【ǐ dén (ǐ nén)】")[2:],
                         [("南", "", "佢等", "ǐ dén"), ("南", "美濃", "佢等", "ǐ nén")])

    def test_raoping_places(self):
        self.assertEqual(self.raoping("藥仔【藥／藥仔】", "rhiog èr【rhiog/iog ê】"),
                         [("平", "", "藥仔", "rhiog èr"), ("平", "卓蘭", "藥", "rhiog"), ("平", "桃園", "藥仔", "iog ê")])
        self.assertEqual(self.raoping("雲", "vin (rhiun)【rhiùn/iùn】"),
                         [("平", "", "雲", "vin"), ("平", "", "雲", "rhiun"),
                          ("平", "卓蘭", "雲", "rhiùn"), ("平", "桃園", "雲", "iùn")])


class MoeReadingTest(unittest.TestCase):
    def read(self, word, reading, lect="四"):
        reading = gloss.NOTE_RE.sub(lambda m: f" {m.group(1)}", reading)
        return [p[1:] for p in gloss.gip_pairs(word, gloss.normalize_reading_cell(reading, lect)).pairs]

    def test_notes_introduce_readings(self):
        self.assertEqual(self.read("墳堂", "文fǔn tǒng 白pǔn tǒng"),
                         [("", "墳堂", "fǔn tǒng"), ("", "墳堂", "pǔn tǒng")])
        self.assertEqual(self.read("前世", "白qiěn se 文1.qiěn sii"),
                         [("", "前世", "qiěn se"), ("", "前世", "qiěn sii")])
        self.assertEqual(self.read("白果", "ped gò / pag gò", "南"), [("", "白果", "ped gò"), ("", "白果", "pag gò")])

    def test_fused_and_sandhi_forms_are_labelled(self):
        self.assertEqual(self.read("來去", "lǒi hi 合音lí"), [("", "來去", "lǒi hi"), ("合音", "來去", "lí")])
        self.assertEqual(self.read("上滿", "shòng mān 小稱變調讀本調為shòng mān ， shòng mán", "大"),
                         [("", "上滿", "shòng mān"), ("", "上滿", "shòng mān"), ("小稱變調", "上滿", "shòng mán")])

    def test_glued_tone_numbers_become_marks(self):
        self.assertEqual(self.read("衫櫥仔", "sám cu11e31"), [("", "衫櫥仔", "sám cǔ è")])
        self.assertEqual(self.read("烏黔烏黔", "特vu33him113 vū hǐm", "大"), [("", "烏黔烏黔", "vū hǐm vū hǐm")])

    def test_unreadable_tone_number_is_reported_not_guessed(self):
        result = gloss.gip_pairs("大細", gloss.normalize_reading_cell("tai553 se553", "大"))
        self.assertEqual(result.pairs, [])
        self.assertEqual(len(result.problems), 1)

    def test_fragment_beside_a_whole_reading_is_dropped(self):
        self.assertEqual(self.read("排子骨", "pè zû gúd 又讀pè zî 又讀zîi gúd", "安"), [("", "排子骨", "pè zû gúd")])

    def test_places(self):
        result = gloss.place_pairs("茶色", "卓蘭|ca53 sed2　平鎮|ca53 sed2", "平")
        self.assertEqual([p[1:] for p in result.pairs], [("卓蘭", "茶色", "cà sèd"), ("平鎮", "茶色", "cà sèd")])


class GlossTest(unittest.TestCase):
    def test_first_sentence(self):
        self.assertEqual(gloss.short_gloss("1. 發瘋。因神經錯亂而失常。\n2. （貶）嘲諷人言行不正常。"), "發瘋")

    def test_headword_definition_comes_before_a_listed_word(self):
        builder = gloss.GlossBuilder.__new__(gloss.GlossBuilder)
        builder.entries, builder.full_gloss = {}, False
        builder.names = {key: (lect_id, name) for lect_id, name, key in gloss.LECT_ROSTER}
        builder.add("南", [("美濃", "春", "cún")], "蛋", set(), "認證-115四基", "卵")
        builder.add("南", [("", "春", "cún")], "四個季節裡的第一個。", set(), "教典", "春")
        (row,) = builder.rows()
        self.assertEqual(row[4], "四個季節裡的第一個")
        self.assertEqual(row[7], "", "a reading given without a place is not limited to that place")


class DatabaseTest(unittest.TestCase):
    def test_fixture_has_the_schema_the_builder_writes(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "gloss.db"
            gloss.write_database(path, [], "2026120401")
            fixture = sqlite3.connect(":memory:")
            fixture.executescript(FIXTURE.read_text(encoding="utf-8"))
            query = "SELECT name, sql FROM sqlite_master WHERE sql NOT NULL ORDER BY name"
            self.assertEqual(sqlite3.connect(path).execute(query).fetchall(), fixture.execute(query).fetchall())
            readings = [r for (r,) in fixture.execute("SELECT reading FROM entries")]
            self.assertTrue(readings)
            self.assertFalse([r for r in readings if re.search(r"[\d|]", r)])


if __name__ == "__main__":
    unittest.main()
