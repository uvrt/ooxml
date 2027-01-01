#!/usr/bin/env python3
"""Regenerate ``text/metrics.py`` and ``text/kerning.py`` from the fonts we actually ship.

The whole point of the metrics table is that layout is computed from the *same* advance
widths the rasteriser will draw with.  Keeping that true by hand does not work -- the
table this replaces was copied out of pptx-glimpse, and by the time it was checked its
Noto Sans JP column disagreed with the shipped Noto Sans JP for 186 of 191 characters.
So the table is generated, from the exact font files the ``ooxml-fonts``
distribution ships, and a test re-runs this and fails if the checked-in file drifts.

Aptos is the one entry with no font behind it.  Microsoft's new Office default is
proprietary and has no metric-compatible clone, so there is nothing we could ship that
draws it correctly.  Its advance widths are *measured* -- from the copy Office installs
on this machine, cross-checked against PowerPoint's own PDF export (see
``tools/measure_aptos.py``) -- and measurements are facts, not font software: no Aptos
outline, table or file is redistributed.  This is the same footing on which Carlito and
Arimo exist at all.

Two later additions stand on exactly that footing and are worth naming here, because both
are places where "measure with what we draw with" is the *wrong* rule:

* **``line_gap`` is read from the Office face, not from the clone.**  A line gap never
  reaches a glyph -- it moves baselines -- so the number that matters is the one
  PowerPoint paced the deck with.  Three of the four clones agree with their original and
  Tinos does not (87 against ``times.ttf``'s 0), which is why this is a table and not a
  field read.  See :data:`LINE_GAP_SOURCES`.
* **Thirteen fixed-pitch faces have tables and no files.**  SimSun, MingLiU, BatangChe,
  Lucida Console and their siblings have two advances between them -- half an em and a
  full em -- so their entire advance table is two integers, verified against the installed
  face by :func:`verify_fixed_pitch` and pruned to the two dozen characters that break the
  rule.  Nothing is downloaded, licensed or shipped for them.  See :data:`FIXED_PITCH`.

**Kern pairs are the third thing on that footing, and the largest.**  A kern value is a
measurement of a design, exactly as an advance width is, and the same faces are read for
both.  They go to ``text/kerning.py`` rather than into the advance table because they are
twice its size; :func:`classify_kern` is where the size question was settled and
:func:`effective_kern` is where the three sources -- ``PairPos`` format 1, format 2 and
the legacy ``kern`` table -- are reduced to one function of two characters.

**And the legacy ``kern`` table again, on its own** (``LEGACY_KERNING``,
:data:`KERN_TABLE_SOURCES`).  PowerPoint and Word were measured laying a static face out
with its legacy table and never with ``GPOS`` (``tools/make_kern_source_probe.py``; the
rule is ooxml-render's ``kerning`` rule), so each entry also
carries the legacy pairs of the face it stands for -- Calibri's for Carlito, as its line
gap is Calibri's -- and whether that face is a variable one, which PowerPoint kerns from
``GPOS`` after all.  Read from the Office faces through the local font profile, and
re-emitted as checked in where they are absent, exactly as the line gaps are.

**And the face packs** ``crates/ooxml-fonts/data/faces-common.bin`` (these tables' rows, with
each face's italic and bold-italic cuts, which ``metrics.py`` does not hold) and
``faces-office.bin`` (:data:`OFFICE_FACES`): this tool is their one writer.  A face a file of
which the observations record but this Mac lacks (Office's cloud cache drops files) keeps its
packed rows as they are, and the run says so (:data:`KEPT`); it is never measured from another
file (decision italic-office-cuts-2026-12-17).

Usage::

    python3 crates/ooxml-fonts/tools/extract_font_metrics.py --check     # exit 1 if a table is stale
    python3 crates/ooxml-fonts/tools/extract_font_metrics.py --write     # rewrite them
    python3 crates/ooxml-fonts/tools/extract_font_metrics.py --check -j1 # serially (default: every core)

Needs fontTools (``pip install fonttools``); the tables (``tools/office-tables``) and the font
files (``python/ooxml-fonts``) are this checkout's.  Dev-only: no package reads a font file at runtime for these
tables.  The Office faces are read through the local profile, ``font_profile.py`` beside
this file.
"""

from __future__ import annotations

import argparse
import functools
import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
#: The repository root.
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE))  # font_profile
# The files and tables of this checkout, whatever is installed.
sys.path.insert(0, str(ROOT / "python" / "ooxml-fonts" / "src"))
TABLES = ROOT / "tools" / "office-tables"
sys.path.insert(0, str(TABLES))

TARGET = TABLES / "office_tables" / "text" / "metrics.py"
KERN_TARGET = TABLES / "office_tables" / "text" / "kerning.py"

BEGIN = "# --- BEGIN GENERATED METRICS (tools/extract_font_metrics.py) ---"
END = "# --- END GENERATED METRICS ---"
KERN_BEGIN = "# --- BEGIN GENERATED KERNING (tools/extract_font_metrics.py) ---"
KERN_END = "# --- END GENERATED KERNING ---"
LEGACY_BEGIN = "# --- BEGIN GENERATED LEGACY KERNING (tools/extract_font_metrics.py) ---"
LEGACY_END = "# --- END GENERATED LEGACY KERNING ---"

#: Faces we measure but never draw, resolved through the same local font profile the
#: fidelity harness used (``font_profile.py``).  Going through the
#: profile rather than hard-coding paths matters twice over: Office keeps Aptos Display
#: only in an on-demand cloud-font cache under an opaque numeric filename, and the two
#: tools then agree by construction about which file a given face means.
#:
#: Read only.  Nothing from those directories is ever copied into the repository or a
#: wheel; see this module's docstring for why publishing the *measurements* is a
#: different question from redistributing the fonts.


# --------------------------------------------------------------------------------------
# Which characters get an entry
# --------------------------------------------------------------------------------------

def _sample_characters() -> list[str]:
    """The characters worth storing a real advance width for.

    Everything outside this set falls back to ``default_width`` (or ``cjk_width``), which
    is close enough for wrapping and wrong enough that widening the set is the cheapest
    fidelity win available.  Real decks are full of curly quotes, en dashes, ellipses and
    bullets, and those used to measure at the 0.6 em guess.
    """
    chars: list[str] = []
    chars += [chr(c) for c in range(0x20, 0x7F)]      # printable ASCII
    chars += [chr(c) for c in range(0xA0, 0x100)]     # Latin-1 supplement
    chars += [chr(c) for c in range(0x100, 0x180)]    # Latin Extended-A
    chars += [
        "ˆ", "˜",                            # circumflex, small tilde
        "–", "—", "―",                  # en/em dash, horizontal bar
        "‘", "’", "‚", "‛",        # single quotes
        "“", "”", "„",                  # double quotes
        "†", "‡", "•", "…",        # dagger, bullet, ellipsis
        "‰", "‹", "›", "⁄",        # per mille, guillemets, fraction
        "€", "™", "−",                  # euro, trademark, minus
        "■", "▪", "○", "●",        # square/circle bullets
        "◦", "⁃", "→",                  # hollow bullet, hyphen bullet, arrow
    ]
    seen: set[str] = set()
    ordered: list[str] = []
    for char in chars:
        if char not in seen:
            seen.add(char)
            ordered.append(char)
    return ordered


SAMPLE = _sample_characters()

#: The symbol faces whose codes 0x80-0x9F are glyphs (Wingdings 2's 0x98 a filled circle, the
#: code Insert Symbol writes as U+F098): sampled beside :data:`SAMPLE`, which leaves those
#: control codes out of every other face (round 66, symbol-font-sym-2026-12-15).
SYMBOL_FACES = frozenset({"Symbol", "Wingdings", "Wingdings 2", "Wingdings 3", "Webdings"})
SYMBOL_CODES = [chr(c) for c in range(0x80, 0xA0)]


def _family(font) -> str | None:
    """The face's family name (``name`` ID 1, Windows' record first)."""
    names = font["name"]
    record = names.getName(1, 3, 1) or names.getName(1, 3, 0) or names.getName(1, 1, 0)
    return record.toUnicode() if record is not None else None


def _sample_for(font) -> list[str]:
    """:data:`SAMPLE`, with :data:`SYMBOL_CODES` for a :data:`SYMBOL_FACES` face."""
    return SAMPLE + SYMBOL_CODES if _family(font) in SYMBOL_FACES else SAMPLE

#: The advance ``cjk_width`` stands for: every CJK character with no row of its own.
#:
#: A kanji, deliberately, not the hiragana this used to probe with.  Kana are enumerated
#: below and ideographs are not, so what is left for this fallback to cover is almost
#: entirely ideographs -- and in a proportional face the two disagree.  ＭＳ Ｐゴシック
#: draws 編 at a full em and あ at 0.941, so probing with あ quietly measured every kanji
#: in the corpus 6% narrow.  For a monospaced face the choice makes no difference.
CJK_PROBE = "編"  # CJK UNIFIED IDEOGRAPH-7DE8


def _cjk_sample_characters() -> list[str]:
    """Japanese characters whose advance is worth storing individually.

    ``cjk_width`` assumes every CJK character is one em wide, which is true of the
    monospaced faces (MS Gothic, Noto Sans JP) and false of the proportional ones.  The
    "P" in ``ＭＳ Ｐゴシック`` *means* proportional: measured from the file Office ships,
    its katakana run from 0.648 em (ト) to 1.0, and its ideographic comma and full stop
    are 0.664.  Measuring those at 1.0 overstates a line of katakana by up to a third,
    which wraps it early and then draws the wrapped text with the correct outlines -- the
    layout is wrong while every glyph is right, which is the hardest kind of error to see.

    Kanji are deliberately not enumerated: they are full-width in every Japanese face in
    practice, and there are tens of thousands of them.  ``cjk_width`` remains their rule.
    """
    ranges = (
        (0x3000, 0x303F),  # CJK symbols and punctuation: 、。「」〜
        (0x3041, 0x309F),  # hiragana
        (0x30A0, 0x30FF),  # katakana, including the long-vowel mark ー
        (0xFF01, 0xFF60),  # fullwidth ASCII forms
        (0xFF61, 0xFF9F),  # halfwidth katakana
    )
    return [chr(c) for start, end in ranges for c in range(start, end + 1)]


CJK_SAMPLE = _cjk_sample_characters()


# --------------------------------------------------------------------------------------
# Reading one face
# --------------------------------------------------------------------------------------

def _open(path: Path, weight: int | None, index: int = 0):
    """Open a face, instancing a variable font at ``weight`` when one is asked for.

    Arimo, Raleway and Noto Sans JP ship as single variable files.  resvg reads the
    weight axis correctly -- Arimo at ``wght=700`` renders pixel-for-pixel like static
    Liberation Sans Bold -- so the bold table has to be taken from the same instance the
    rasteriser will produce, not from the file's default instance.

    ``index`` selects a face inside a TrueType collection.  It matters for exactly the
    faces this was extended for: ``msgothic.ttc`` holds ＭＳ ゴシック, MS UI Gothic and
    ＭＳ Ｐゴシック at indices 0, 1 and 2, and only the last of the three is proportional.
    Taking index 0 for all of them would have measured the proportional face as
    monospaced and hidden the bug this is here to fix.
    """
    from fontTools.ttLib import TTFont

    font = TTFont(os.fspath(path), fontNumber=index, lazy=True)
    if weight is None or "fvar" not in font:
        return font
    from fontTools.varLib.instancer import instantiateVariableFont

    return instantiateVariableFont(
        TTFont(os.fspath(path), fontNumber=index), {"wght": weight}, inplace=False
    )


def _collection_index(path: Path, wanted: str, is_it) -> int:
    """Which font of the collection ``path`` ``is_it``; 0 for a file of one font. An error where
    none is: another cut's numbers would stand under ``wanted``'s name and look like its own."""
    if path.suffix.lower() not in (".ttc", ".otc"):
        return 0
    from fontTools.ttLib import TTCollection

    for index, font in enumerate(TTCollection(os.fspath(path), lazy=True).fonts):
        if is_it(font["name"]):
            return index
    raise SystemExit(f"{path}: no font of this collection is {wanted}")


def profile_index(entry: dict) -> int:
    """The collection index of a local profile's face (``font_profile.scan_licensed_fonts``), by
    its PostScript name: the family's name is every cut's."""
    wanted = entry["postscript"]
    return _collection_index(Path(entry["path"]), wanted, lambda names: any(
        record.nameID == 6 and record.toUnicode().strip() == wanted for record in names.names))


def observed_index(path: Path, row: dict) -> int:
    """The collection index of an observed file's face (:func:`observed_files`), by the GDI family
    *and* style the observation recorded: PT Serif's four cuts are one file's four fonts, all of
    that family, and Papyrus's first is its Condensed."""
    wanted = (row["gdi_family"], row["gdi_style"])
    return _collection_index(path, " ".join(wanted), lambda names: tuple(
        " ".join((names.getDebugName(i) or "").split()) for i in (1, 2)) == wanted)


def _widths(font) -> tuple[int, dict[str, int], int]:
    units_per_em = font["head"].unitsPerEm
    cmap = font.getBestCmap()
    hmtx = font["hmtx"]

    widths: dict[str, int] = {}
    for char in _sample_for(font):
        glyph = cmap.get(ord(char))
        if glyph is not None:
            widths[char] = hmtx[glyph][0]

    cjk_glyph = cmap.get(ord(CJK_PROBE))
    cjk_width = hmtx[cjk_glyph][0] if cjk_glyph is not None else units_per_em

    # Only the characters that disagree with cjk_width earn a row.  A monospaced face
    # adds nothing here; a proportional one adds the hundred-odd entries that make it
    # proportional, and the table stays readable either way.
    for char in CJK_SAMPLE:
        glyph = cmap.get(ord(char))
        if glyph is not None and hmtx[glyph][0] != cjk_width:
            widths[char] = hmtx[glyph][0]

    return units_per_em, widths, cjk_width


