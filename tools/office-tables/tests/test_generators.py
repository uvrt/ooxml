"""The generators that write the measured and compiled tables hold them to their
sources: ``crates/ooxml-fonts/tools/extract_font_metrics.py`` (``text/metrics.py``,
``text/kerning.py`` and the font crate's data) and
``crates/ooxml-drawingml/tools/derive_preset_geometry.py`` (``drawingml/preset_specs.py``
and ``drawingml/presets.py``)."""

from __future__ import annotations

import importlib.util
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

from office_tables.drawingml.preset_specs import PRESET_SPECS

REPO = Path(__file__).resolve().parents[3]
METRICS_TOOL = REPO / "crates/ooxml-fonts/tools/extract_font_metrics.py"
PRESET_TOOL = REPO / "crates/ooxml-drawingml/tools/derive_preset_geometry.py"


def test_metrics_table_still_matches_the_bundled_fonts():
    """Re-derives the tables and fails on drift.  This is the guard, not the docstring."""
    pytest.importorskip("fontTools", reason="fontTools is not installed")
    result = subprocess.run(
        [sys.executable, str(METRICS_TOOL), "--check"],
        capture_output=True,
        text=True,
    )
    assert result.returncode == 0, result.stdout + result.stderr


def _metrics_tool():
    sys.path.insert(0, str(METRICS_TOOL.parent))  # font_profile, which it imports
    spec = importlib.util.spec_from_file_location("extract_font_metrics", METRICS_TOOL)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


#: A made-up collection, its fonts in an order no reader may trust: style, weight class, width
#: class, ``fsSelection`` and the advance of "A".
MADE_UP_CUTS = (("Condensed", 400, 3, 0x40, 400), ("Bold", 700, 5, 0x20, 700), ("Regular", 400, 5, 0x40, 600),
                ("Italic", 400, 5, 0x01, 550), ("Bold Italic", 700, 5, 0x21, 650))


@pytest.fixture
def made_up_collection(tmp_path):
    pytest.importorskip("fontTools", reason="fontTools is not installed")
    from fontTools.fontBuilder import FontBuilder
    from fontTools.ttLib import TTCollection
    from fontTools.ttLib.tables._g_l_y_f import Glyph

    collection = TTCollection()
    for style, weight, width, selection, advance in MADE_UP_CUTS:
        font = FontBuilder(1000)
        font.setupGlyphOrder([".notdef", "A"])
        font.setupCharacterMap({0x41: "A"})
        font.setupGlyf({".notdef": Glyph(), "A": Glyph()})
        font.setupHorizontalMetrics({".notdef": (500, 0), "A": (advance, 0)})
        font.setupHorizontalHeader(ascent=800, descent=-200)
        font.setupNameTable({"familyName": "Made Up", "styleName": style, "psName": "MadeUp-" + style.replace(" ", "")})
        font.setupOS2(usWeightClass=weight, usWidthClass=width, fsSelection=selection)
        font.setupPost()
        collection.fonts.append(font.font)
    path = tmp_path / "MadeUp.ttc"
    collection.save(path)
    return path


def test_a_collections_font_is_picked_by_family_and_style(made_up_collection):
    tool = _metrics_tool()
    for style, *_, advance in MADE_UP_CUTS:
        index = tool.observed_index(made_up_collection, {"gdi_family": "Made Up", "gdi_style": style})
        assert tool._open(made_up_collection, None, index)["hmtx"]["A"][0] == advance, style
    for family, style in (("Made Up", "Light"), ("Another", "Regular")):
        with pytest.raises(SystemExit, match="no font of this collection"):
            tool.observed_index(made_up_collection, {"gdi_family": family, "gdi_style": style})


def test_each_cut_of_a_collection_is_measured_from_its_own_font(made_up_collection, monkeypatch):
    tool = _metrics_tool()
    rows = [(0, made_up_collection, {"family": "Made Up", "subfamily": style, "gdi_family": "Made Up",
                                     "gdi_style": style, "version": "1"}) for style, *_ in MADE_UP_CUTS]
    monkeypatch.setattr(tool, "observed_files", lambda: rows)
    monkeypatch.setattr(tool, "OFFICE_FACES", {"Made Up": "made up"})
    import font_profile

    monkeypatch.setattr(font_profile, "load_profile", lambda: None)
    face = tool.read_face(*tool.office_face_files()["Made Up"])
    assert (face["widths"]["A"], face["bold_widths"]["A"]) == (600, 700)
    cuts = tool.read_italics(tool.italic_sources("Made Up")[0])
    assert {cut: found["widths"]["A"] for cut, found in cuts.items()} == {"italic": 550, "bold_italic": 650}
    assert {style: index for style, (_, index, _) in tool._script_sources()["Made Up"].items()} == {"regular": 2, "bold": 1}


