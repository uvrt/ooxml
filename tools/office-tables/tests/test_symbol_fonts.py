"""Symbol-face text drawn as the Unicode it stands for (``text/symbol_fonts.py``).

The expected characters are what PowerPoint 16 drew for the same codes, compared by eye
on its export of pptx2svg's ``tools/make_symbol_probe.py``: the bullets and marks of the
Office bullet libraries in each face, written as the code and as its private-use alias.
"""

from __future__ import annotations

import sys
import unicodedata
from pathlib import Path


from ooxml_common.text.symbol_maps import MAPS

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "tools"))
from derive_symbol_maps import proposal_entries  # noqa: E402

#: (face, code, the character drawn for PowerPoint's glyph).
DRAWN = [
    ("wingdings", 0x71, "❑"),  # q: the shadowed box bullet
    ("wingdings", 0x6C, "●"),  # l: the round bullet
    ("wingdings", 0x6E, "■"),  # n: the square bullet
    ("wingdings", 0xA7, "▪"),  # §: the small square bullet
    ("wingdings", 0xD8, "➢"),  # Ø: the arrowhead bullet
    ("wingdings", 0xFC, "✓"),  # ü: a light check, as PowerPoint draws it
    ("wingdings", 0xFE, "☑"),  # þ: the checked box
    ("wingdings", 0x76, "❖"),  # v: the four-diamond bullet
    ("symbol", 0xB7, "•"),  # ·: the bullet
    ("wingdings 2", 0x50, "\U0001f5f8"),  # P: LIGHT CHECK MARK
    ("wingdings 3", 0x7D, "\U0001f782"),  # }: the right-pointing triangle
    ("webdings", 0x34, "⏵"),  # 4: the play triangle
]


def test_every_face_is_covered_and_every_value_is_a_named_character():
    for face, table in MAPS.items():
        assert len(table) >= 150, face
        for code, point in table.items():
            assert 0x20 <= code <= 0xFF
            assert unicodedata.name(chr(point), ""), (face, hex(code))


def test_the_proposal_reader_takes_an_entry_over_several_lines():
    lines = [
        "1252 ", "2713", "✓", "CHECK MARK", "= heavy check", "",
        "3125 ", "1F782", "BLACK RIGHT-POINTING ISOCELES", "RIGHT TRIANGLE", "",
        "1129 ", "2780", "➀", "DINGBAT CIRCLED SANS-", "SERIF DIGIT ONE",
    ]
    assert proposal_entries(lines) == {
        "1252": (["2713"], "CHECK MARK"),
        "3125": (["1F782"], "BLACK RIGHT-POINTING ISOCELES RIGHT TRIANGLE"),
        "1129": (["2780"], "DINGBAT CIRCLED SANS-SERIF DIGIT ONE"),
    }