def _default_width(widths: dict[str, int], units_per_em: int) -> int:
    """Stand-in for characters with no entry.

    The mean over the lower-case Latin alphabet, which beats the font's own
    ``advanceWidthMax`` or the width of a space -- both of which earlier tables used and
    both of which are far from typical.
    """
    alphabet = [widths[c] for c in "abcdefghijklmnopqrstuvwxyz" if c in widths]
    return round(sum(alphabet) / len(alphabet)) if alphabet else units_per_em // 2


def read_face(
    regular: Path, bold: Path, bold_weight: int | None, index: int = 0, bold_index: int = 0
) -> dict:
    """Everything one entry of the table needs, from the regular and bold files."""
    font = _open(regular, None, index)
    units_per_em, widths, cjk_width = _widths(font)
    hhea = font["hhea"]

    bold_font = _open(bold, bold_weight, bold_index)
    bold_upm, bold_widths, bold_cjk = _widths(bold_font)
    if bold_upm != units_per_em:  # pragma: no cover - would mean a mismatched pair
        raise SystemExit(f"{regular.name} and {bold.name} disagree on unitsPerEm")

    return {
        "units_per_em": units_per_em,
        # hhea, not OS/2 sTypo: the first-baseline rule in text/measure.py was calibrated
        # against PowerPoint using hhea's descent, and the two differ (Arial: -434 vs
        # -431, Carlito: -550 vs -512).
        "ascender": hhea.ascender,
        "descender": hhea.descender,
        # hhea again, and for the same reason the two above are hhea: PowerPoint's own
        # line pitch is ascent + descent + *this*.  For a face we only measure, this file
        # is the Office face and the number is already the right one; for a clone it is
        # overwritten from the Office original -- see LINE_GAP_SOURCES.
        "line_gap": hhea.lineGap,
        "default_width": _default_width(widths, units_per_em),
        "cjk_width": cjk_width,
        "widths": widths,
        "bold_default_width": _default_width(bold_widths, units_per_em),
        "bold_cjk_width": bold_cjk,
        "bold_widths": bold_widths,
    }


def prune_fixed_pitch(face: dict) -> dict:
    """Drop every row the two fallback constants already answer.

    A fixed-pitch East Asian face has exactly two advances -- half an em for Latin and
    half-width kana, a full em for everything ideographic -- and ``default_width`` and
    ``cjk_width`` are those two numbers.  Writing out three hundred and fifty rows that
    all repeat one of them costs a hundred and fifty lines an entry and says nothing;
    what is worth reading is the handful of characters that are *not* where the rule puts
    them, which for these faces is the typographic punctuation an East Asian design draws
    full-width (``—``, ``“``, ``…``, ``■``) although Unicode files it under Latin.

    Behaviour is unchanged by construction: the measurer (ooxml-text's ``table``) reaches the same
    number for a pruned row through the fallback it was equal to.
    """
    pruned = dict(face)
    for widths_key, default_key, cjk_key in (
        ("widths", "default_width", "cjk_width"),
        ("bold_widths", "bold_default_width", "bold_cjk_width"),
    ):
        default, cjk = face[default_key], face[cjk_key]
        pruned[widths_key] = {
            char: width
            for char, width in face[widths_key].items()
            if width != (cjk if _is_cjk(char) else default)
        }
    return pruned


def _is_cjk(char: str) -> bool:
    """The ranges ooxml-text's ``script::is_cjk`` answers for.

    Pruning has to agree with the measurer character for character: a row dropped because
    it equalled ``cjk_width`` is only harmless if the measurer will ask ``cjk_width`` for
    that character too.
    """
    code = ord(char)
    return (0x3000 <= code <= 0x9FFF or 0xF900 <= code <= 0xFAFF or 0xFF01 <= code <= 0xFF60
            or 0x20000 <= code <= 0x2A6DF)


# --------------------------------------------------------------------------------------
# Reading one face's kern pairs
# --------------------------------------------------------------------------------------

def _kern_lookups(font) -> list:
    """The GPOS lookups the ``kern`` feature reaches, across every script it is under.

    Taking the union over scripts rather than one script's list is deliberate: a deck
    mixes Latin and Japanese in one text box and PowerPoint kerns both, so the table has
    to answer for both.  Where a face registers ``kern`` under several scripts they share
    the same lookups anyway -- checked over all eight bundled faces.
    """
    if "GPOS" not in font:
        return []
    gpos = font["GPOS"].table
    if gpos is None or gpos.FeatureList is None:
        return []
    wanted = set()
    for record in gpos.FeatureList.FeatureRecord:
        if record.FeatureTag == "kern":
            wanted.update(record.Feature.LookupListIndex)
    return [gpos.LookupList.Lookup[index] for index in sorted(wanted)]


def _pair_subtables(lookups) -> list[list]:
    """Pair-adjustment subtables, grouped by lookup; see :func:`effective_kern`."""
    groups = []
    for lookup in lookups:
        group = []
        for subtable in lookup.SubTable:
            if lookup.LookupType == 9:  # extension positioning: unwrap it
                subtable = subtable.ExtSubTable
                kind = subtable.LookupType
            else:
                kind = lookup.LookupType
            if kind == 2:
                group.append(subtable)
        if group:
            groups.append(group)
    return groups


def _x_advance(value) -> int:
    return 0 if value is None else (getattr(value, "XAdvance", 0) or 0)


def _pair_adjustment(subtable, first: str, second: str) -> int | None:
    """What one ``PairPos`` subtable does to ``first``, or ``None`` if it covers neither.

    ``None`` and ``0`` are different answers and the difference is load-bearing: a
    subtable that covers the pair and adjusts it by nothing *stops* the lookup, so a
    later subtable in the same lookup must not be consulted.
    """
    coverage = subtable.Coverage.glyphs
    if subtable.Format == 1:
        try:
            index = coverage.index(first)
        except ValueError:
            return None
        for record in subtable.PairSet[index].PairValueRecord:
            if record.SecondGlyph == second:
                return _x_advance(record.Value1)
        return None
    if first not in coverage:
        return None
    first_class = subtable.ClassDef1.classDefs.get(first, 0)
    second_class = subtable.ClassDef2.classDefs.get(second, 0)
    if first_class >= subtable.Class1Count or second_class >= subtable.Class2Count:
        return None
    return _x_advance(subtable.Class1Record[first_class].Class2Record[second_class].Value1)


def effective_kern(font, characters: list[str]) -> dict[tuple[str, str], int]:
    """``{(first, second): units}`` for every pair among ``characters`` that kerns.

    The OpenType rule this implements, and both halves matter: *within* one lookup the
    first subtable that covers the pair wins and the rest are skipped, while each lookup
    is its own pass over the run, so several lookups' adjustments **add**.  Reading only
    the first subtable of the first lookup -- the obvious shortcut -- measures Lato and
    Cambria wrong, which both split their kerning across a format-1 lookup and a
    format-2 one.
    """
    cmap = font.getBestCmap()
    groups = _pair_subtables(_kern_lookups(font))
    glyphs = {char: cmap[ord(char)] for char in characters if ord(char) in cmap}
    pairs: dict[tuple[str, str], int] = {}
    for first, first_glyph in glyphs.items():
        for second, second_glyph in glyphs.items():
            total = 0
            for group in groups:
                for subtable in group:
                    value = _pair_adjustment(subtable, first_glyph, second_glyph)
                    if value is not None:
                        total += value
                        break
            if total:
                pairs[(first, second)] = total
    return pairs


def legacy_kern(font, characters: list[str]) -> dict[tuple[str, str], int]:
    """The same, from the pre-OpenType ``kern`` table.

    Two uses.  For :data:`KERNING` it is the fallback for a face that has a ``kern``
    table and no GPOS feature, which none of ours turns out to be.  For
    ``LEGACY_KERNING`` it is the whole answer: the table PowerPoint and Word charge for a
    static face (:func:`read_legacy`).
    """
    if "kern" not in font:
        return {}
    cmap = font.getBestCmap()
    # Every character a glyph answers for: a pair is kerned by glyph, so U+00A0 kerns as
    # the space it shares a glyph with, and Ω (U+2126) as Ω.
    by_glyph: dict[str, list[str]] = {}
    for char in characters:
        glyph = cmap.get(ord(char))
        if glyph is not None:
            by_glyph.setdefault(glyph, []).append(char)
    pairs: dict[tuple[str, str], int] = {}
    try:
        subtables = font["kern"].kernTables
    except Exception:  # pragma: no cover - a malformed kern table is not worth a crash
        return {}
    for subtable in subtables:
        # Horizontal kerning only (a vertical or cross-stream subtable moves nothing
        # along the line); the first subtable to state a pair wins, as the applications
        # read it (ooxml-fonts' ``kern::read_legacy_kern``).
        coverage = getattr(subtable, "coverage", 1)
        if getattr(subtable, "version", 0) == 0 and coverage & 0x1 == 0:
            continue
        for (first, second), value in getattr(subtable, "kernTable", {}).items():
            if value and first in by_glyph and second in by_glyph:
                for left in by_glyph[first]:
                    for right in by_glyph[second]:
                        pairs.setdefault((left, right), value)
    return {key: value for key, value in pairs.items() if value}


def classify_kern(pairs: dict[tuple[str, str], int]):
    """``{(a, b): v}`` -> ``(left classes, right classes, matrix)``.

    Two characters share a left class when their whole row of adjustments is identical,
    and a right class when their column is.  Derived from the function rather than from
    the font's own ``ClassDef`` tables, so an explicit-pair face, a class-matrix face and
    a legacy ``kern`` table all compress into one shape -- and so the result is canonical,
    which is what lets ``--check`` compare two runs byte for byte.

    The decomposition is exact whenever one exists, and one always does: in the worst
    case every character gets its own class and the matrix is the pair list again.  See
    :func:`verify_kern` for the assertion that it round-trips.
    """
    rows: dict[str, dict[str, int]] = {}
    columns: dict[str, dict[str, int]] = {}
    for (first, second), value in pairs.items():
        rows.setdefault(first, {})[second] = value
        columns.setdefault(second, {})[first] = value

    def grouped(vectors: dict[str, dict[str, int]]) -> list[str]:
        by_signature: dict[tuple, list[str]] = {}
        for char, vector in vectors.items():
            by_signature.setdefault(tuple(sorted(vector.items())), []).append(char)
        order = sorted(by_signature, key=lambda sig: min(by_signature[sig]))
        return ["".join(sorted(by_signature[sig])) for sig in order]

    left = grouped(rows)
    right = grouped(columns)
    left_index = {char: i for i, group in enumerate(left, 1) for char in group}
    right_index = {char: i for i, group in enumerate(right, 1) for char in group}

    matrix: dict[int, dict[int, int]] = {}
    for (first, second), value in pairs.items():
        matrix.setdefault(left_index[first], {})[right_index[second]] = value
    return tuple(left), tuple(right), matrix


def verify_kern(key: str, pairs: dict[tuple[str, str], int], classified) -> None:
    """Assert the class matrix reproduces the pair list exactly, in both directions."""
    from office_tables.text.kerning import KernTable

    left, right, matrix = classified
    table = KernTable(left=left, right=right, matrix=matrix)
    for (first, second), value in pairs.items():
        if table.adjustment(first, second) != value:
            raise SystemExit(f"{key}: class matrix loses the pair {first!r}{second!r}")
    for group in left:
        for first in group:
            for other in right:
                for second in other:
                    if table.adjustment(first, second) != pairs.get((first, second), 0):
                        raise SystemExit(
                            f"{key}: class matrix invents the pair {first!r}{second!r}"
                        )


def read_kern(regular: Path, bold: Path, bold_weight: int | None, index: int = 0, bold_index: int = 0) -> dict:
    """One face's upright and bold kern tables, or ``{}`` for a face that does not kern."""
    characters = SAMPLE + CJK_SAMPLE
    upright = _open(regular, None, index)
    pairs = effective_kern(upright, characters) or legacy_kern(upright, characters)
    bold_font = _open(bold, bold_weight, bold_index)
    bold_pairs = effective_kern(bold_font, characters) or legacy_kern(bold_font, characters)
    if not pairs and not bold_pairs:
        return {}
    return {"pairs": pairs, "bold_pairs": bold_pairs}


# --------------------------------------------------------------------------------------
# Which faces make up the table
# --------------------------------------------------------------------------------------

def source_faces() -> dict[str, tuple[Path, Path, int | None]]:
    """Metrics key -> (regular file, bold file, weight to instance the bold at)."""
    from ooxml_fonts import FILES_DIR as bundle

    return {
        "Carlito": (bundle / "Carlito-Regular.ttf", bundle / "Carlito-Bold.ttf", None),
        "Arimo": (bundle / "Arimo[wght].ttf", bundle / "Arimo[wght].ttf", 700),
        "Tinos": (bundle / "Tinos-Regular.ttf", bundle / "Tinos-Bold.ttf", None),
        "Cousine": (bundle / "Cousine-Regular.ttf", bundle / "Cousine-Bold.ttf", None),
        "Caladea": (bundle / "Caladea-Regular.ttf", bundle / "Caladea-Bold.ttf", None),
        "Noto Sans JP": (
            bundle / "NotoSansJP[wght].ttf", bundle / "NotoSansJP[wght].ttf", 700
        ),
        "Raleway": (bundle / "Raleway[wght].ttf", bundle / "Raleway[wght].ttf", 700),
    }


