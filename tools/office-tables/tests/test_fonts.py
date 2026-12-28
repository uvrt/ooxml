"""The font bundle, and the invariant that makes it worth having.

The bug these guard against is not a crash.  It is that layout was computed from one
face's advance widths and drawn with another's, and nothing anywhere said so: resvg
substitutes silently, so the output looked exactly like correct output.  Every test here
is really the same assertion from a different angle -- *we draw with what we measured
with, and where we cannot, we say so out loud*.

The ones here need only the tables, the font map and the bundle.
"""

from __future__ import annotations

from pathlib import Path

import pytest

from ooxml_common.fonts import (
    BUNDLED_FAMILIES,
    bundle_dir,
)
from ooxml_common.text.fontmap import (
    SUBSTITUTIONS,
    font_family_value,
    generic_family,
    metrics_for,
    substitution_for,
    typographic_family,
)
from ooxml_common.text.metrics import FROM_FILE, METRICS


def _bundle() -> Path:
    directory = bundle_dir()
    if directory is None:
        pytest.skip("ooxml-fonts is not importable; run `pip install -e ../ooxml-fonts`")
    return directory


# --------------------------------------------------------------------------------------
# The invariant
# --------------------------------------------------------------------------------------


def test_a_metric_compatible_substitute_is_also_what_we_measure_with():
    """The whole point, in one assertion.

    A substitution claiming metric compatibility must name the *same* family for drawing
    and for measuring.  If those two fields can differ while the flag is set, the flag
    means nothing and the silent-substitution bug is back.
    """
    for substitution in SUBSTITUTIONS.values():
        if substitution.metric_compatible:
            assert substitution.metrics == substitution.substitute, substitution.office


def test_every_substitution_points_at_a_family_we_can_draw():
    for substitution in SUBSTITUTIONS.values():
        assert substitution.substitute in BUNDLED_FAMILIES, substitution.office


def test_every_substitution_points_at_a_metrics_table_that_exists():
    """Or at a family the Rust core lays out from the font bundle's own files."""
    for substitution in SUBSTITUTIONS.values():
        assert substitution.metrics in METRICS or substitution.metrics in FROM_FILE, substitution.office


# --------------------------------------------------------------------------------------
# The other direction: a family we ship, named by a deck
# --------------------------------------------------------------------------------------
#
# The table was written from the Office side -- "a deck asked for Calibri, what do we
# draw?" -- and for a long time that was the only direction it worked in.  A family was a
# legal *input* only if some Office face happened to be spelled that way, so the five
# faces we ship, measure and draw with were names we did not recognise.  Every test below
# is the same assertion as the ones above, arriving from the other side: what we can draw,
# we can be asked for.

#: Names a deck may spell that must reach the bundle, beyond the bundled families
#: themselves.  Liberation 2.x is built from the Chrome OS core fonts, which is why
#: ``tools/install-fonts-debian.sh`` installs ``fonts-liberation2`` deliberately.
LIBERATION_ALIASES = {
    "Liberation Sans": "Arimo",
    "Liberation Serif": "Tinos",
    "Liberation Mono": "Cousine",
}


def test_a_bundled_family_is_named_first_in_its_own_font_stack():
    """A correct width behind a wrong ``font-family`` still renders wrong.

    resvg resolves per text chunk, so the two halves have to be checked separately: the
    measurement can be right while the stack sends the chunk somewhere else entirely.
    """
    for family in sorted(BUNDLED_FAMILIES):
        names = font_family_value([family]).split(", ")
        assert names[0].strip("'") == family, family
        assert names[-1] in ("sans-serif", "serif", "monospace"), family
    for alias, design in sorted(LIBERATION_ALIASES.items()):
        names = font_family_value([alias]).split(", ")
        assert names[0].strip("'") == alias, alias
        assert design in names, alias


def test_the_generic_behind_a_bundled_family_matches_its_design():
    """Nothing in "Tinos" or "Cousine" says serif or monospace, so guessing gets it wrong.

    It is the last resort in the stack, which is exactly where it matters: in ``system``
    mode a deck set in Tinos used to end its stack in ``sans-serif`` and degrade to
    resvg's sans default.
    """
    assert generic_family("Tinos") == "serif"
    assert generic_family("Caladea") == "serif"
    assert generic_family("Cousine") == "monospace"
    assert generic_family("Carlito") == "sans-serif"
    assert generic_family("Arimo") == "sans-serif"
    # Case-folded like every other lookup in the module.
    assert generic_family("cousine") == "monospace"
    # Hand-written, unlike the identity rows, so it needs a guard against drift: a ninth
    # bundled family would otherwise fall back to reading its name.
    from ooxml_common.text.fontmap import _BUNDLED_GENERICS

    assert set(_BUNDLED_GENERICS) == {family.lower() for family in BUNDLED_FAMILIES}


