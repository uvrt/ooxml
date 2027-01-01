"""The open fonts the ooxml packages draw slides with.

This distribution carries no code beyond this module -- it is font *data*.  ooxml-core
depends on it and finds :data:`FILES_DIR` when it is imported (``importlib.resources``):
a deck's slides are drawn with these files and no system font, so the same deck gives the
same pixels on every machine.  ooxml-common finds it by name
(:func:`ooxml_common.fonts.bundle_dir`) without importing it.

===============  ============================================  ==============
Family           Stands in for                                 Licence
===============  ============================================  ==============
Carlito          Calibri, Calibri Light                        SIL OFL 1.1
Caladea          Cambria (approximately -- 4.5% narrow)        SIL OFL 1.1
Arimo            Arial, Helvetica                              SIL OFL 1.1
Tinos            Times New Roman                               SIL OFL 1.1
Cousine          Courier New                                   SIL OFL 1.1
Noto Sans JP     MS Gothic, Meiryo, Yu Gothic, MS Mincho, ...  SIL OFL 1.1
Lato             itself                                        SIL OFL 1.1
Raleway          itself                                        SIL OFL 1.1
Open Sans        itself (static Light, Regular, SemiBold and   SIL OFL 1.1
                 Bold, with italics: googlefonts/opensans
                 3.003)
Noto Sans        Wingdings, Webdings, Symbol: their pictures,  SIL OFL 1.1
Symbols 2        drawn as the Unicode characters they stand
                 for, when the face itself is absent
Noto Sans Math   no face: draws the arrows and maths signs     SIL OFL 1.1
                 none of the others has
===============  ============================================  ==============

Every file is redistributed byte-for-byte as published on Google Fonts (Open Sans's static
faces as published by its upstream, googlefonts/opensans, which Google Fonts builds from) --
none has been subsetted, renamed or otherwise modified -- so the Reserved Font Name clauses that
Carlito, Lato, Raleway and Noto Sans JP carry are satisfied.  Noto Sans Symbols 2 (Google
Fonts' ``ofl/notosanssymbols2``) is there because a symbol face is never on a server: a
slide draws a Wingdings bullet it cannot draw as itself as the character it stands for
(``q`` as U+2751), and needs a face that has those characters.  The full licence text for
each family is in ``licenses/`` next to the fonts, as the OFL requires.

On Debian the same faces are ``fonts-crosextra-carlito``, ``fonts-crosextra-caladea``,
``fonts-croscore``, ``fonts-noto-cjk``, ``fonts-lato``, ``fonts-raleway`` and
``fonts-open-sans``.  Those work
when pointed at with ``--font-dir``, but they are whatever version the distribution
shipped; only this distribution pins the exact files, and only pinned files give
byte-identical PNGs across machines.
"""

from __future__ import annotations

from pathlib import Path

__all__ = ["FALLBACK_FAMILIES", "FAMILIES", "FILES_DIR", "LICENSE_DIR", "__version__"]

__version__ = "0.1.3"

#: The font files' directory: what the rasteriser is handed.
FILES_DIR = Path(__file__).resolve().parent / "files"

#: Full SIL OFL 1.1 text for every family above, one file each.
LICENSE_DIR = Path(__file__).resolve().parent / "licenses"

#: Families supplied here, spelled as the fonts name themselves.  Kept in step with
#: :data:`ooxml_common.fonts.BUNDLED_FAMILIES` by ooxml-common's tests/test_fonts.py.
FAMILIES = frozenset(
    {"Arimo", "Caladea", "Carlito", "Cousine", "Lato", "Noto Sans JP", "Open Sans", "Raleway", "Tinos"}
)

#: Faces shipped only to draw characters no deck names them for: the Unicode equivalents
#: of a symbol face's glyphs (``ooxml_common.text.symbol_fonts.FALLBACK_FAMILIES``), and the
#: arrows and maths signs no other file here has (Noto Sans Math, asked last).  Not
#: in :data:`FAMILIES`, which are the faces a deck can ask for and be measured in.
FALLBACK_FAMILIES = frozenset({"Noto Sans Math", "Noto Sans Symbols 2"})