#: Metrics key -> the Office face whose ``hhea`` lineGap the entry must carry.
#:
#: Everything else in a clone's entry is read off the clone, because metric compatibility
#: means the clone *is* the measurement.  The line gap is the exception: it is the one
#: vertical metric the clones are free to differ on, and two of the four do.  Measured
#: here, in units of 2048:
#:
#:     Calibri 0 / Carlito 0            agree
#:     Arial 67 / Arimo 67              agree
#:     Times New Roman 0 / Tinos 87     **disagree**
#:     Courier New 0 / Cousine 0        agree
#:
#: Tinos is the whole reason this table exists rather than a call to ``hhea.lineGap`` on
#: the bundled file.  Its 87 is a real property of Tinos and the wrong number for a deck
#: that asked for Times New Roman, which is what PowerPoint laid out with; taking it would
#: buy a 0.33 pt fix on Arial at the cost of a 0.42 pt regression on Times New Roman.
#:
#: The four keys not listed here take their own file's gap, and that is right rather than
#: a gap in the list: Lato, Raleway and Noto Sans JP are drawn under the name the deck
#: asked for, and Caladea's entry is only ever reached by a deck that names Caladea --
#: Cambria has a measured table of its own.  A deck that names Tinos or Liberation Serif
#: directly therefore lays out with a zero gap where the real Tinos has 87; that is
#: exactly what it did before this field existed, and it is the smaller of the two errors.
LINE_GAP_SOURCES = {
    "Carlito": "Calibri",
    "Arimo": "Arial",
    "Tinos": "Times New Roman",
    "Cousine": "Courier New",
}

#: Metrics key -> the face whose legacy ``kern`` table (``LEGACY_KERNING``) and ``fvar``
#: (``FontMetrics.variable``) the entry carries: the face PowerPoint and Word lay the
#: family out with.  For the four clones the Office original, as for the line gap; every
#: other key is its own family, resolved through the local font profile -- which finds
#: Lato and Raleway in Office's cloud cache, static faces with no legacy table, where the
#: bundle's Raleway is a variable file (PowerPoint drew the cache's, unkerned: frozen pptx2svg's
#: ``tools/read_kern_source_probe.py``).
KERN_TABLE_SOURCES = dict(LINE_GAP_SOURCES)


def office_kern_face(key: str):
    """``(regular, bold, regular index, bold index)`` of the face :data:`KERN_TABLE_SOURCES`
    names for ``key``, from the local profile; ``None`` where the profile lacks it."""
    from font_profile import load_profile

    profile = load_profile()
    if profile is None:
        return None
    family = KERN_TABLE_SOURCES.get(key, key)
    styles = profile.get("faces", {}).get(family)
    if not styles or "regular" not in styles:
        return None
    upright, heavy = styles["regular"], styles.get("bold", styles["regular"])
    regular, bold = Path(upright["path"]), Path(heavy["path"])
    if not regular.exists() or not bold.exists():
        return None
    return regular, bold, profile_index(upright), profile_index(heavy)


def read_legacy(regular: Path, bold: Path, index: int = 0, bold_index: int = 0) -> dict:
    """The legacy ``kern`` table's pairs of one face, upright and bold, and whether it is
    variable: ``{"pairs", "bold_pairs", "variable"}``.  A variable face is read at its
    default instance; it has no legacy table in any face here."""
    characters = SAMPLE + CJK_SAMPLE
    upright = _open(regular, None, index)
    bold_font = upright if (bold, bold_index) == (regular, index) else _open(bold, None, bold_index)
    pairs = legacy_kern(upright, characters)
    bold_pairs = legacy_kern(bold_font, characters) if bold_font is not upright else {}
    return {"pairs": pairs, "bold_pairs": bold_pairs, "variable": "fvar" in upright}


def read_italics(cuts: dict) -> dict:
    """Each of ``cuts`` (``italic``, ``bold_italic`` -> ``(file, weight, index)``) as one cut's
    rows: units per em, advances, default and East Asian width, and the kern pairs
    :func:`read_kern` takes (the ``GPOS`` feature's, else the legacy table's)."""
    characters = SAMPLE + CJK_SAMPLE
    out = {}
    for cut, (path, weight, index) in cuts.items():
        font = _open(path, weight, index)
        units_per_em, widths, cjk_width = _widths(font)
        out[cut] = {"units_per_em": units_per_em, "widths": widths, "cjk_width": cjk_width,
                    "default_width": _default_width(widths, units_per_em),
                    "pairs": effective_kern(font, characters) or legacy_kern(font, characters)}
    return out


def read_italic_legacy(cuts: dict) -> dict:
    """Each of ``cuts`` (``cut`` -> ``(file, index)``)'s legacy ``kern`` pairs."""
    characters = SAMPLE + CJK_SAMPLE
    return {cut: legacy_kern(_open(path, None, index), characters) for cut, (path, index) in cuts.items()}


#: Measured-only faces whose entire advance table is two constants.
#:
#: Every one of these has exactly two advances -- half an em and a full em -- across the
#: whole sample, so ``default_width`` and ``cjk_width`` answer all but a couple of dozen
#: characters and :func:`prune_fixed_pitch` drops the rest.  :func:`verify_fixed_pitch`
#: asserts the property against the file rather than trusting the name: a face that had
#: quietly gone proportional would fail the build instead of shipping a flat table.
#:
#: Measured on the copies Office installs here, ``(unitsPerEm, half, full)``:
#:
#:     SimSun, NSimSun, SimHei, KaiTi, FangSong        (256, 128, 256)
#:     MingLiU, MingLiU_HKSCS                          (1024, 512, 1024)
#:     BatangChe, GulimChe, DotumChe, GungsuhChe       (1024, 512, 1024)
#:     ＭＳ ゴシック, ＭＳ 明朝                         (256, 128, 256)
#:     Lucida Console, Lucida Sans Typewriter          (2048, 1234, --)
#:     Consolas                                        (2048, 1126, --)
#:
#: The two Lucidas and Consolas are Latin-only -- no kana, no ideographs -- so their ``cjk_width`` is
#: the ``units_per_em`` non-answer :func:`_widths` writes for a face with no glyph for the
#: probe kanji, and only their half-width column means anything.
#:
#: The two ＭＳ faces are listed because they *are* fixed-pitch, and pruning them shortens
#: two entries that were already checked in at full length; nothing about them changes.
FIXED_PITCH = frozenset(
    {
        "ＭＳ ゴシック", "ＭＳ 明朝",
        "SimSun", "NSimSun", "SimHei", "KaiTi", "FangSong",
        "MingLiU", "MingLiU_HKSCS",
        "BatangChe", "GulimChe", "DotumChe", "GungsuhChe",
        "Lucida Console", "Lucida Sans Typewriter",
        "Consolas",
    }
)


def verify_fixed_pitch(key: str, face: dict) -> None:
    """Refuse to write a flat table for a face that is not flat.

    Two claims, both checked against the file and not against the family name:

    * every printable ASCII character the face covers advances exactly
      ``default_width`` -- the "fixed pitch at the width you record" claim; and
    * every kana, ideograph and full-width form it covers advances exactly ``cjk_width``,
      which is what it means for :func:`prune_fixed_pitch` to have left no CJK row behind.

    ＭＳ Ｐゴシック is the face this is guarding against: it lives in the same file as
    ＭＳ ゴシック, differs only in being proportional, and a generator that took the wrong
    index would produce a table that looked perfectly healthy.
    """
    default, cjk = face["default_width"], face["cjk_width"]
    odd = {
        char: width
        for char, width in face["widths"].items()
        if 0x20 <= ord(char) < 0x7F and width != default
    }
    if odd:
        raise SystemExit(
            f"{key} is not fixed-pitch: {len(odd)} ASCII advances differ from "
            f"{default} ({odd})"
        )
    east_asian = {
        char: width for char, width in face["widths"].items() if _is_cjk(char)
    }
    if east_asian:
        raise SystemExit(
            f"{key} is not full-width in the East Asian ranges: {len(east_asian)} "
            f"advances differ from {cjk} ({east_asian})"
        )


#: Faces we measure but never draw: Office-only, and no open font reproduces their
#: advance widths.  See the module docstring for why storing measurements is legitimate.
#:
#: Cambria is here for a reason worth recording.  Caladea is universally described as
#: "metric-compatible with Cambria", and for the line box it is -- but its advance widths
#: are not Cambria's: measured over four representative strings it runs 4.5% narrow
#: (ratios 0.9555, 0.9384, 0.9525, 0.9542).  Taking that claim on trust is how this
#: project ended up with a Noto Sans JP table that disagreed with Noto Sans JP.
#:
#: Aptos Display is a *cloud* font: Office does not install it, it downloads it on first
#: use into ~/Library/Group Containers/UBF8T346G9.Office/FontCache.  It took reading
#: /BaseFont out of PowerPoint's own PDF export to notice it was there at all -- the
#: export embeds "AptosDisplay", so PowerPoint had it even while every font directory
#: said otherwise.  Two of the corpus's seven decks use it, and they are the two that
#: scored worst.
#: Aptos Narrow is Excel's default body face since 2023 (a new workbook's ``Normal`` style
#: names it), and a condensed cut of its own: over a 40-letter word it is 15% narrower
#: than Aptos.  It joined for xlsx-agent, whose fitted column widths are Excel's AutoFit
#: computed from these advances (production round 44).  Office installs it with Excel,
#: PowerPoint and Word (``Aptos-Narrow.ttf``, ``Aptos-Narrow-Bold.ttf``).  The renderers'
#: substitution row keeps measuring it with Aptos's table: what PowerPoint and Word draw
#: with it is a separate question (``text/fontmap.py``).
#: The Japanese faces are here because a deck can need one without ever naming it.
#: ``sample.pptx`` declares ``<a:ea typeface=""/>`` -- no East-Asian face at all -- and
#: then sets Japanese body text, so both renderers fall back: PowerPoint to MS Gothic,
#: MS PGothic and MS Mincho (they are embedded in its PDF export), and we to the same
#: family, which Office installs.  We drew the right outlines and measured them with
#: Noto Sans JP's widths, because the table had no entry for the face we were drawing.
#: The fourteen after the Japanese four are the cheapest entries on this page: their
#: advance table is two constants, so they add fourteen family names to what we can
#: measure without adding a byte to any wheel.  Eleven are the fixed-pitch CJK faces --
#: the ``Che`` suffix on the Korean ones and the ``N`` on ``NSimSun`` *mean* fixed-pitch,
#: and MingLiU and SimSun are fixed-pitch outright -- and three are Latin monospace:
#: Consolas, Office's code face, joined them when ``tools/make_run_probe.py`` found
#: PowerPoint putting the run after a Consolas space 13.25 pt on at 24 pt, where the
#: heuristic for a face with no table gave 7.2.  See
#: :data:`FIXED_PITCH` for the measurements and ``text/fontmap.py`` for what each is drawn
#: with, which is a separate and less happy question.
MEASURED_ONLY = (
    "Cambria",
    "Aptos",
    "Aptos Display",
    "Aptos Narrow",
    "ＭＳ Ｐゴシック",
    "ＭＳ ゴシック",
    "ＭＳ Ｐ明朝",
    "ＭＳ 明朝",
    "SimSun",
    "NSimSun",
    "SimHei",
    "KaiTi",
    "FangSong",
    "MingLiU",
    "MingLiU_HKSCS",
    "BatangChe",
    "GulimChe",
    "DotumChe",
    "GungsuhChe",
    "Lucida Console",
    "Lucida Sans Typewriter",
    "Consolas",
)

#: The faces PowerPoint has -- installed with it or the system, or downloaded from Office's
#: cloud catalog -- measured from their files (decision missing-face-calibri-2026-12-02 and
#: its follow-up).  PowerPoint draws a family it does not have in Calibri, so a face it has
#: needs a table of its own or it is measured as Calibri.  Which faces, and under what
#: licence, is an observation, not a list kept here:
#: ``crates/ooxml-oracle/powerpoint/probes/cloud_fonts_probe.py`` records each downloaded
#: file (``observations/cloud-fonts.json``) and each installed face of a catalog family
#: (``observations/installed-fonts.json``) with its names, licence and ``OS/2`` ``fsType``.
#: A family joins when one of its faces maps Latin, none is Restricted License (``fsType``
#: bit 1: it may not be passed on), and it has no table or substitution row of its own already; its
#: regular and bold come from the local profile, like the measured-only faces.  A weight's or
#: width's own cut joins under its GDI family name (``gdi_family``, name 1: "Calibri Light"),
#: with a substitution row of its own or not: PowerPoint draws that name in that cut.  Only
#: measurements are shipped -- advances and kern pairs, never a file or an outline -- with
#: each face's licence or copyright holder, version and source.
#:
#: Only Rust reads these tables, so they go to the face pack ``crates/ooxml-fonts/data/
#: faces-office.bin`` (:data:`OFFICE_PACK`, ``facepack.py``) and not to
#: ``office_tables``: measured and emitted as the measured-only
#: faces are, then turned into rows by ``generate.py``'s ``face_rows``.
OBSERVATIONS = ROOT / "crates/ooxml-oracle/powerpoint/observations"
OPEN_LICENCES = {"ofl": "SIL Open Font License", "ubuntu": "Ubuntu Font Licence", "apache": "Apache License 2.0"}
OFFICE_PACK = ROOT / "crates/ooxml-fonts/data/faces-office.bin"
SOURCES = {"powerpoint": "PowerPoint's DFonts", "system": "macOS /System/Library/Fonts",
           "system-supplemental": "macOS /System/Library/Fonts/Supplemental", "library": "/Library/Fonts"}