def test_a_family_name_resolves_however_the_deck_spells_it():
    """OOXML puts no constraint on the capitalisation of a ``typeface`` attribute.

    A name we fail to match does not fail loudly -- it becomes the 0.6 em guess -- so the
    lookup is deliberately forgiving.  Inner whitespace is deliberately *not* normalised;
    see ``_key``.
    """
    for spelling in ("carlito", "CARLITO", "Carlito ", " carlito"):
        assert metrics_for(spelling) is metrics_for("Carlito"), spelling
        # ...and the stack names the canonical spelling, so the chunk resolves.
        assert "Carlito" in font_family_value([spelling]).split(", ")


def test_every_family_we_can_draw_is_a_family_we_can_be_asked_for():
    """The invariant, stated once.  A ninth bundled family cannot ship without a row."""
    for family in BUNDLED_FAMILIES:
        substitution = substitution_for(family)
        assert substitution is not None, family
        assert substitution.substitute == family, family
        assert substitution.exact, family
        assert substitution.metrics in METRICS or family in FROM_FILE, family


#: Faces measured from one font and drawn with another, listed by name so that adding a
#: ninth is a deliberate act with a test to update rather than a quiet slide.
#:
#: Every one of them is proprietary with no metric-compatible clone, so there is nothing
#: we could ship that draws them correctly -- and measuring them with whatever we *can*
#: draw is worse than measuring them properly, because PowerPoint laid the deck out with
#: the real advances.  The four MS Japanese faces joined the list when ``sample.pptx``
#: showed what the alternative costs: MS PGothic is proportional (katakana 0.648-1.0 em)
#: and Noto Sans JP is not (uniformly 1.0), so its lines were measured up to a third too
#: wide and wrapped early.
#:
#: The thirteen fixed-pitch faces below joined for a different reason: not that no clone
#: exists, but that none is *needed*.  Their advance table is two constants -- half an em
#: and a full em -- so measuring them properly costs nothing at all, while what we draw
#: them with stays a compromise (Noto Sans JP for the CJK ones, Cousine for the Lucidas).
#: Consolas joined them the same way, when PowerPoint was measured laying a line out with
#: its 0.549805 em pitch (pptx2svg's ``tools/make_run_probe.py``); Cousine draws it 9.1%
#: wide.
DIVERGENT = {
    "Aptos", "Aptos Display", "Aptos Narrow", "Cambria",
    "MS Gothic", "MS ゴシック", "MS PGothic", "MS Pゴシック",
    "MS Mincho", "MS 明朝", "MS PMincho", "MS P明朝",
    "SimSun", "宋体", "NSimSun", "新宋体", "SimHei", "黑体",
    "KaiTi", "楷体", "FangSong", "仿宋",
    "MingLiU", "細明體", "MingLiU_HKSCS", "細明體_HKSCS",
    "BatangChe", "바탕체", "GulimChe", "굴림체",
    "DotumChe", "돋움체", "GungsuhChe", "궁서체",
    "Lucida Console", "Lucida Sans Typewriter", "Consolas",
}

#: Tables with no font behind them.  See the note on :data:`DIVERGENT`.
MEASURED_ONLY = {
    "Aptos", "Aptos Display", "Aptos Narrow", "Cambria",
    "ＭＳ ゴシック", "ＭＳ Ｐゴシック", "ＭＳ 明朝", "ＭＳ Ｐ明朝",
    "SimSun", "NSimSun", "SimHei", "KaiTi", "FangSong",
    "MingLiU", "MingLiU_HKSCS",
    "BatangChe", "GulimChe", "DotumChe", "GungsuhChe",
    "Lucida Console", "Lucida Sans Typewriter", "Consolas",
}


def test_measuring_and_drawing_diverge_only_where_it_is_declared():
    divergent = {
        substitution.office
        for substitution in SUBSTITUTIONS.values()
        if substitution.metrics != substitution.substitute
    }
    assert divergent == DIVERGENT


def test_metrics_tables_exist_only_for_families_we_ship_or_deliberately_measure():
    assert set(METRICS) == (set(BUNDLED_FAMILIES) - FROM_FILE) | MEASURED_ONLY
    assert FROM_FILE <= set(BUNDLED_FAMILIES)


