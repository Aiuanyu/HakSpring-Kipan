"""A curated word (加詞) is priced as if the corpus had it once more than it does,
so one nobody has written yet still counts as seen; a rare single-character reading stays dear.

Both have a frequency below 10000. Pricing the words like the readings let two common characters
outbid them: `guivag` led with 歸畫, a string no dictionary has, over 規劃.
"""

from __future__ import annotations

import math
import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
PRICING = ROOT / "dictionary/sources/official/hakspring/tkdb_v4.js"
CURATED_FREQ = 5000


def _price(word: str, frequency: int) -> int:
    if shutil.which("node") is None:
        pytest.skip("node is not installed")
    script = f"console.log(require({str(PRICING)!r}).walkerCost({word!r}, {frequency}))"
    done = subprocess.run(["node", "-e", script], capture_output=True, text=True, check=True)
    return int(done.stdout)


def test_curated_word_costs_less_than_its_two_characters():
    # khiin's length terms, as `engine/composing/src/lattice/cost.rs::edge_cost` applies them.
    word = _price("規劃", CURATED_FREQ) / len("guivag") ** 0.2 * 2**0.2
    composed = _price("歸", 45000) / len("gui") ** 0.2 + _price("畫", 45000) / len("vag") ** 0.2
    assert word < composed


def test_rare_single_character_reading_stays_dear():
    # 關 gón must not ride the count of 關 guán.
    assert _price("關", 1400) - _price("規劃", CURATED_FREQ) == pytest.approx(math.log(1000) * 1000, abs=2)


def test_curated_word_keeps_its_corpus_count():
    # 恁多 is in 371 example sentences; without them 恁到 outbids it for `ando`.
    assert _price("恁多", CURATED_FREQ) < _price("規劃", CURATED_FREQ) - 5000