def _office_faces() -> dict[str, str]:
    """Family -> its provenance note, for the faces PowerPoint has (:data:`OBSERVATIONS`), sorted."""
    import json

    from office_tables.text.fontmap import substitution_for

    found: dict[str, list] = {}
    record = {}
    for name, source in (("cloud-fonts.json", None), ("installed-fonts.json", "source")):
        record = json.loads((OBSERVATIONS / name).read_text(encoding="utf-8"))
        for row in record["files"]:
            where = SOURCES[row[source]] if source else "Office cloud font"
            found.setdefault(row["folder"] if source is None else row["family"], []).append({**row, "where": where})
    bundled = set(source_faces_names())
    # A weight's or width's own cut, by its GDI family (name 1: "Calibri Light", "Poppins
    # Medium"), where that differs from the family it belongs to: PowerPoint draws such a name
    # in that cut (decision named-weights-2026-12-03, observations/named-weights.json), so it
    # joins with a Regular of its own, ahead of the substitution row its family has.
    cuts: dict[str, list] = {}
    for family, rows in found.items():
        for row in rows:
            if row["gdi_family"] != family:
                cuts.setdefault(row["gdi_family"], []).append(row)
    cuts = {name: rows for name, rows in cuts.items()
            if name not in found and any(row["gdi_style"] == "Regular" for row in rows)}
    out = {}
    for family, rows in sorted([*found.items(), *cuts.items()]):
        # a substitution row reached by peeling ("Arial Black" -> Arial's) is not the face's own
        row = substitution_for(family)
        own_row = row is not None and row.office == family and family not in cuts
        if (family in bundled or family in MEASURED_ONLY or own_row
                or not any(row["latin"] for row in rows) or any(row["restricted"] for row in rows)):
            continue
        first = sorted(rows, key=lambda row: (row["where"], row["file"]))[0]
        versions = ", ".join(sorted({row["version"].split(";")[0].strip() for row in rows}))
        kinds = {row["licence"] for row in rows}
        licence = OPEN_LICENCES[first["licence"]] + "; " if len(kinds) == 1 and first["licence"] in OPEN_LICENCES else ""
        out[family] = (f"{licence}{versions}; {first['copyright']} | {first['where']}, "
                       f"PowerPoint {record['powerpoint']} {record['date']} (observations)")
    return out


#: The per-glyph fallback's script data (``crates/ooxml-fonts/data/faces-scripts.bin``, a face
#: pack; ``ooxml_fonts::fallback``): for every face PowerPoint has (:data:`OBSERVATIONS`), what
#: its ``cmap`` covers of the fallback's blocks (``covers``: hexadecimal code point ranges),
#: its units per em and its advances over those blocks, upright and bold where it has a bold cut (``widths``,
#: ``bold-widths``: ``first-last:advance`` runs: every covered code point from first to last
#: has the advance, so a block of one width -- Han, kana, Hangul -- is one run and any
#: character of another width its own), and what its ``cmap`` covers of :data:`SIGN_BLOCKS`
#: (``signs``: ranges, no advances). Only measurements are shipped, never a file or an outline.
#: Where none of the fallback faces is installed (CI), the packed rows stand.
SCRIPTS_PACK = ROOT / "crates/ooxml-fonts/data/faces-scripts.bin"
#: The blocks ``ooxml_fonts::fallback::fallback_script`` answers for (the same ranges, but for
#: U+FEFF, which is no Arabic).
FALLBACK_BLOCKS = (
    (0x0370, 0x03FF), (0x1F00, 0x1FFF), (0x0400, 0x052F), (0x1C80, 0x1C8F), (0x2DE0, 0x2DFF),
    (0xA640, 0xA69F), (0x0590, 0x05FF), (0xFB1D, 0xFB4F), (0x0600, 0x06FF), (0x0750, 0x077F),
    (0x08A0, 0x08FF), (0xFB50, 0xFDFF), (0xFE70, 0xFEFF), (0x0900, 0x097F), (0xA8E0, 0xA8FF),
    (0x0E00, 0x0E7F), (0x1100, 0x11FF), (0x3130, 0x318F), (0xA960, 0xA97F), (0xAC00, 0xD7FF),
    (0x2190, 0x23FF), (0x2460, 0x27BF), (0x2900, 0x2BFF), (0x2E80, 0x2FDF), (0x3000, 0x303F),
    (0x3040, 0x30FF), (0x31F0, 0x31FF), (0x3400, 0x4DBF), (0x4E00, 0x9FFF), (0xF900, 0xFAFF),
    (0xFF00, 0xFFEF), (0x1F300, 0x1FAFF), (0x20000, 0x2FA1F),
    (0x2102, 0x2103), (0x2109, 0x2109), (0x2115, 0x2115), (0x211A, 0x211A), (0x211D, 0x211D), (0x2124, 0x2124),
    (0x27E6, 0x27EE), (0x27F0, 0x27FF), (0x1D400, 0x1D7FF),
)
#: The characters ``ooxml_fonts::fallback::has_sign`` answers for: the soft hyphen, general
#: punctuation (spaces, dashes, joiners), the minus sign and the zero width no-break space. Apart
#: from :data:`FALLBACK_BLOCKS`, whose characters are measured by what a face covers of them.
SIGN_BLOCKS = ((0x00AD, 0x00AD), (0x2000, 0x206F), (0x2212, 0x2212), (0xFEFF, 0xFEFF))
#: The faces ``ooxml_fonts::fallback``'s tables name (``glyph-fallback.json``, PowerPoint's and
#: Word's), whose advances the pack holds.
FALLBACK_FACES = ("MS Gothic", "MS Mincho", "Malgun Gothic", "Arial", "Times New Roman", "Angsana New",
                  "Browallia New", "Mangal", "Cambria", "Segoe UI Symbol", "Cambria Math")
CLOUD = Path.home() / "Library/Group Containers/UBF8T346G9.Office/FontCache/4/CloudFonts"
DFONTS = Path("/Applications/Microsoft PowerPoint.app/Contents/Resources/DFonts")
INSTALLED_FOLDERS = {"powerpoint": DFONTS, "system": Path("/System/Library/Fonts"),
                     "system-supplemental": Path("/System/Library/Fonts/Supplemental"),
                     "library": Path("/Library/Fonts")}


def _script_sources() -> dict[str, dict[str, tuple[Path, int, str]]]:
    """Family -> style (``regular``, ``bold``) -> (file, collection index, version), for the
    faces PowerPoint has (:func:`observed_files`): its DFonts first, then the cloud fonts, then
    the system's."""
    from fontTools.ttLib import TTFont

    out: dict[str, dict[str, tuple[Path, int, str]]] = {}
    missing = missing_observed()
    for _, path, row in sorted(observed_files(), key=lambda r: (r[0], str(r[1]))):
        style = {"regular": "regular", "bold": "bold"}.get(str(row["subfamily"]).lower())
        if (style is None or not path.exists() or style in out.get(row["family"], {})
                or row["family"] in missing):
            continue
        if path.suffix.lower() not in (".ttc", ".otc"):
            TTFont(path, lazy=True)  # readable
        out.setdefault(row["family"], {})[style] = (path, observed_index(path, row), str(row["version"]).split(";")[0].strip())
    return out


def _ranges(points: list[int]) -> str:
    runs, start = [], None
    for i, point in enumerate(points):
        if start is None:
            start = point
        if i + 1 == len(points) or points[i + 1] != point + 1:
            runs.append(f"{start:x}-{point:x}")
            start = None
    return " ".join(runs)


def _advance_runs(advances: list[tuple[int, int]]) -> str:
    runs: list[list[int]] = []
    for point, advance in advances:
        if runs and runs[-1][2] == advance:  # across code points the face lacks (``covers``)
            runs[-1][1] = point
        else:
            runs.append([point, point, advance])
    return " ".join(f"{a:x}-{b:x}:{w}" for a, b, w in runs)


def build_script_faces() -> dict[str, list[str]]:
    """The rows of :data:`SCRIPTS_PACK`, by family."""
    import logging

    from fontTools.ttLib import TTCollection, TTFont

    logging.getLogger("fontTools").setLevel(logging.ERROR)

    def font(path: Path, index: int):
        if path.suffix.lower() in (".ttc", ".otc"):
            return TTCollection(path, lazy=True).fonts[index]
        return TTFont(path, lazy=True)

    wanted = sorted(c for a, b in FALLBACK_BLOCKS for c in range(a, b + 1))
    out: dict[str, list[str]] = {}
    for family, styles in sorted(_script_sources().items()):
        if "regular" not in styles:
            continue
        path, index, version = styles["regular"]
        regular = font(path, index)
        cmap = regular.getBestCmap() or {}
        units_per_em = regular["head"].unitsPerEm
        added = windows_added(family, set(map(chr, cmap)), units_per_em)
        covered = [c for c in wanted if c in cmap or chr(c) in added]
        if not covered:
            continue
        lines = [f"# {path.name} {version} ({path.parent.name})", f"covers\t{_ranges(covered)}"]
        # every face: its own advances over what it covers (a run's face measured in its own
        # glyphs, a fallback face in its)
        lines.append(f"upem\t{units_per_em}")
        advances = {chr(c): regular["hmtx"].metrics[cmap[c]][0] for c in covered if c in cmap}
        advances = windows_widths(family, "regular", advances, units_per_em) | added
        lines.append("widths\t" + _advance_runs([(c, advances[chr(c)]) for c in covered]))
        if "bold" in styles:
            bold = font(*styles["bold"][:2])
            bold_cmap = bold.getBestCmap() or {}
            advances = {chr(c): bold["hmtx"].metrics[bold_cmap[c]][0] for c in covered if c in bold_cmap}
            advances = windows_widths(family, "bold", advances, bold["head"].unitsPerEm)
            lines.append(f"# bold: {styles['bold'][0].name} {styles['bold'][2]}")
            lines.append("bold-widths\t" + _advance_runs(
                [(c, advances[chr(c)]) for c in covered if c in bold_cmap]))
        lines.append("signs\t" + _ranges([c for a, b in SIGN_BLOCKS for c in range(a, b + 1) if c in cmap]))
        out[family] = lines
    missing = [f for f in FALLBACK_FACES if f not in out]
    if len(missing) == len(FALLBACK_FACES):
        return sys.modules["facepack"].read(SCRIPTS_PACK)  # no Office here (CI): the packed rows
    checked = sys.modules["facepack"].read(SCRIPTS_PACK)
    for family, files in missing_observed().items():  # a file of it missing here: its packed rows
        if family in checked:
            out[family] = checked[family]
            KEPT[family] = files
    out = dict(sorted(out.items()))
    missing = [f for f in FALLBACK_FACES if f not in out]
    if missing:
        raise SystemExit(f"fallback faces not found on this Mac: {missing}")
    return out


#: The other names the faces PowerPoint has go by (``crates/ooxml-fonts/data/face-names.tsv``):
#: each family's ``name`` records 1 and 16 in a language other than English, with the family
#: the face names itself in English -- PowerPoint draws a run naming ``微软雅黑`` in Microsoft
#: YaHei (``observations/localised-names.json``). Where no face is installed (CI), the
#: checked-in table stands.
FACE_NAMES = ROOT / "crates/ooxml-fonts/data/face-names.tsv"


#: Each measured table's cap height (``crates/ooxml-fonts/data/cap-heights.tsv``;
#: ``ooxml_fonts::cap_ratio``): its upright face's ``OS/2`` ``sCapHeight`` and units per em,
#: read from the same file its advances are read from. The render width rule sizes an image by
#: the smallest text's capitals (decision render-width-smallest-text-2026-12-06). Only the two
#: integers are shipped, never a file. A face whose ``OS/2`` has no cap height (version below 2,
#: or 0) has no row; where a face is not installed (CI), the checked-in row stands.
CAP_HEIGHTS = ROOT / "crates/ooxml-fonts/data/cap-heights.tsv"
CAP_HEADER = "# @generated by crates/ooxml-fonts/tools/extract_font_metrics.py -- table, sCapHeight, units per em\n"


#: How far each measured table's upright face reaches above and below its baseline as Windows
#: reads it (``crates/ooxml-fonts/data/reaches.tsv``; ``ooxml_fonts::reach``): its ``OS/2`` win
#: ascent and descent, or, where it sets USE_TYPO_METRICS, its typographic ascender with its line
#: gap, and its descender. PowerPoint stands a picture bullet by them (decision
#: text-bullets-2026-12-30) and shares a line's box by them (text-reaches-2026-12-30). Three
#: integers a face, never a file, kept as the cap heights are; :data:`WINDOWS_REACHES` before what
#: a file here says.
REACHES = ROOT / "crates/ooxml-fonts/data/reaches.tsv"
REACH_HEADER = "# @generated by crates/ooxml-fonts/tools/extract_font_metrics.py -- table, up, down, units per em\n"

#: The faces whose own file on Windows says otherwise than the file read here, or for which another
#: face's table stands in: up, down and units per em as :func:`_reach` takes them, read on 30
#: December 2026 from the files of the Windows machine whose PowerPoint (2612, 16.0.20625) was
#: measured (``observations/windows/faces.json``). Each stands there where these put it.
WINDOWS_REACHES: dict[str, tuple[int, int, int]] = {
    # (Arimo, which stands in for it, has a win ascent of 1921)
    **dict.fromkeys(("Arial", "Helvetica", "Liberation Sans"), (1854, 434, 2048)),
    "Bell MT": (1646, 545, 2048),
    "Papyrus": (2155, 1068, 2048),
    "Plantagenet Cherokee": (1954, 645, 2048),
    "Sans Serif Collection": (1621, 1030, 1000),
    **dict.fromkeys(("Skeena Indigenous", "Skeena Indigenous Black", "Skeena Indigenous Extra Bold",
                     "Skeena Indigenous Medium", "Skeena Indigenous Semibold"), (1890, 770, 2048)),
    # (measured with Noto Sans JP's table)
    **dict.fromkeys(("Meiryo", "メイリオ"), (2171, 901, 2048)),
    "Meiryo UI": (2171, 430, 2048),
    **dict.fromkeys(("Yu Gothic", "游ゴシック"), (2017, 619, 2048)),
    "Yu Gothic UI": (2210, 514, 2048),
    **dict.fromkeys(("Yu Mincho", "游明朝"), (2038, 598, 2048)),
    # Variable fonts on Windows, static ones here. They set USE_TYPO_METRICS and have a line gap (563
    # and 410), which PowerPoint leaves out there and counts in every static face measured. That it is
    # because they are variable is a guess from these two. Bahnschrift Rounded is not on that
    # machine: not measured, it keeps the share its hhea metrics give.
    **dict.fromkeys((f"Sitka {cut}{weight}" for cut in ("Banner", "Display", "Heading", "Small", "Subheading", "Text")
                     for weight in ("", " Semibold")), (1703, 547, 2250)),
    **dict.fromkeys(("Bahnschrift", *(f"Bahnschrift {cut}" for cut in (
        "Condensed", "Light", "Light Condensed", "Light SemiCondensed", "Rounded", "SemiBold",
        "SemiBold Condensed", "SemiCondensed", "SemiLight", "SemiLight Condensed"))), (1626, 422, 2048)),
}