def test_the_proportional_japanese_faces_are_measured_as_proportional():
    """The bug this catches: every kana measured at one em because the face is CJK.

    ``ＭＳ Ｐゴシック`` is proportional and ``ＭＳ ゴシック`` is not, from the same file --
    they are two faces inside ``msgothic.ttc``.  A generator that took face 0 for both
    would produce two identical tables and look perfectly healthy.
    """
    proportional = METRICS["ＭＳ Ｐゴシック"]
    monospaced = METRICS["ＭＳ ゴシック"]

    # A kanji is a full em in both; the katakana that gave the bug away are not.
    assert proportional.cjk_width == proportional.units_per_em
    assert proportional.widths["ト"] < 0.7 * proportional.units_per_em
    assert proportional.widths["、"] < 0.7 * proportional.units_per_em

    # The monospaced cut keeps every full-width kana at one em, so it stores no row for
    # them at all and falls through to cjk_width.
    assert "ト" not in monospaced.widths
    assert monospaced.cjk_width == monospaced.units_per_em


#: Metrics key -> the ``hhea`` lineGap of the Office face it stands for, in font units.
#: Read from the copies Office installs on the machine that generated the table; the whole
#: point of the column is that two of these disagree with the clone we draw with.
OFFICE_LINE_GAPS = {"Carlito": 0, "Arimo": 67, "Tinos": 0, "Cousine": 0}


def test_a_clone_carries_the_office_faces_line_gap_and_not_its_own():
    """The one column that is deliberately not read off the file we draw with.

    Arimo's own gap happens to equal Arial's, so it proves nothing on its own.  Tinos is
    the case: its ``hhea`` lineGap is 87 and ``times.ttf``'s is 0, and taking Tinos' would
    trade a 0.33 pt error on Arial for a 0.42 pt one on Times New Roman -- which is the
    trade ``resolve/chart.py`` used to record as unavoidable.
    """
    for key, gap in OFFICE_LINE_GAPS.items():
        assert METRICS[key].line_gap == gap, key
    # Stated as the negative too, because this is the assertion that has to survive
    # somebody "fixing" the extractor to read the bundled file.
    assert METRICS["Tinos"].line_gap == 0


#: The thirteen tables that cost the wheel nothing: ``(key, units_per_em, half, full)``.
#: Measured from the faces Office installs; ``crates/ooxml-fonts/tools/extract_font_metrics.py`` re-derives
#: and re-verifies them, and this is the shape of the result.  The two Lucidas and
#: Consolas are Latin-only, so their "full" column is the ``units_per_em`` non-answer the extractor
#: writes for a face with no glyph for its probe kanji.
FIXED_PITCH = {
    "ＭＳ ゴシック": (256, 128, 256),
    "ＭＳ 明朝": (256, 128, 256),
    "SimSun": (256, 128, 256),
    "NSimSun": (256, 128, 256),
    "SimHei": (256, 128, 256),
    "KaiTi": (256, 128, 256),
    "FangSong": (256, 128, 256),
    "MingLiU": (1024, 512, 1024),
    "MingLiU_HKSCS": (1024, 512, 1024),
    "BatangChe": (1024, 512, 1024),
    "GulimChe": (1024, 512, 1024),
    "DotumChe": (1024, 512, 1024),
    "GungsuhChe": (1024, 512, 1024),
    "Lucida Console": (2048, 1234, 2048),
    "Lucida Sans Typewriter": (2048, 1234, 2048),
    "Consolas": (2048, 1126, 2048),
}


@pytest.mark.parametrize("key", list(FIXED_PITCH))
def test_a_fixed_pitch_table_is_two_constants(key):
    """Half an em and a full em, and the rows are only what breaks that rule.

    This is what makes the thirteen free: an advance table that is two integers needs no
    font file behind it, which is why they could be added without enlarging the wheel by a
    byte.  The rows that survive are the typographic characters an East Asian design draws
    full-width although Unicode files them under Latin -- and every one of them is the
    *full* width, never a third value, which is the claim "fixed pitch" actually makes.
    """
    metrics = METRICS[key]
    units, half, full = FIXED_PITCH[key]
    assert (metrics.units_per_em, metrics.default_width, metrics.cjk_width) == (
        units, half, full
    )
    allowed = {half, full}
    odd = {char: w for char, w in metrics.widths.items() if w not in allowed}
    # Lucida Console draws the euro one unit wider than everything else -- a rounding
    # artefact in the file, kept because it is what the face says.
    assert odd == ({"€": 1235} if key == "Lucida Console" else {})


def test_the_localised_spellings_reach_the_same_tables():
    """A Chinese or Korean deck spells these in its own script, and a deck is what we index."""
    for latin, native in (
        ("SimSun", "宋体"), ("NSimSun", "新宋体"), ("SimHei", "黑体"),
        ("KaiTi", "楷体"), ("FangSong", "仿宋"), ("MingLiU", "細明體"),
        ("BatangChe", "바탕체"), ("GulimChe", "굴림체"),
        ("DotumChe", "돋움체"), ("GungsuhChe", "궁서체"),
    ):
        assert metrics_for(native) is METRICS[latin], native


