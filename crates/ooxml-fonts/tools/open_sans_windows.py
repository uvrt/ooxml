#!/usr/bin/env python3
"""Writes ``data/open-sans-windows.tsv``: what Open Sans 1.10, the version Windows and Office's
cloud fonts have, says otherwise than the 3.003 files the font package ships (decision
open-sans-windows-2027-01-02): advances and ``kern`` pairs, integers alone.

The 1.10 files are not in this repository. Fetch ``apache/opensans`` of google/fonts at
:data:`COMMIT` into a folder of its own, then

    python -I crates/ooxml-fonts/tools/open_sans_windows.py FOLDER          # write
    python -I crates/ooxml-fonts/tools/open_sans_windows.py FOLDER --check  # compare

A file that is not the one named in :data:`FILES` is refused. Needs fontTools."""

from __future__ import annotations

import hashlib
import sys
from pathlib import Path

from fontTools.ttLib import TTFont

ROOT = Path(__file__).resolve().parents[3]
SHIPPED = ROOT / "python/ooxml-fonts/src/ooxml_fonts/files"
TARGET = ROOT / "crates/ooxml-fonts/data/open-sans-windows.tsv"
COMMIT = "90abd17b4f97671435798b6147b698aa9087612f"
#: The package's file -> the 1.10 file of the same cut and its SHA-256.
FILES = {
    "OpenSans-Light.ttf": ("OpenSans-Light.ttf", "cf5f5184c1441a1660aa52526328e9d5c2793e77b6d8d3a3ad654bdb07ab8424"),
    "OpenSans-LightItalic.ttf": (
        "OpenSans-LightItalic.ttf", "4482d18b30c4534b5481d594b7c0bc7a9913a7c4c261985e452010a89ab755fc"),
    "OpenSans-Regular.ttf": (
        "OpenSans-Regular.ttf", "e64e508b2aa2880f907e470c4550980ec4c0694d103a43f36150ac3f93189bee"),
    "OpenSans-Italic.ttf": ("OpenSans-Italic.ttf", "a54dc8488f8193bf30c3820cf6f261f911f9d328d699e1a1b8042641554cec70"),
    "OpenSans-SemiBold.ttf": (
        "OpenSans-Semibold.ttf", "aa3b0ef53db12e3d45094030cac0e69d384e44cc5978643dd4390041cad546e2"),
    "OpenSans-SemiBoldItalic.ttf": (
        "OpenSans-SemiboldItalic.ttf", "30536248e59274548d51245662f9deec7fb52946faba33aade28c41473bdd39b"),
    "OpenSans-Bold.ttf": ("OpenSans-Bold.ttf", "5894a3649b213cf5b2d673b6e7a871815fd1d120fa68a463592f27db14eae323"),
    "OpenSans-BoldItalic.ttf": (
        "OpenSans-BoldItalic.ttf", "3ca680f2444cc9e50447d057c006464566e92f2e77b0b6e26491e5bd757ed4e7"),
}
HEADER = f"""\
# What Open Sans 1.10 says otherwise than the 3.003 files of the font package, which slides are set by (decision
# open-sans-windows-2027-01-02): integers read from its eight static files, no outline and no font file. Written by
# tools/open_sans_windows.py. Source: https://github.com/google/fonts apache/opensans at commit
# {COMMIT}, name table "Version 1.10", head.fontRevision 1.100, Copyright 2010-2011 Google
# Corporation, Apache License 2.0. Office's cloud font (fontRevision 1.101) has the same hmtx and kern tables, byte for byte.
# `file`: the package's file, its SHA-256, the SHA-256 of the 1.10 file of that cut, units per em (of both).
# `widths`: the package's file, then hexadecimal code point:advance where the two differ.
# `kern-left`, `kern-right`, `kern-cells`: the pairs, the same in every cut, as classes and left:right:units
# (data/windows-pairs.tsv has the form). A character only 3.003 has keeps its own advance and has no pair.
"""


def read(path: Path, sha256: str | None = None) -> TTFont:
    if sha256 is not None and hashlib.sha256(path.read_bytes()).hexdigest() != sha256:
        raise SystemExit(f"{path} is not the 1.10 file this table is read from")
    return TTFont(path)


def advances(font: TTFont) -> dict[int, int]:
    return {point: font["hmtx"][glyph][0] for point, glyph in font.getBestCmap().items()}


def pairs(font: TTFont) -> dict[int, dict[int, int]]:
    """Left code point -> right code point -> units. No kerned glyph of these files serves two characters."""
    served: dict[str, int] = {}
    kern = font["kern"].kernTables[0].kernTable
    kerned = {glyph for pair, value in kern.items() if value for glyph in pair}
    for point, glyph in font.getBestCmap().items():
        if glyph in kerned and served.setdefault(glyph, point) != point:
            raise SystemExit(f"{glyph} serves two characters: read_unkerned's rule is wanted here")
    out: dict[int, dict[int, int]] = {}
    for (left, right), value in kern.items():
        if value and left in served and right in served:
            out.setdefault(served[left], {})[served[right]] = value
    return out


def grouped(rows: dict[int, dict[int, int]]) -> list[tuple[list[int], dict[int, int]]]:
    """Those of ``rows`` that say the same, together."""
    found: dict[tuple[tuple[int, int], ...], list[int]] = {}
    for point in sorted(rows):
        found.setdefault(tuple(sorted(rows[point].items())), []).append(point)
    return [(points, dict(row)) for row, points in found.items()]


def kern_rows(rows: dict[int, dict[int, int]]) -> list[str]:
    lefts = grouped(rows)
    columns: dict[int, dict[int, int]] = {}
    for number, (_, row) in enumerate(lefts, 1):
        for right, value in row.items():
            columns.setdefault(right, {})[number] = value
    rights = grouped(columns)
    cells = sorted((left, right, value) for right, (_, column) in enumerate(rights, 1) for left, value in column.items())
    classes = [["\t".join(",".join(f"{point:x}" for point in points) for points, _ in side)] for side in (lefts, rights)]
    return ["\t".join(["kern-left", *classes[0]]), "\t".join(["kern-right", *classes[1]]),
            "\t".join(["kern-cells", " ".join(f"{left}:{right}:{value}" for left, right, value in cells)])]


def table(folder: Path) -> str:
    lines, kerned = [], []
    for name, (older, sha256) in FILES.items():
        ours, theirs = read(SHIPPED / name), read(folder / older, sha256)
        em = theirs["head"].unitsPerEm
        if ours["head"].unitsPerEm != em:
            raise SystemExit(f"{name}: another em")
        digest = hashlib.sha256((SHIPPED / name).read_bytes()).hexdigest()
        own, other = advances(ours), advances(theirs)
        if missing := other.keys() - own.keys():
            raise SystemExit(f"{name} lacks {sorted(missing)}")
        widths = " ".join(f"{point:x}:{width}" for point, width in sorted(other.items()) if own[point] != width)
        lines += [f"file\t{name}\t{digest}\t{sha256}\t{em}", f"widths\t{name}\t{widths}"]
        kerned.append(kern_rows(pairs(theirs)))
    if any(rows != kerned[0] for rows in kerned):
        raise SystemExit("the cuts kern otherwise")
    return HEADER + "\n".join(lines + kerned[0]) + "\n"


def main() -> int:
    text = table(Path(sys.argv[1]))
    if "--check" in sys.argv[2:]:
        return 0 if TARGET.read_text(encoding="utf-8") == text else 1
    TARGET.write_text(text, encoding="utf-8", newline="\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