#: Advances that a face's own file on Windows gives otherwise than the file read here, by face and
#: cut (:data:`GDI_STYLES`): integers read there, never a file (the table's header says when and
#: from which versions). They go before what the file here says; a character without one keeps the
#: Mac's advance.
WINDOWS_ADVANCES = ROOT / "crates/ooxml-fonts/data/windows-advances.tsv"
#: The faces whose file on Windows kerns nothing where the Mac's does.
UNKERNED_ON_WINDOWS = frozenset({"Papyrus"})


@functools.cache
def _windows_advances() -> dict[tuple[str, str], tuple[int, dict[str, int]]]:
    """:data:`WINDOWS_ADVANCES`: (face, cut) -> its units per em and its advances by character."""
    out = {}
    for line in WINDOWS_ADVANCES.read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            face, cut, units_per_em, advances = line.split("\t")
            pairs = (pair.split(":") for pair in advances.split())
            out[face, cut] = (int(units_per_em), {chr(int(point, 16)): int(advance) for point, advance in pairs})
    return out


def windows_widths(key: str, cut: str, widths: dict[str, int], units_per_em: int) -> dict[str, int]:
    """``widths`` of ``key``'s ``cut`` with Windows' advances for those of its characters that have one."""
    stated_per_em, stated = _windows_advances().get((key, cut), (units_per_em, {}))
    if stated_per_em != units_per_em:
        raise SystemExit(f"{key} {cut}: {stated_per_em} units per em on Windows, {units_per_em} here")
    return {char: stated.get(char, width) for char, width in widths.items()}


def windows_added(key: str, has: set[str], units_per_em: int) -> dict[str, int]:
    """The characters ``key``'s upright has on Windows and the file read here, which ``has`` the others,
    lacks, with their advances: the rows of :data:`WINDOWS_ADVANCES` that say ``added`` for a cut."""
    stated_per_em, added = _windows_advances().get((key, "added"), (units_per_em, {}))
    if stated_per_em != units_per_em:
        raise SystemExit(f"{key}: {stated_per_em} units per em on Windows, {units_per_em} here")
    if known := has & added.keys():
        raise SystemExit(f"{key} has {' '.join(sorted(known))} here too: a row of its cut, not of added characters")
    return added


#: What a cut's own file on Windows kerns otherwise than the one read here, for slides alone: read
#: there, as its header says, in the rows' own form.
WINDOWS_PAIRS = ROOT / "crates/ooxml-fonts/data/windows-pairs.tsv"
#: A cut (:data:`GDI_STYLES`) -> what its rows' kinds begin with, in the order of a row with a field each.
CUT_PREFIXES = (("regular", ""), ("bold", "bold-"), ("italic", "italic-"), ("bold_italic", "bold-italic-"))


@functools.cache
def _windows_pairs() -> dict[tuple[str, str], list[str]]:
    """:data:`WINDOWS_PAIRS`: (face, cut) -> its units per em, left classes, right classes and cells; or
    ``unkerned`` and the characters :func:`read_unkerned` would say of the file there."""
    lines = WINDOWS_PAIRS.read_text(encoding="utf-8").splitlines()
    rows = (line.split("\t") for line in lines if line and not line.startswith("#"))
    return {(face, cut): fields for face, cut, *fields in rows}


def read_unkerned(cuts: dict) -> dict:
    """``cut -> (file, index)`` -> the characters of each cut that PowerPoint for Windows does not
    kern though their glyph is in the file's ``kern`` table: where a glyph serves several, its pairs
    count for the last, the highest code, alone.  Not counted: controls; U+00A0, set as the space;
    U+00AD, which is never kerned.  (``ooxml_fonts``' ``measured.rs`` has the rule for files read at
    run time; decision text-kerning-windows-2027-01-01.)"""
    out = {}
    for cut, (path, index) in cuts.items():
        font = _open(path, None, index)
        kerned = {glyph for subtable in (font["kern"].kernTables if "kern" in font else ())
                  for pair, value in getattr(subtable, "kernTable", {}).items() if value for glyph in pair}
        served: dict[str, list[int]] = {}
        for point, glyph in font.getBestCmap().items():
            if glyph in kerned and point >= 0x20 and point != 0x7F:
                served.setdefault(glyph, []).append(point)
        silent = set()
        for points in served.values():
            counted = sorted(set(points) - {0xA0, 0xAD})
            silent |= set(counted[:-1]) | ({0xAD} & set(points))
            if 0x20 in counted[:-1]:
                silent |= {0xA0} & set(points)
        out[cut] = sorted(silent & {ord(char) for char in SAMPLE + CJK_SAMPLE})
    return out


def _legacy_files(key: str) -> dict | None:
    """``key``'s cuts -> ``(file, index)`` its legacy pairs are read from; ``None`` where this Mac has them not all."""
    upright, italics = office_kern_face(key), italic_sources(key)[1]
    if upright is None or italics is None:
        return None
    regular, bold, index, bold_index = upright
    heavy = {} if (regular, index) == (bold, bold_index) else {"bold": (bold, bold_index)}
    return {"regular": (regular, index), **heavy, **italics}


def with_windows_kerning(key: str, rows: list[str], checked: list[str] | None, measured: dict | None) -> list[str]:
    """``rows`` with what slides kern otherwise than the legacy rows say: an ``unkerned`` row
    (:func:`read_unkerned`'s characters, a field a cut; the packed one's, of ``checked``, where this Mac has not
    the files) and, for a cut of :data:`WINDOWS_PAIRS`, what that says instead."""
    files = _legacy_files(key)
    if files is None:
        packed = next((row.split("\t")[2:] for row in checked or [] if row.startswith("unkerned\t")), [""] * 4)
    else:
        silent = _read(measured, "unkerned", key, (files,))
        packed = [",".join(f"{point:x}" for point in silent.get(cut, [])) for cut, _ in CUT_PREFIXES]
    units_per_em = next(row for row in rows if row.startswith("face\t")).split("\t")[2]
    fields, pairs = [], []
    for (cut, prefix), unkerned in zip(CUT_PREFIXES, packed):
        stated = _windows_pairs().get((key, cut), ["unkerned", unkerned])
        fields.append(stated[1] if stated[0] == "unkerned" else "")
        if stated[0] != "unkerned":
            if stated[0] != units_per_em:
                raise SystemExit(f"{key} {cut}: {stated[0]} units per em on Windows, {units_per_em} here")
            left, right, cells = stated[1:]
            pairs += ["\t".join([f"windows-{prefix}kern-left", key, *left.split(" ")]),
                      "\t".join([f"windows-{prefix}kern-right", key, *right.split(" ")]),
                      "\t".join([f"windows-{prefix}kern-cells", key, cells])]
    return rows + (["\t".join(["unkerned", key, *fields])] if any(fields) else []) + pairs


def _with_windows_widths(key: str, bold_cut: str, face: dict) -> dict:
    """:func:`read_face`'s answer for ``key`` by Windows' advances; its bold is the cut ``bold_cut``
    (``regular`` where the face has no bold of its own)."""
    units_per_em = face["units_per_em"]
    widths = windows_widths(key, "regular", face["widths"], units_per_em)
    bold = windows_widths(key, bold_cut, face["bold_widths"], units_per_em)
    return {**face, "widths": widths, "default_width": _default_width(widths, units_per_em),
            "bold_widths": bold, "bold_default_width": _default_width(bold, units_per_em)}


def _cap_height(os2) -> tuple[int, ...] | None:
    cap = getattr(os2, "sCapHeight", 0) if os2.version >= 2 else 0
    return (cap,) if cap > 0 else None


def _reach(os2) -> tuple[int, ...] | None:
    if os2.fsSelection & 0x80:
        return (os2.sTypoAscender + os2.sTypoLineGap, -os2.sTypoDescender)
    return (os2.usWinAscent, os2.usWinDescent)


def build_face_integers(target: Path, header: str, of, stated: dict[str, tuple[int, ...]]) -> str:
    """The text of ``target``: ``header``, then ``table<TAB>integers<TAB>units per em`` lines, sorted by
    table, the integers ``of`` each face's ``OS/2`` table (``None``: no row), or those ``stated``."""
    rows: dict[str, str] = {}
    if target.exists():
        for line in target.read_text(encoding="utf-8").splitlines():
            if line and not line.startswith("#"):
                rows[line.split("\t", 1)[0]] = line
    files: dict[str, tuple[Path, int]] = {key: (entry[0], 0) for key, entry in source_faces().items()}
    for key, entry in [*measured_only_faces().items(), *office_face_files().items()]:
        files[key] = (entry[0], entry[3])
    # (a table packed from the faces PowerPoint has, by its family)
    for family, styles in _script_sources().items():
        if family in rows and "regular" in styles:
            files.setdefault(family, styles["regular"][:2])
    for key, (path, index) in files.items():
        if not path.exists():
            continue
        font = _open(path, None, index)
        found = of(font["OS/2"]) if "OS/2" in font else None
        if found:
            rows[key] = "\t".join(map(str, (key, *found, font["head"].unitsPerEm)))
        else:
            rows.pop(key, None)
    for key, integers in stated.items():
        rows[key] = "\t".join(map(str, (key, *integers)))
    return header + "".join(rows[key] + "\n" for key in sorted(rows))


def build_face_names() -> str:
    """The text of :data:`FACE_NAMES`: a header, then ``other name<TAB>family`` lines, sorted."""
    import logging

    from fontTools.ttLib import TTCollection, TTFont

    logging.getLogger("fontTools").setLevel(logging.ERROR)
    header = ("# @generated by crates/ooxml-fonts/tools/extract_font_metrics.py -- do not edit\n"
              "# A face's name in another language, then the family it names itself in English.\n")
    pairs: set[tuple[str, str, bool]] = set()
    sources = _script_sources()
    # each face's regular by its family, then each weight's own cut by its GDI family ("等线
    # Light" -> DengXian Light), whose other names are name 1 alone
    regulars = [(family, styles["regular"], (1, 16)) for family, styles in sources.items() if "regular" in styles]
    own = {family for family, *_ in regulars}
    cuts = {name: styles["regular"] for name, styles in _gdi_files().items() if "regular" in styles and name not in own}
    regulars += [(name, where, (1,)) for name, where in sorted(cuts.items())]
    for family, (path, index, *_), name_ids in regulars:
        font = (TTCollection(path, lazy=True).fonts[index] if path.suffix.lower() in (".ttc", ".otc")
                else TTFont(path, lazy=True))
        for record in font["name"].names:
            if record.nameID not in name_ids or (record.platformID, record.langID) in ((3, 0x409), (1, 0)):
                continue
            try:
                other = record.toUnicode().strip()
            except UnicodeDecodeError:
                continue
            if other and other != family:
                pairs.add((other, family, name_ids == (1,)))
    if not sources and FACE_NAMES.exists():
        return FACE_NAMES.read_text(encoding="utf-8")
    # a family a file of which is missing here keeps its checked-in names (missing_observed)
    absent = missing_observed()
    pairs = {pair for pair in pairs if pair[1] not in absent}
    kept_lines = set()
    if FACE_NAMES.exists():
        for line in FACE_NAMES.read_text(encoding="utf-8").splitlines():
            if line and not line.startswith("#") and line.split("\t")[1] in absent:
                kept_lines.add(tuple(line.split("\t")))
    # a cut's name in another language that a family already answers to, or that two cuts
    # share, carries no weight of its own ("クレー One" is Klee One's and its SemiBold's): the
    # family keeps it
    by_family = {other for other, _, cut in pairs if not cut}
    cuts: dict[str, set[str]] = {}
    for other, family, cut in pairs:
        if cut and other not in by_family:
            cuts.setdefault(other, set()).add(family)
    kept = {(other, family) for other, family, cut in pairs if not cut}
    kept |= {(other, next(iter(families))) for other, families in cuts.items() if len(families) == 1}
    kept |= kept_lines
    return header + "".join(f"{other}\t{family}\n" for other, family in sorted(kept))


#: A GDI style (name 2) -> the cut it is: the upright, bold, italic and bold italic a deck names.
GDI_STYLES = {"regular": "regular", "bold": "bold", "italic": "italic", "oblique": "italic",
              "bold italic": "bold_italic", "bold oblique": "bold_italic"}


def observed_files() -> list[tuple[int, Path, dict]]:
    """Every file the observations record PowerPoint having, ``(order, path, row)``: its DFonts
    first (0), then the cloud fonts (1), then the system's (2, 3). None where PowerPoint is not
    here (CI): a Mac without it has some of the system's files, but another file of a family than
    the one PowerPoint draws with (macOS's Wingdings, without a Unicode ``cmap``), so nothing is
    measured from them and every packed row stands."""
    import json

    if not DFONTS.exists():
        return []
    installed = json.loads((OBSERVATIONS / "installed-fonts.json").read_text(encoding="utf-8"))["files"]
    order = {"powerpoint": 0, "system": 2, "system-supplemental": 2, "library": 3}
    rows = [(order[r["source"]], INSTALLED_FOLDERS[r["source"]] / r["file"], r) for r in installed]
    cloud = json.loads((OBSERVATIONS / "cloud-fonts.json").read_text(encoding="utf-8"))["files"]
    return rows + [(1, CLOUD / r["folder"] / r["file"], r) for r in cloud]