def test_windows_advances_go_before_the_ones_read_here(monkeypatch):
    tool = _metrics_tool()
    stated = {("Made Up", "regular"): (1000, {"A": 610}), ("Made Up", "bold"): (1000, {"B": 710})}
    monkeypatch.setattr(tool, "_windows_advances", lambda: stated)
    face = {"units_per_em": 1000, "widths": {"A": 600, "a": 500}, "bold_widths": {"A": 700, "B": 700, "a": 520}}
    answer = tool._with_windows_widths("Made Up", "bold", face)
    assert answer["widths"] == {"A": 610, "a": 500}
    assert answer["bold_widths"] == {"A": 700, "B": 710, "a": 520}
    assert (answer["default_width"], answer["bold_default_width"]) == (500, 520)
    # no bold of its own: the regular's letters, made bolder
    assert tool._with_windows_widths("Made Up", "regular", face)["bold_widths"]["A"] == 610
    with pytest.raises(SystemExit, match="units per em"):
        tool.windows_widths("Made Up", "regular", {"A": 1200}, 2048)


def test_windows_adds_characters_the_file_read_here_lacks(monkeypatch):
    tool = _metrics_tool()
    monkeypatch.setattr(tool, "_windows_advances", lambda: {("Made Up", "added"): (1000, {"\u25c6": 830})})
    assert tool.windows_added("Made Up", {"A"}, 1000) == {"\u25c6": 830}
    assert tool.windows_added("Another", {"A"}, 1000) == {}
    with pytest.raises(SystemExit, match="here too"):
        tool.windows_added("Made Up", {"\u25c6"}, 1000)
    with pytest.raises(SystemExit, match="units per em"):
        tool.windows_added("Made Up", {"A"}, 2048)


def test_of_the_characters_a_glyph_serves_the_last_kerns_on_windows(tmp_path):
    pytest.importorskip("fontTools", reason="fontTools is not installed")
    from fontTools.fontBuilder import FontBuilder
    from fontTools.ttLib import newTable
    from fontTools.ttLib.tables._g_l_y_f import Glyph
    from fontTools.ttLib.tables._k_e_r_n import KernTable_format_0

    glyphs = [".notdef", "space", "T", "hyphen", "semicolon", "o"]
    font = FontBuilder(1000)
    font.setupGlyphOrder(glyphs)
    font.setupCharacterMap({0x20: "space", 0xA0: "space", 0x54: "T", 0x2D: "hyphen", 0xAD: "hyphen", 0x2010: "hyphen",
                            0x3B: "semicolon", 0x37E: "semicolon", 0x6F: "o", 0x43E: "o"})
    font.setupGlyf({name: Glyph() for name in glyphs})
    font.setupHorizontalMetrics({name: (500, 0) for name in glyphs})
    font.setupHorizontalHeader(ascent=800, descent=-200)
    font.setupOS2()
    font.setupPost()
    table = KernTable_format_0()
    table.coverage, table.format, table.version, table.tupleIndex = 1, 0, 0, None
    table.kernTable = {("T", "hyphen"): -80, ("T", "space"): -20, ("semicolon", "T"): -30, ("T", "o"): 0}
    font.font["kern"] = newTable("kern")
    font.font["kern"].version, font.font["kern"].kernTables = 0, [table]
    path = tmp_path / "MadeUp.ttf"
    font.save(path)
    # the space kerns, and as it the no-break space; "o" is in no pair that moves anything
    assert _metrics_tool().read_unkerned({"regular": (path, 0)}) == {"regular": [0x2D, 0x3B, 0xAD]}


