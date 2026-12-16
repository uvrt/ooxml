"""The font bundle, and the tables about the machine's own fonts.

:func:`bundle_dir` is where the ``ooxml-fonts`` distribution keeps its files, or ``None``
when it is not installed; :data:`BUNDLED_FAMILIES` names the families it supplies, which
:data:`ooxml_common.text.fontmap.SUBSTITUTIONS` resolves to themselves.

What the bundle contains
------------------------

Office's default faces are proprietary and cannot be redistributed.  Each one is drawn
with an open font built to the same advance widths, so substituting it changes the glyph
outlines but not where anything lands:

==================  ============  ===========================  ==============
Office face         Substitute    Debian package               Licence
==================  ============  ===========================  ==============
Calibri             Carlito       ``fonts-crosextra-carlito``  SIL OFL 1.1
Cambria             Caladea       ``fonts-crosextra-caladea``  SIL OFL 1.1
Arial, Helvetica    Arimo         ``fonts-croscore``           SIL OFL 1.1
Times New Roman     Tinos         ``fonts-croscore``           SIL OFL 1.1
Courier New         Cousine       ``fonts-croscore``           SIL OFL 1.1
Japanese Gothic     Noto Sans JP  ``fonts-noto-cjk``           SIL OFL 1.1
==================  ============  ===========================  ==============

plus Lato, Raleway and Open Sans, which are not substitutes for anything -- a deck that
names Lato wants Lato.  Arimo, Tinos and Cousine are the Chrome OS core fonts; Liberation
Sans/Serif/Mono are derived from them and measure identically (checked character by
character: 0 of 191 differ), so a host with ``fonts-liberation2`` is equally correct.

The right-hand column is also a legal *left*-hand column.  A deck may name Carlito or
Liberation Serif directly -- LibreOffice writes the first, and ``fonts-croscore`` /
``fonts-liberation2`` put both in front of Linux authors -- so every family here, and the
three Liberation aliases, resolves through :data:`ooxml_common.text.fontmap.SUBSTITUTIONS` to
itself.  It did not always: those names fell past the table to a per-character width
guess, which is the same silent-wrong-widths failure this module exists to prevent,
arriving from the other direction.

Aptos, Microsoft's Office default since 2023, has **no** metric-compatible open clone, and
neither, despite the universal claim, does Cambria: Caladea's advance widths run 4.5%
narrow.  See :mod:`ooxml_common.text.fontmap` for what happens to those two.
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

__all__ = ["BUNDLED_FAMILIES", "bundle_dir"]

#: Families the ``ooxml-fonts`` distribution supplies, spelled exactly as the font
#: files name themselves -- that is what a rasteriser matches ``font-family`` against.
BUNDLED_FAMILIES = frozenset(
    {"Arimo", "Caladea", "Carlito", "Cousine", "Lato", "Noto Sans JP", "Open Sans", "Raleway", "Tinos"}
)


def bundle_dir() -> Path | None:
    """Font directory of the ``ooxml-fonts`` distribution, or ``None`` if absent.

    Looked up through :mod:`importlib.util` rather than by importing it, so the core
    library keeps no import-time dependency on the extra: it is data we hand to a
    rasteriser, not code we run.

    A real filesystem path, because resvg and cairo both open files by name.  An install
    that keeps the package zipped (zipimport, some PyInstaller modes) therefore has no
    usable bundle, and this returns ``None`` rather than a path that does not exist.
    """
    spec = importlib.util.find_spec("ooxml_fonts")
    if spec is None or not spec.origin:
        return None
    directory = Path(spec.origin).resolve().parent / "files"
    return directory if directory.is_dir() else None