@functools.cache
def missing_observed() -> dict[str, list[Path]]:
    """Family and GDI family -> the files the observations record for it that are not on this Mac
    (Office's cloud cache drops files it has not used lately); empty where Office is not here at
    all (CI), whose packed rows stand anyway. A face with a missing file is never measured from
    another file: its packed rows are kept as they are (:data:`KEPT`)."""
    out: dict[str, list[Path]] = {}
    for _, path, row in observed_files():
        if not path.exists():
            for name in {row["family"], row["gdi_family"]}:
                out.setdefault(name, []).append(path)
    return out


#: The faces whose packed rows were kept because a file the observations record for them is
#: missing here, with those files: printed by :func:`main`, so a ``--write`` says what it kept.
KEPT: dict[str, list[Path]] = {}


def _kept(key: str, checked: dict[str, list[str]], missing: list[Path]) -> list[str] | None:
    """``key``'s packed rows, kept because ``missing`` is not here; an error naming the files where
    nothing is packed for it (a new face cannot be measured without its files)."""
    if key not in checked:
        raise SystemExit(f"{key}: no packed rows to keep, and its files are not on this Mac: "
                         + ", ".join(str(path) for path in missing))
    KEPT[key] = missing
    return checked[key]


@functools.cache
def _gdi_files() -> dict[str, dict[str, tuple[Path, int]]]:
    """GDI family (name 1) -> style (``regular``, ``bold``, ``italic``, ``bold_italic``: name 2,
    :data:`GDI_STYLES`) -> (file, collection index),
    for every face PowerPoint has (the observations), its DFonts first, then the cloud fonts,
    then the system's. A family's own Regular and Bold, and a weight's or width's own cut, by
    the names a deck writes; the local profile would pick a family's upright by weight alone,
    which a family with a Condensed or Extra Bold cut of weight class 400 to 800 confuses."""
    out: dict[str, dict[str, tuple[Path, int]]] = {}
    for _, path, row in sorted(observed_files(), key=lambda r: (r[0], str(r[1]))):
        name = row["gdi_family"]
        style = GDI_STYLES.get(row["gdi_style"].lower())
        if style is None or style in out.get(name, {}) or not path.exists():
            continue
        out.setdefault(name, {})[style] = (path, observed_index(path, row))
    return out


def office_face_files() -> dict[str, tuple[Path, Path, int | None, int, int]]:
    """Each :data:`OFFICE_FACES` face's regular and bold files, as :func:`measured_only_faces`
    gives them: by its GDI family's Regular and Bold where the observations have them, else
    from the local profile; a face with no bold cut at all measures its bold from its upright.
    A face a file of which the observations record is missing here has none
    (:func:`missing_observed`): its packed rows stand."""
    missing = missing_observed()
    out = {key: entry for key, entry in measured_only_faces(OFFICE_FACES).items() if key not in missing}
    for key, styles in _gdi_files().items():
        if key in missing:
            continue
        if key in OFFICE_FACES and "regular" in styles:
            regular = styles["regular"]
            # no cut styled Bold: the profile's bold-flagged cut where it has one (Lucida
            # Bright's Demibold), else the upright
            bold = styles.get("bold") or ((out[key][1], out[key][4]) if key in out else regular)
            out[key] = (regular[0], bold[0], None, regular[1], bold[1])
    return out


#: The families ooxml-fonts lays out from the font bundle's own files, all four cuts
#: (``src/tables.rs``' ``FROM_FILE``, decision from-file-faces-2026-12-17): bundled, but given
#: no measured table here.
FROM_FILE = ("Lato", "Open Sans")


def source_faces_names() -> tuple[str, ...]:
    """The bundled faces' names, without needing the bundle: :func:`source_faces`' keys and
    :data:`FROM_FILE`."""
    return ("Carlito", "Arimo", "Tinos", "Cousine", "Caladea", "Noto Sans JP", "Raleway", *FROM_FILE)


OFFICE_FACES = _office_faces()


def measured_only_faces(families=MEASURED_ONLY) -> dict[str, tuple[Path, Path, int | None, int, int]]:
    """Resolve ``families`` (:data:`MEASURED_ONLY`) against the local profile, skipping what is
    absent."""
    from font_profile import load_profile

    profile = load_profile()
    if profile is None:
        return {}
    faces = profile.get("faces", {})
    resolved: dict[str, tuple[Path, Path, int | None, int, int]] = {}
    for family in families:
        styles = faces.get(family)
        if not styles or "regular" not in styles:
            continue
        # A face with no bold cut measures its bold from the upright, which the generated
        # table then reports as a 1.0 ratio.  That is a real property of the font, not a
        # gap: it is what a rasteriser will draw too.
        upright, heavy = styles["regular"], styles.get("bold", styles["regular"])
        # The profile keys a collection's faces to one shared path, so each has to be picked
        # out by name here rather than trusted to be first.
        resolved[family] = (Path(upright["path"]), Path(heavy["path"]), None, profile_index(upright), profile_index(heavy))
    return resolved


# --------------------------------------------------------------------------------------
# Emitting the table
# --------------------------------------------------------------------------------------

def _literal(char: str) -> str:
    """Source spelling for a dict key: readable for ASCII, escaped above it."""
    if char == '"':
        return '"\\""'
    if char == "\\":
        return '"\\\\"'
    if 0x20 <= ord(char) < 0x7F:
        return f'"{char}"'
    return f'"\\u{ord(char):04x}"'


def _width_rows(widths: dict[str, int]) -> list[str]:
    rows: list[str] = []
    row: list[str] = []
    for char, width in widths.items():
        row.append(f"{_literal(char)}: {width},")
        if len(row) == 6:
            rows.append("            " + " ".join(row))
            row = []
    if row:
        rows.append("            " + " ".join(row))
    return rows


def _width_block(name: str, widths: dict[str, int]) -> list[str]:
    """One ``widths={...}`` field.  Empty on one line, because a fixed-pitch face's is."""
    if not widths:
        return [f"        {name}={{}},"]
    return [f"        {name}={{"] + _width_rows(widths) + ["        },"]


def _string_literal(text: str) -> str:
    """One class's characters as a Python string literal: readable ASCII, escaped above."""
    out = []
    for char in text:
        if char == '"':
            out.append('\\"')
        elif char == "\\":
            out.append("\\\\")
        elif 0x20 <= ord(char) < 0x7F:
            out.append(char)
        else:
            out.append(f"\\u{ord(char):04x}")
    return '"' + "".join(out) + '"'


def _wrapped(pieces: list[str], indent: str, opener: str, closer: str, width: int = 96):
    """``opener`` + comma-separated ``pieces`` + ``closer``, folded to ``width`` columns."""
    lines = [indent + opener]
    row = ""
    for piece in pieces:
        candidate = f"{row} {piece}" if row else piece
        if row and len(indent) + 4 + len(candidate) > width:
            lines.append(indent + "    " + row)
            row = piece
        else:
            row = candidate
    if row:
        lines.append(indent + "    " + row)
    lines.append(indent + closer)
    return lines


def _class_block(name: str, classes: tuple[str, ...]) -> list[str]:
    if not classes:
        return [f"        {name}=(),"]
    pieces = [_string_literal(group) + "," for group in classes]
    return _wrapped(pieces, "        ", f"{name}=(", "),")


def _matrix_block(name: str, matrix: dict[int, dict[int, int]]) -> list[str]:
    if not matrix:
        return [f"        {name}={{}},"]
    lines = [f"        {name}={{"]
    for first in sorted(matrix):
        row = matrix[first]
        cells = [f"{second}: {row[second]}," for second in sorted(row)]
        one_line = f"            {first}: {{{' '.join(cells)[:-1]}}},"
        # A row that fits on one line goes on one line.  Folding every row costs two
        # lines of braces and twelve columns of indent each, which over four thousand
        # rows is a third of this file.
        if len(one_line) <= 96:
            lines.append(one_line)
        else:
            lines += _wrapped(cells, "            ", f"{first}: {{", "},")
    lines.append("        },")
    return lines


def render_kern_entry(key: str, kern: dict) -> str:
    left, right, matrix = classify_kern(kern["pairs"])
    verify_kern(key, kern["pairs"], (left, right, matrix))
    bold_left, bold_right, bold_matrix = classify_kern(kern["bold_pairs"])
    verify_kern(f"{key} bold", kern["bold_pairs"], (bold_left, bold_right, bold_matrix))
    pairs = len(kern["pairs"]) + len(kern["bold_pairs"])
    cells = sum(len(row) for row in matrix.values())
    cells += sum(len(row) for row in bold_matrix.values())
    lines = [f'    "{key}": KernTable(']
    lines.append(f"        # {_kern_note(pairs, cells)}")
    lines += _class_block("left", left)
    lines += _class_block("right", right)
    lines += _matrix_block("matrix", matrix)
    lines += _class_block("bold_left", bold_left)
    lines += _class_block("bold_right", bold_right)
    lines += _matrix_block("bold_matrix", bold_matrix)
    lines.append("    ),")
    return "\n".join(lines)


def _kern_note(pairs: int, cells: int) -> str:
    return f"{pairs} kern pairs in {cells} matrix cells; see the module docstring"


def render_entry(key: str, face: dict, note: str) -> str:
    lines = [f'    "{key}": FontMetrics(']
    lines.append(f"        # {note}")
    lines.append(f'        units_per_em={face["units_per_em"]},')
    lines.append(f'        ascender={face["ascender"]},')
    lines.append(f'        descender={face["descender"]},')
    lines.append(f'        line_gap={face["line_gap"]},')
    lines.append(f'        default_width={face["default_width"]},')
    lines.append(f'        cjk_width={face["cjk_width"]},')
    lines += _width_block("widths", face["widths"])
    lines.append(f'        bold_default_width={face["bold_default_width"]},')
    lines.append(f'        bold_cjk_width={face["bold_cjk_width"]},')
    lines += _width_block("bold_widths", face["bold_widths"])
    # The pairs themselves live in text/kerning.py: they are twice the size of every
    # advance width in this file put together, and a reader looking up how wide "W" is
    # should not have to scroll past them.  ``.get`` rather than ``[...]`` because a face
    # that does not kern has no entry there at all.
    lines.append(f'        kerning=_KERN.get("{key}"),')
    # The legacy table of the face the entry stands for, which PowerPoint and Word charge
    # for a static face (LEGACY_KERNING); and whether that face is variable, which
    # PowerPoint kerns from GPOS.  Written only where true, so a static face's entry
    # reads as it always did but for the one line.
    lines.append(f'        legacy_kerning=_LEGACY_KERN.get("{key}"),')
    if face.get("variable"):
        lines.append("        variable=True,")
    lines.append("    ),")
    return "\n".join(lines)


NOTES = {
    "Carlito": "metric-compatible with Calibri; shipped in ooxml-fonts",
    "Arimo": "metric-compatible with Arial and Helvetica; shipped in ooxml-fonts",
    "Tinos": "metric-compatible with Times New Roman; shipped in ooxml-fonts",
    "Cousine": "metric-compatible with Courier New; shipped in ooxml-fonts",
    "Caladea": "the closest serif we ship to Cambria; shipped in ooxml-fonts",
    "Noto Sans JP": "stands in for Japanese faces; shipped in ooxml-fonts",
    "Raleway": "itself; shipped in ooxml-fonts",
    "Cambria": "MEASURED ONLY -- proprietary; Caladea is 4.5% narrower, so it is not it",
    "Aptos": "MEASURED ONLY -- proprietary, no clone exists, drawn with a substitute",
    "Aptos Display": "MEASURED ONLY -- Office cloud font, no clone exists",
    "Aptos Narrow": "MEASURED ONLY -- Excel's default body face, a condensed cut of its own",
    "ＭＳ Ｐゴシック": "MEASURED ONLY -- proportional: kana run 0.648-1.0 em, not full-width",
    "ＭＳ ゴシック": "MEASURED ONLY -- fixed pitch 128/256 of 256, the non-proportional cut",
    "ＭＳ Ｐ明朝": "MEASURED ONLY -- proportional serif; PowerPoint falls back to it too",
    "ＭＳ 明朝": "MEASURED ONLY -- fixed pitch 128/256 of 256, the serif's non-proportional cut",
    "SimSun": "MEASURED ONLY -- fixed pitch 128/256 of 256; rows are full-width Latin",
    "NSimSun": "MEASURED ONLY -- fixed pitch 128/256 of 256; the SimSun file's face 1",
    "SimHei": "MEASURED ONLY -- fixed pitch 128/256 of 256; rows are full-width Latin",
    "KaiTi": "MEASURED ONLY -- fixed pitch 128/256 of 256; rows are full-width Latin",
    "FangSong": "MEASURED ONLY -- fixed pitch 128/256 of 256; rows are full-width Latin",
    "MingLiU": "MEASURED ONLY -- fixed pitch 512/1024 of 1024; rows are full-width Latin",
    "MingLiU_HKSCS": "MEASURED ONLY -- fixed pitch 512/1024; the MingLiU file's face 2",
    "BatangChe": "MEASURED ONLY -- fixed pitch 512/1024 of 1024; 65 full-width Latin rows",
    "GulimChe": "MEASURED ONLY -- fixed pitch 512/1024 of 1024; 65 full-width Latin rows",
    "DotumChe": "MEASURED ONLY -- fixed pitch 512/1024 of 1024; 65 full-width Latin rows",
    "GungsuhChe": "MEASURED ONLY -- fixed pitch 512/1024 of 1024; 65 full-width Latin rows",
    "Lucida Console": "MEASURED ONLY -- monospace 1234/2048 = 0.6025 em; no CJK at all",
    "Lucida Sans Typewriter": "MEASURED ONLY -- monospace 1234/2048, the same pitch",
    "Consolas": "MEASURED ONLY -- monospace 1126/2048 = 0.5498 em; no CJK at all",
}


