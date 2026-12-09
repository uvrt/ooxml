"""OOXML unit system (ECMA-376 §20.1.2.1).

PPTX internal coordinates are EMU (English Metric Units).  A 16:9 slide is
9,144,000 x 5,143,500 EMU = 960 x 540 px at 96 DPI.

The TypeScript original uses branded types (``Emu``, ``Pt``, ``HundredthPt``) to keep
unit systems apart at compile time.  Python has no zero-cost equivalent, so the units
are documented in the names of the conversion helpers instead: anything called
``*_emu`` is EMU, ``*_pt`` is points, ``*_px`` is CSS pixels at 96 DPI.
"""

from __future__ import annotations

#: 1 pt = 12,700 EMU
EMU_PER_POINT = 12700
PX_PER_PT = 96 / 72