def test_a_face_gets_windows_kerning_beside_its_own_or_keeps_the_packed(monkeypatch):
    tool = _metrics_tool()
    rows = ["face\tMade Up\t1000\t800", "legacy-kern-left\tMade Up\t54"]
    monkeypatch.setattr(tool, "_legacy_files", lambda key: {"regular": ("", 0), "bold": ("", 0)})
    monkeypatch.setattr(tool, "_windows_pairs", lambda: {("Made Up", "bold"): ["1000", "54 41,c1", "6f", "1:1:-80 2:1:-10"]})
    measured = {("unkerned", "Made Up"): {"regular": [0x2D, 0x3B], "bold": [0x2D]}}
    added = ["unkerned\tMade Up\t2d,3b\t\t\t", "windows-bold-kern-left\tMade Up\t54\t41,c1",
             "windows-bold-kern-right\tMade Up\t6f", "windows-bold-kern-cells\tMade Up\t1:1:-80 2:1:-10"]
    assert tool.with_windows_kerning("Made Up", rows, None, measured) == rows + added
    monkeypatch.setattr(tool, "_windows_pairs", lambda: {("Made Up", "bold"): ["2048", "54", "6f", "1:1:-80"]})
    with pytest.raises(SystemExit, match="units per em"):
        tool.with_windows_kerning("Made Up", rows, None, measured)
    monkeypatch.setattr(tool, "_legacy_files", lambda key: None)  # its files are not on this Mac: the packed row
    monkeypatch.setattr(tool, "_windows_pairs", lambda: {("Made Up", "italic"): ["unkerned", "28,29"]})
    kept = tool.with_windows_kerning("Made Up", rows, [*rows, *added], None)
    assert kept == [*rows, "unkerned\tMade Up\t2d,3b\t\t28,29\t"]


def test_the_local_profile_takes_the_normal_width_and_names_the_font(made_up_collection, monkeypatch):
    tool = _metrics_tool()
    import font_profile

    monkeypatch.setattr(font_profile, "LICENSED_FONT_DIRECTORIES", (str(made_up_collection.parent),))
    styles = font_profile.scan_licensed_fonts()["Made Up"]
    picked = {style: tool.profile_index(entry) for style, entry in styles.items()}
    assert picked == {"regular": 2, "bold": 1, "italic": 3, "bolditalic": 4}


def _preset_tool():
    spec = importlib.util.spec_from_file_location("derive_preset_geometry", PRESET_TOOL)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_the_generated_preset_table_holds_exactly_what_the_tool_was_asked_for():
    tool = _preset_tool()
    assert sorted(PRESET_SPECS) == sorted(tool.SPEC_DRIVEN)
    assert len(tool.SPEC_DRIVEN) == len(set(tool.SPEC_DRIVEN)), "duplicate in SPEC_DRIVEN"


def test_the_generated_preset_table_records_the_source_it_was_compiled_from():
    """A shape that looks wrong gets diffed against the spec, so the file has to say
    which edition it came from -- and that has to be the edition the tool accepts."""
    tool = _preset_tool()
    source = Path(importlib.util.find_spec("office_tables.drawingml.preset_specs").origin)
    assert tool.SOURCE_SHA256["presetShapeDefinitions.xml"] in source.read_text(encoding="utf-8")


#: The crates whose ``data/generate.py`` writes their tables from this folder's.
CRATES = ("ooxml-drawingml", "ooxml-fonts", "ooxml-render", "ooxml-style-names")


@pytest.mark.parametrize("crate", CRATES)
def test_a_crates_tables_are_what_its_generator_writes(crate, tmp_path):
    """Run as a person runs it, from a copy whose only neighbours are what it reads, with no
    installed package in reach (``-I``): every file it writes is the checked-in one."""
    data = tmp_path / "crates" / crate / "data"
    data.mkdir(parents=True)
    shutil.copy(REPO / "crates" / crate / "data" / "generate.py", data)
    shutil.copytree(REPO / "tools/office-tables/office_tables", tmp_path / "tools/office-tables/office_tables")
    bundle = tmp_path / "python/ooxml-fonts/src/ooxml_fonts"
    bundle.mkdir(parents=True)
    shutil.copy(REPO / "python/ooxml-fonts/src/ooxml_fonts/__init__.py", bundle)
    subprocess.run([sys.executable, "-I", str(data / "generate.py")], check=True)
    written = sorted(path.name for path in data.iterdir() if path.name != "generate.py")
    assert written
    for name in written:
        # universal newlines: a Windows checkout may have CRLF
        assert ((data / name).read_text(encoding="utf-8")
                == (REPO / "crates" / crate / "data" / name).read_text(encoding="utf-8")), name