def office_line_gaps() -> dict[str, int]:
    """:data:`LINE_GAP_SOURCES` resolved against the local profile, skipping what is absent.

    Read-only, and only ``hhea.lineGap`` comes out -- one integer per face.  Nothing else
    from an Office file reaches the clones' entries, which stay generated from the
    bundled files exactly as before.
    """
    from font_profile import load_profile

    profile = load_profile()
    if profile is None:
        return {}
    faces = profile.get("faces", {})
    gaps: dict[str, int] = {}
    for key, office in LINE_GAP_SOURCES.items():
        styles = faces.get(office)
        if not styles or "regular" not in styles:
            continue
        path = Path(styles["regular"]["path"])
        if not path.exists():
            continue
        gaps[key] = _open(path, None, profile_index(styles["regular"]))["hhea"].lineGap
    return gaps


def _line_gap_for(key: str, measured: dict[str, int]) -> int | None:
    """The gap a bundled face's entry carries: Office's, or the checked-in one, or none.

    The fallback order matters for ``--check`` on CI, which has no Office and must not see
    drift.  Re-emitting what is checked in keeps it green; falling through to ``None``
    rather than to the bundled file's own gap is what stops a machine with no Office
    quietly writing Tinos' 87 into a column that is supposed to hold Times New Roman's 0.
    """
    if key in measured:
        return measured[key]
    if key not in LINE_GAP_SOURCES:
        return None  # caller keeps the face's own gap; see LINE_GAP_SOURCES.
    from office_tables.text.metrics import METRICS as CURRENT

    existing = CURRENT.get(key)
    return existing.line_gap if existing is not None else None


def _pool_map(function, tasks: list, jobs: int) -> list:
    """``list(map(function, tasks))`` over ``jobs`` fresh interpreters, in the order of
    ``tasks``; ``jobs == 1`` (or one task) is that map in this process.  Each task runs
    whole in one process, so a parallel run's tables are the serial run's bit for bit."""
    if jobs <= 1 or len(tasks) <= 1:
        return list(map(function, tasks))
    import multiprocessing
    from concurrent.futures import ProcessPoolExecutor

    with ProcessPoolExecutor(max_workers=min(jobs, len(tasks)),
                             mp_context=multiprocessing.get_context("spawn")) as pool:
        return list(pool.map(function, tasks, chunksize=1))


def _measure(task):
    """``read_face`` or ``read_kern`` of one face: what :func:`measure_all` hands a worker."""
    kind, args = task
    return _READERS[kind](*args)


def measure_all(jobs: int) -> dict:
    """Every face's widths and kerning, read over ``jobs`` processes: ``{(kind, key): result}``.

    Reading a face is independent of every other, and nearly all of this tool's time --
    a minute and a quarter serially, most of it kerning -- so this is what runs in
    parallel; assembling and emitting the tables stays in :func:`build_block` and
    :func:`build_kern_block`, in their order.  Each face is read whole in one process,
    so the tables are byte for byte the serial ones (``--check`` holds them to that)."""
    tasks = []
    for key, (regular, bold, weight) in source_faces().items():
        for path in (regular, bold):
            if not path.exists():
                raise SystemExit(f"missing bundled font: {path}")
        tasks += [(("kern", key), (regular, bold, weight)), (("face", key), (regular, bold, weight))]
    for key, entry in measured_only_faces().items():
        if entry[0].exists() and entry[1].exists():
            tasks += [(("kern", key), entry), (("face", key), entry)]
    for key, entry in office_face_files().items():
        if entry[0].exists() and entry[1].exists():
            tasks += [(("kern", key), entry), (("face", key), entry)]
    for key in list(source_faces()) + list(MEASURED_ONLY) + list(OFFICE_FACES):
        entry = office_kern_face(key)
        if entry is not None:
            tasks.append((("legacy", key), entry))
    for key in list(source_faces()) + list(MEASURED_ONLY) + list(OFFICE_FACES):
        files, legacy_files = italic_sources(key)
        if files:
            tasks.append((("italic", key), (files,)))
        if legacy_files:
            tasks.append((("italic-legacy", key), (legacy_files,)))
        if kern_files := _legacy_files(key):
            tasks.append((("unkerned", key), (kern_files,)))
    results = _pool_map(_measure, [(kind, args) for (kind, _key), args in tasks], jobs)
    return {name: result for (name, _args), result in zip(tasks, results)}


def _read(measured: dict | None, kind: str, key: str, args):
    if measured is not None and (kind, key) in measured:
        return measured[(kind, key)]
    return _READERS[kind](*args)


_READERS = {"face": read_face, "kern": read_kern, "legacy": read_legacy,
            "italic": read_italics, "italic-legacy": read_italic_legacy,
            "unkerned": read_unkerned}


def _legacy(measured: dict | None, key: str) -> dict | None:
    """:func:`read_legacy` of ``key``'s :data:`KERN_TABLE_SOURCES` face; ``None`` where the
    local profile cannot supply it (and the checked-in entry stands)."""
    entry = office_kern_face(key)
    if entry is None:
        return None
    return _read(measured, "legacy", key, entry)


def _variable_for(key: str, measured: dict | None) -> bool:
    found = _legacy(measured, key)
    if found is not None:
        return found["variable"]
    from office_tables.text.metrics import METRICS as CURRENT

    existing = CURRENT.get(key)
    return bool(existing is not None and existing.variable)


def build_block(measured: dict | None = None) -> str:
    """The ``METRICS`` table; ``measured`` is :func:`measure_all`'s, or ``None`` to read
    each face here, serially."""
    parts = ["METRICS: dict[str, FontMetrics] = {"]
    gaps = office_line_gaps()
    for key, (regular, bold, weight) in source_faces().items():
        for path in (regular, bold):
            if not path.exists():
                raise SystemExit(f"missing bundled font: {path}")
        face = _read(measured, "face", key, (regular, bold, weight))
        if key in LINE_GAP_SOURCES:
            face["line_gap"] = _line_gap_for(key, gaps)
        face["variable"] = _variable_for(key, measured)
        parts.append(render_entry(key, face, NOTES[key]))
    local = measured_only_faces()
    for key in MEASURED_ONLY:
        entry = local.get(key)
        if entry is not None and entry[0].exists() and entry[1].exists():
            face = _read(measured, "face", key, entry)
            if key in FIXED_PITCH:
                face = prune_fixed_pitch(face)
                verify_fixed_pitch(key, face)
            face["variable"] = _variable_for(key, measured)
            parts.append(render_entry(key, face, NOTES[key]))
        else:
            # No Office on this machine, or no font profile written yet.  Re-emit what is
            # already checked in rather than dropping the entry: ``--check`` has to stay
            # usable on CI, and its job is to catch drift between the *bundled* fonts and
            # their tables.  Measured-only faces can only be regenerated where the
            # licensed originals are installed.
            parts.append(render_entry(key, _checked_in(key), NOTES[key]))
    parts.append("}")
    return "\n".join(parts)


def build_kern_block(measured: dict | None = None) -> str:
    """The ``KERNING`` table for ``office_tables/text/kerning.py``.

    Faces that do not kern are simply absent, which is what ``_KERN.get`` in the metrics
    table expects.  The emitted source is executed and compared against the data it came
    from before it is returned: the class strings fold across lines with implicit
    concatenation, and that is exactly the kind of thing a generator gets subtly wrong.
    """
    parts = ["KERNING: dict[str, KernTable] = {"]
    tables: dict[str, dict] = {}
    for key, (regular, bold, weight) in source_faces().items():
        kern = _read(measured, "kern", key, (regular, bold, weight))
        if kern:
            tables[key] = kern
            parts.append(render_kern_entry(key, kern))
    local = measured_only_faces()
    for key in MEASURED_ONLY:
        entry = local.get(key)
        if entry is not None and entry[0].exists() and entry[1].exists():
            kern = _read(measured, "kern", key, entry)
            if kern:
                tables[key] = kern
                parts.append(render_kern_entry(key, kern))
        else:
            # Same rule as the advance widths: without the licensed original installed,
            # re-emit what is checked in rather than dropping the face.
            checked = _checked_in_kern(key)
            if checked is not None:
                parts.append(checked)
    parts.append("}")
    block = "\n".join(parts)
    _verify_kern_block(block, tables)
    return block


def build_legacy_block(measured: dict | None = None) -> str:
    """The ``LEGACY_KERNING`` table: each key's :data:`KERN_TABLE_SOURCES` face's legacy
    ``kern`` pairs, for the keys whose face has any; the checked-in entry where the local
    profile cannot supply the face."""
    parts = ["LEGACY_KERNING: dict[str, KernTable] = {"]
    tables: dict[str, dict] = {}
    for key in list(source_faces()) + list(MEASURED_ONLY):
        found = _legacy(measured, key)
        if found is None:
            checked = _checked_in_kern(key, "LEGACY_KERNING")
            if checked is not None:
                parts.append(checked)
            continue
        if found["pairs"] or found["bold_pairs"]:
            tables[key] = found
            parts.append(render_kern_entry(key, found))
    parts.append("}")
    block = "\n".join(parts)
    _verify_kern_block(block, tables, "LEGACY_KERNING")
    return block


def _verify_kern_block(block: str, tables: dict[str, dict], name: str = "KERNING") -> None:
    from office_tables.text.kerning import KernTable

    namespace: dict = {"KernTable": KernTable}
    exec(compile(block, "<kerning>", "exec"), namespace)
    emitted = namespace[name]
    for key, kern in tables.items():
        table = emitted[key]
        for bold, pairs in ((False, kern["pairs"]), (True, kern["bold_pairs"])):
            for (first, second), value in pairs.items():
                if table.adjustment(first, second, bold) != value:
                    raise SystemExit(f"{key}: emitted source loses {first!r}{second!r}")


def _checked_in_kern(key: str, table_name: str = "KERNING") -> str | None:
    """Re-render the checked-in entry for a face we cannot measure here.

    Byte-identical to what the measured path would write, which is the whole point: the
    pair count in the note is recovered from the matrix (a cell stands for
    ``len(left class) * len(right class)`` pairs) rather than guessed at, so ``--check``
    stays green on a machine with no Office.
    """
    from office_tables.text import kerning

    table = getattr(kerning, table_name).get(key)
    if table is None:
        return None
    pairs = _kern_pair_count(table.left, table.right, table.matrix)
    pairs += _kern_pair_count(table.bold_left, table.bold_right, table.bold_matrix)
    cells = sum(len(row) for row in table.matrix.values())
    cells += sum(len(row) for row in table.bold_matrix.values())
    lines = [f'    "{key}": KernTable(']
    lines.append(f"        # {_kern_note(pairs, cells)}")
    lines += _class_block("left", table.left)
    lines += _class_block("right", table.right)
    lines += _matrix_block("matrix", table.matrix)
    lines += _class_block("bold_left", table.bold_left)
    lines += _class_block("bold_right", table.bold_right)
    lines += _matrix_block("bold_matrix", table.bold_matrix)
    lines.append("    ),")
    return "\n".join(lines)


def _kern_pair_count(left, right, matrix) -> int:
    return sum(
        len(left[first - 1]) * len(right[second - 1])
        for first, row in matrix.items()
        for second in row
    )


def _checked_in(key: str) -> dict:
    from office_tables.text.metrics import METRICS as CURRENT

    existing = CURRENT.get(key)
    if existing is None:
        raise SystemExit(
            f"{key} is neither installed locally nor already present in metrics.py; "
            "regenerate on a machine with Microsoft Office"
        )
    return {
        "units_per_em": existing.units_per_em,
        "ascender": existing.ascender,
        "descender": existing.descender,
        "line_gap": existing.line_gap,
        "default_width": existing.default_width,
        "cjk_width": existing.cjk_width,
        "widths": existing.widths,
        "bold_default_width": existing.bold_default_width,
        "bold_cjk_width": existing.bold_cjk_width,
        "bold_widths": existing.bold_widths,
        "variable": existing.variable,
    }


def splice(text: str, block: str, begin: str = BEGIN, end: str = END) -> str:
    start = text.index(begin) + len(begin)
    stop = text.index(end)
    return text[:start] + "\n\n" + block + "\n\n" + text[stop:]


# --------------------------------------------------------------------------------------
# Italic cuts (decision italic-office-cuts-2026-12-17)
# --------------------------------------------------------------------------------------

#: A packed face's italic and bold-italic rows: their kinds' prefixes (``office.rs`` reads them
#: as the upright's and bold's rows of those cuts), and how many fields of its ``face`` line are
#: the upright's and bold's (``generate.face_rows``); the italic cuts' default and East Asian
#: widths follow them, ``-`` for a cut the face has no file of.
ITALIC_PREFIXES = ("italic-", "bold-italic-", "legacy-italic-", "legacy-bold-italic-")
FACE_FIELDS = 11
CUTS = (("italic", "italic-"), ("bold_italic", "bold-italic-"))

#: The bundled clones' italic files, ``(file, weight)``: read as their upright and bold are
#: (Arimo's variable italic instanced offline at ``wght`` 700 by fontTools' instancer, as its
#: bold is; its default instance is 400). Their legacy pairs are the Office face's italics', as
#: their upright's are (:data:`KERN_TABLE_SOURCES`). Raleway's italic is a variable file (PR 4);
#: Noto Sans JP has none.
CLONE_ITALICS = {
    "Carlito": (("Carlito-Italic.ttf", None), ("Carlito-BoldItalic.ttf", None)),
    "Arimo": (("Arimo-Italic[wght].ttf", None), ("Arimo-Italic[wght].ttf", 700)),
    "Tinos": (("Tinos-Italic.ttf", None), ("Tinos-BoldItalic.ttf", None)),
    "Cousine": (("Cousine-Italic.ttf", None), ("Cousine-BoldItalic.ttf", None)),
    "Caladea": (("Caladea-Italic.ttf", None), ("Caladea-BoldItalic.ttf", None)),
}
NO_ITALIC_FILES = ("Noto Sans JP", "Raleway")


