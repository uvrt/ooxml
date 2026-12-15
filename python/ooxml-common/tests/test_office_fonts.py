"""The legacy ``kern`` table reader of the font tables (:mod:`ooxml_common.fonts.office`).

Which folders Word searches is ooxml-fonts' now (crates/ooxml-fonts/src/machine.rs and its
tests; python/ooxml-core/tests/test_font_folders.py).
"""

from __future__ import annotations

import struct

from ooxml_common.fonts import office


# -- Reading a face ---------------------------------------------------------------------


def _kern_table(pairs: dict[tuple[int, int], int]) -> bytes:
    """A legacy ``kern`` table, version 0, one horizontal format 0 subtable."""
    body = b"".join(struct.pack(">HHh", left, right, value) for (left, right), value in sorted(pairs.items()))
    count = len(pairs)
    subtable = struct.pack(">HHHHHHH", 0, 14 + len(body), 0x0001, count, 0, 0, 0) + body
    return struct.pack(">HH", 0, 1) + subtable


def test_the_legacy_table_is_read_first_subtable_first():
    table = _kern_table({(36, 57): -80, (55, 82): -40})
    assert office.read_legacy_kern(table) == {(36, 57): -80, (55, 82): -40}
    second = struct.pack(">HHHHHHH", 0, 20, 0x0001, 1, 0, 0, 0) + struct.pack(">HHh", 36, 57, -10)
    two = struct.pack(">HH", 0, 2) + table[4:] + second
    assert office.read_legacy_kern(two)[(36, 57)] == -80
    assert office.read_legacy_kern(b"") == {}


# -- Advance tables with their kern pairs ------------------------------------------------