# --------------------------------------------------------------------------------------
# The bundle on disk
# --------------------------------------------------------------------------------------


def test_every_declared_family_resolves_to_a_readable_file():
    """A wheel that declares nine families and ships none is the failure mode."""
    directory = _bundle()
    files = list(directory.glob("*.ttf"))
    assert files, f"no font files in {directory}"
    stems = " ".join(path.stem for path in files).replace(" ", "")
    for family in BUNDLED_FAMILIES:
        # File names drop the spaces ("NotoSansJP"), so compare without them.
        assert family.replace(" ", "") in stems, family
    for path in files:
        assert path.stat().st_size > 1024, path


def test_every_font_ships_its_licence():
    """SIL OFL 1.1 requires the licence to travel with the font."""
    directory = _bundle()
    licenses = directory.parent / "licenses"
    assert licenses.is_dir()
    for family in BUNDLED_FAMILIES:
        path = licenses / f"{family.replace(' ', '')}-OFL.txt"
        assert path.is_file(), path
        assert "SIL OPEN FONT LICENSE Version 1.1" in path.read_text(encoding="utf-8")


# --------------------------------------------------------------------------------------
# What the SVG asks for
# --------------------------------------------------------------------------------------


def test_a_superfamily_face_names_its_typographic_family_too():
    """resvg indexes by OpenType name ID 16, which a deck never spells.

    ``Aptos Display.ttf`` carries ID 1 "Aptos Display" but ID 16 "Aptos", and fontdb
    files it under the latter only -- measured, not assumed: with just that file loaded,
    resvg draws nothing for ``font-family="Aptos Display"``.  Without "Aptos" in the
    stack the request fell past every named face to the generic and drew ~10% wide.
    """
    value = font_family_value(["Aptos Display"])
    names = value.split(", ")
    assert names[0] == "'Aptos Display'"
    assert names[1] == "Aptos"


def test_typographic_family_strips_one_style_word_only():
    assert typographic_family("Calibri Light") == "Calibri"
    assert typographic_family("Open Sans SemiBold") == "Open Sans"
    assert typographic_family("\u6e38\u30b4\u30b7\u30c3\u30af Light") == "\u6e38\u30b4\u30b7\u30c3\u30af"
    # Not a style word, and a real family in its own right: Aptos Narrow's own ID 16 is
    # "Aptos Narrow", so inventing a fallback to "Aptos" would be wrong.
    assert typographic_family("Aptos Narrow") is None
    assert typographic_family("Calibri") is None
    # A different glyph set rather than a weight -- see _TYPOGRAPHIC_STYLE_WORDS.
    assert typographic_family("Hoefler Text Ornaments") is None


# --------------------------------------------------------------------------------------
# Kerning
# --------------------------------------------------------------------------------------


def test_the_kern_pairs_are_the_ones_the_font_file_carries():
    """The three Noto Sans JP pairs the defect was first measured on.

    Read out of the shipped file's GPOS table and confirmed against the pen origins in
    PowerPoint's own export of ``sample-cjk.pptx``; they are quoted in ROADMAP.md and in
    ``text/kerning.py``, so a table that lost them would leave three documents describing
    a fourth thing.
    """
    table = METRICS["Noto Sans JP"].kerning
    assert table is not None
    assert table.adjustment("キ", "ス") == -30
    assert table.adjustment("ン", "プ") == -30
    assert table.adjustment("ト", "、") == -20
    # No face in this table kerns an ideograph; cjk_width remains their whole story.
    assert table.adjustment("東", "京") == 0


def test_a_face_that_does_not_kern_carries_no_table_at_all():
    """Monospace and full-width designs do not kern, and that is a fact about them.

    Storing an empty table for the fourteen would say the generator looked and found
    nothing; ``None`` says the same thing in the field the measurer already tests.
    """
    for family in ("Courier New", "ＭＳ ゴシック", "SimSun",
                   "Lucida Console"):
        assert metrics_for(family).kerning is None, family
    for family in ("Calibri", "Arial", "Cambria", "Aptos", "Noto Sans JP"):
        assert metrics_for(family).kerning is not None, family


def test_the_bold_cut_has_its_own_kern_pairs():
    """Bold kerning follows bold widths: a different cut is a different design.

    Not a scaled copy of the upright table -- Caladea's bold carries 11,883 pairs against
    the upright's 9,606.
    """
    for family in ("Calibri", "Cambria", "Noto Sans JP"):
        table = metrics_for(family).kerning
        assert table.bold_left, family
        assert table.bold_matrix != table.matrix, family