def _profile_italics(family: str) -> dict | None:
    """``family``'s italic files in the local profile, ``cut -> (file, index)``; ``None`` where
    the profile has not the family (no Office here: the packed rows stand)."""
    from font_profile import load_profile

    profile = load_profile()
    styles = (profile or {}).get("faces", {}).get(family)
    if not styles or "regular" not in styles or not Path(styles["regular"]["path"]).exists():
        return None
    out = {}
    for cut, style in (("italic", "italic"), ("bold_italic", "bolditalic")):
        if style in styles:
            path = Path(styles[style]["path"])
            if not path.exists():
                return None
            out[cut] = (path, profile_index(styles[style]))
    return out


def italic_sources(key: str) -> tuple[dict | None, dict | None]:
    """``key``'s italic cuts' files: ``(cut -> (file, weight, index), cut -> (file, index))``, the
    files its advances and kern feature are read from and those its legacy pairs are; either is
    ``None`` where this Mac cannot supply them (the packed rows stand), empty where the face has
    no italic cut."""
    if key in NO_ITALIC_FILES:
        return {}, {}
    if key in CLONE_ITALICS:
        bundle = source_faces()["Carlito"][0].parent
        files = {cut: (bundle / name, weight, 0) for cut, (name, weight) in zip(("italic", "bold_italic"), CLONE_ITALICS[key])}
        return files, _profile_italics(KERN_TABLE_SOURCES.get(key, key))
    if key in OFFICE_FACES:
        if key in missing_observed():
            return None, None
        styles = _gdi_files().get(key)
        if not styles or "regular" not in styles:
            return None, None
        found = {cut: styles[cut] for cut in ("italic", "bold_italic") if cut in styles}
        if "bold" not in styles:  # Demibold for bold (Lucida Bright): the profile's, as the bold
            profile = _profile_italics(key) or {}
            found = {**{cut: entry for cut, entry in profile.items()}, **found}
    else:
        found = _profile_italics(key)
        if found is None:
            return None, None
    return {cut: (path, None, index) for cut, (path, index) in found.items()}, found


def _cut_rows(name: str, prefix: str, pairs: dict, legacy: bool) -> list[str]:
    generate = sys.modules["generate"]
    if not pairs:
        return []
    left, right, matrix = classify_kern(pairs)
    verify_kern(f"{name} {prefix}", pairs, (left, right, matrix))
    kind = ("legacy-" if legacy else "") + prefix
    return ["\t".join([kind + "kern-left", name, *generate._classes(left)]),
            "\t".join([kind + "kern-right", name, *generate._classes(right)]),
            "\t".join([kind + "kern-cells", name, generate._cells(matrix)])]


def italic_part(name: str, units_per_em: int, cuts: dict, legacy: dict | None) -> tuple[list[str], list[str], list[str]]:
    """A face's italic part: its ``face`` line's trailing fields, its advance and kern-feature
    rows, and its legacy-pair rows (``legacy`` ``None``: none read)."""
    generate = sys.modules["generate"]
    fields, rows, legacy_rows = [], [], []
    for cut, prefix in CUTS:
        found = cuts.get(cut)
        if found is None:
            fields += ["-", "-"]
            continue
        if found["units_per_em"] != units_per_em:
            raise SystemExit(f"{name}: its {cut} cut's unitsPerEm {found['units_per_em']} is not the upright's {units_per_em}")
        widths = found["widths"]
        if name in FIXED_PITCH:
            pruned = prune_fixed_pitch({"widths": widths, "default_width": found["default_width"],
                                        "cjk_width": found["cjk_width"], "bold_widths": {},
                                        "bold_default_width": 0, "bold_cjk_width": 0})
            verify_fixed_pitch(f"{name} {cut}", pruned)
            widths = pruned["widths"]
        fields += [str(found["default_width"]), str(found["cjk_width"])]
        rows.append("\t".join([prefix + "widths", name, generate._advances(widths)]))
        rows += _cut_rows(name, prefix, found["pairs"], legacy=False)
        if legacy is not None:
            legacy_rows += _cut_rows(name, prefix, legacy.get(cut, {}), legacy=True)
    if all(field == "-" for field in fields):
        fields = []
    return fields, rows, legacy_rows


def split_italic(rows: list[str]) -> tuple[list[str], list[str], list[str], list[str]]:
    """A packed face's rows as ``(the upright and bold rows, the face line's italic fields, the
    italic advance and kern-feature rows, the italic legacy rows)``."""
    base, fields, italic, legacy = [], [], [], []
    for row in rows:
        kind = row.split("\t", 1)[0]
        if kind == "face":
            parts = row.split("\t")
            base.append("\t".join(parts[:FACE_FIELDS]))
            fields = parts[FACE_FIELDS:]
        elif kind.startswith(("legacy-italic-", "legacy-bold-italic-")):
            legacy.append(row)
        elif kind.startswith(ITALIC_PREFIXES):
            italic.append(row)
        else:
            base.append(row)
    return base, fields, italic, legacy


def with_italics(key: str, base: list[str], checked: list[str] | None, measured: dict | None) -> list[str]:
    """``base`` (a face's upright and bold rows) with its italic part: read where this Mac has its
    files (:func:`italic_sources`), else the packed one (``checked``) kept."""
    _, kept_fields, kept_rows, kept_legacy = split_italic(checked or [])
    files, legacy_files = italic_sources(key)
    face_line = next(i for i, row in enumerate(base) if row.startswith("face\t"))
    units_per_em = int(base[face_line].split("\t")[2])
    if files is None:
        fields, rows = kept_fields, kept_rows
        legacy_rows = kept_legacy
    else:
        cuts = _read(measured, "italic", key, (files,)) if files else {}
        for cut, found in cuts.items():
            found["widths"] = windows_widths(key, cut, found["widths"], found["units_per_em"])
            found["default_width"] = _default_width(found["widths"], found["units_per_em"])
        legacy = None
        if legacy_files is not None:
            legacy = _read(measured, "italic-legacy", key, (legacy_files,)) if legacy_files else {}
        fields, rows, legacy_rows = italic_part(key, units_per_em, cuts, legacy)
        if legacy is None:
            legacy_rows = kept_legacy
    out = list(base)
    if fields:
        out[face_line] += "\t" + "\t".join(fields)
    return out + rows + legacy_rows


def _generator_modules() -> dict:
    """``data/facepack.py`` and ``data/generate.py``, loaded once (``generate`` imports
    ``facepack``)."""
    import importlib.util

    for module in ("facepack", "generate"):
        if module not in sys.modules:
            spec = importlib.util.spec_from_file_location(module, OFFICE_PACK.parent / f"{module}.py")
            sys.modules[module] = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(sys.modules[module])
    return {module: sys.modules[module] for module in ("facepack", "generate")}


#: The common tables' face pack (``ooxml_fonts::office``): this tool's ``METRICS`` and kern
#: blocks as ``generate.face_rows`` turns them into rows, with each face's italic cuts.
COMMON_PACK = ROOT / "crates/ooxml-fonts/data/faces-common.bin"


def build_common_faces(blocks: list[str], measured: dict | None = None) -> dict[str, list[str]]:
    """:data:`COMMON_PACK`'s faces, name -> rows, from the ``KERNING``, ``LEGACY_KERNING`` and
    ``METRICS`` blocks this run built (``blocks``, in that order), each with its italic part."""
    from office_tables.text.kerning import KernTable
    from office_tables.text.metrics import FontMetrics

    modules = _generator_modules()
    kerning, legacy, metrics = blocks
    namespace: dict = {"FontMetrics": FontMetrics, "KernTable": KernTable}
    exec(compile(kerning, "<kerning>", "exec"), namespace)
    exec(compile(legacy, "<legacy>", "exec"), namespace)
    namespace["_KERN"], namespace["_LEGACY_KERN"] = namespace["KERNING"], namespace["LEGACY_KERNING"]
    exec(compile(metrics, "<metrics>", "exec"), namespace)
    checked = modules["facepack"].read(COMMON_PACK)
    faces = {name: with_italics(name, modules["generate"].face_rows(name, m), checked.get(name), measured)
             for name, m in namespace["METRICS"].items() if name not in FROM_FILE}
    return {name: with_windows_kerning(name, rows, checked.get(name), measured) for name, rows in faces.items()}


def build_office_faces(measured: dict | None = None) -> dict[str, list[str]]:
    """The face pack :data:`OFFICE_PACK`'s faces, name -> rows: each :data:`OFFICE_FACES` face
    measured as a measured-only face is, emitted as this tool emits a table and turned into
    ``generate.py``'s rows under its provenance; the packed rows where the local profile cannot
    supply the face (CI)."""
    from office_tables.text.kerning import KernTable
    from office_tables.text.metrics import FontMetrics

    modules = _generator_modules()
    checked = modules["facepack"].read(OFFICE_PACK)
    faces: dict[str, list[str]] = {}
    local = office_face_files()
    missing = missing_observed()
    for key, provenance in OFFICE_FACES.items():
        if key in missing:
            faces[key] = _kept(key, checked, missing[key])
            continue
        entry = local.get(key)
        if entry is None or not (entry[0].exists() and entry[1].exists()):
            if key in checked:
                faces[key] = checked[key]
            continue
        regular, bold, _, index, bold_index = entry
        bold_cut = "regular" if (regular, index) == (bold, bold_index) else "bold"
        face = _with_windows_widths(key, bold_cut, _read(measured, "face", key, entry))
        legacy = _legacy(measured, key)
        face["variable"] = bool(legacy and legacy["variable"])
        kern = {} if key in UNKERNED_ON_WINDOWS else _read(measured, "kern", key, entry)
        source = "METRICS = {\n" + render_entry(key, face, "MEASURED ONLY") + "\n}\n"
        namespace: dict = {"FontMetrics": FontMetrics, "KernTable": KernTable}
        for name, table in (("_KERN", kern), ("_LEGACY_KERN", legacy if legacy and (legacy["pairs"] or legacy["bold_pairs"]) else None)):
            block = name + " = {\n" + (render_kern_entry(key, table) if table else "") + "\n}\n"
            if table:
                _verify_kern_block(block, {key: table}, name)
            exec(compile(block, f"<{name}>", "exec"), namespace)
        exec(compile(source, "<metrics>", "exec"), namespace)
        base = [f"# {key}: {provenance}", *modules["generate"].face_rows(key, namespace["METRICS"][key])]
        rows = with_italics(key, base, checked.get(key), measured)
        faces[key] = with_windows_kerning(key, rows, checked.get(key), measured)
    return faces


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--write", action="store_true", help="rewrite the tables in place")
    group.add_argument("--check", action="store_true", help="exit 1 if a table is stale")
    parser.add_argument("--jobs", "-j", type=int, default=os.cpu_count() or 1,
                        help="processes to read the faces in (default: every logical core); 1 is the serial "
                        "path.  The tables are identical either way")
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be at least 1")
    measured = measure_all(args.jobs) if args.jobs > 1 else None

    # The kern block is built first: it is what ``_KERN.get`` in the metrics block reads,
    # so writing metrics.py against a stale kerning.py would key entries to tables that
    # are about to change.
    jobs = [
        (KERN_TARGET, KERN_BEGIN, KERN_END, build_kern_block(measured)),
        (KERN_TARGET, LEGACY_BEGIN, LEGACY_END, build_legacy_block(measured)),
        (TARGET, BEGIN, END, build_block(measured)),
    ]

    stale = []
    office = build_office_faces(measured)  # loads facepack, which build_script_faces reads
    common = build_common_faces([block for *_, block in jobs], measured)
    names = build_face_names()
    if not FACE_NAMES.exists() or FACE_NAMES.read_text(encoding="utf-8") != names:
        if args.write:
            FACE_NAMES.write_text(names, encoding="utf-8", newline="\n")
            print(f"wrote {FACE_NAMES.relative_to(ROOT)}")
        else:
            stale.append(FACE_NAMES.relative_to(ROOT))
    for path, header, of, stated in ((CAP_HEIGHTS, CAP_HEADER, _cap_height, {}),
                                     (REACHES, REACH_HEADER, _reach, WINDOWS_REACHES)):
        text = build_face_integers(path, header, of, stated)
        if path.exists() and path.read_text(encoding="utf-8") == text:
            continue
        if args.write:
            path.write_text(text, encoding="utf-8", newline="\n")
            print(f"wrote {path.relative_to(ROOT)}")
        else:
            stale.append(path.relative_to(ROOT))
    scripts = build_script_faces()
    if not sys.modules["facepack"].holds(SCRIPTS_PACK, scripts):
        if args.write:
            sys.modules["facepack"].write(SCRIPTS_PACK, scripts)
            print(f"wrote {SCRIPTS_PACK.relative_to(ROOT)}")
        else:
            stale.append(SCRIPTS_PACK.relative_to(ROOT))
    for pack, faces in ((OFFICE_PACK, office), (COMMON_PACK, common)):
        if not sys.modules["facepack"].holds(pack, faces):
            if args.write:
                sys.modules["facepack"].write(pack, faces)
                print(f"wrote {pack.relative_to(ROOT)}")
            else:
                stale.append(pack.relative_to(ROOT))
    for key, files in sorted(KEPT.items()):
        print(f"kept {key}'s packed rows: its files are not on this Mac: "
              + ", ".join(str(path) for path in files), file=sys.stderr)
    for target, begin, end, block in jobs:
        current = target.read_text(encoding="utf-8")
        updated = splice(current, block, begin, end)
        if updated == current:
            continue
        if args.write:
            target.write_text(updated, encoding="utf-8", newline="\n")
            print(f"wrote {target.relative_to(ROOT)}")
        else:
            stale.append(target.relative_to(ROOT))

    if args.write:
        return 0

    if stale:
        print(
            f"{', '.join(str(path) for path in stale)} does not match the bundled fonts; "
            "run crates/ooxml-fonts/tools/extract_font_metrics.py --write",
            file=sys.stderr,
        )
        return 1
    print("metrics.py, kerning.py, faces-common.bin, faces-office.bin, faces-scripts.bin, face-names.tsv, "
          "cap-heights.tsv and reaches.tsv match the fonts")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
