"""Which kern pairs a line is laid out with: the OpenType feature, or the legacy table.

The measurements are :mod:`office_tables.text.kerning`'s: PowerPoint charges a static
face's legacy ``kern`` table and a variable face's ``GPOS``; Word, where a run kerns, the
legacy table alone.  The tables carry both; a :class:`KerningSource` picks.
"""

from __future__ import annotations

import pytest

from office_tables.text.kerning import KernPairs
from office_tables.text.metrics import METRICS


@pytest.mark.parametrize("key", ["Aptos", "Aptos Display", "Cambria"])
def test_an_office_face_s_legacy_table_is_a_subset_of_its_feature(key):
    """Where the entry is the Office face itself, every legacy pair is a ``GPOS`` pair of
    the same value (Aptos: 4,185 of 20,290) -- the subset relation the module docstring
    states, and why the two applications draw a pair both hold identically."""
    metrics = METRICS[key]
    legacy, feature = metrics.legacy_kerning, metrics.kerning
    for bold in (False, True):
        left = legacy.bold_left if bold and legacy.bold_left else legacy.left
        right = legacy.bold_right if bold and legacy.bold_right else legacy.right
        checked = 0
        for first in "".join(left):
            for second in "".join(right):
                value = legacy.adjustment(first, second, bold)
                if value:
                    assert feature.adjustment(first, second, bold) == value, (first, second)
                    checked += 1
        assert checked > 1000


def test_kern_pairs_built_at_run_time():
    pairs = KernPairs({"AV": -80, "To": -40}, {"AV": -60})
    assert pairs.adjustment("A", "V") == -80 and pairs.adjustment("A", "V", True) == -60
    # A bold table, where there is one, answers for bold whole, as KernTable's does.
    assert pairs.adjustment("T", "o", True) == 0 and pairs.adjustment("T", "o") == -40
    assert KernPairs({"To": -40}).adjustment("T", "o", True) == -40
    assert pairs.adjustment("V", "A") == 0


