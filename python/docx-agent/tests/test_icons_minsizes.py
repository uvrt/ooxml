"""Round 17, P6: an icon from the application's asset catalogue, inline or floating, tinted
as Word draws a recoloured SVG (measured: agent-work feedback-round17/measurements-B.md), and
the application's minimum text sizes by kind, which check and the writers both read.
Made-up icons and documents.  Word's own SVG picture, measured again for R136a, and Word's reading of
ours: crates/ooxml-oracle/word/observations/svg-pictures-word.json."""

from __future__ import annotations

import io
import json
import re
import struct
import zipfile

import pytest

from ooxml_edit.tools import FolderCatalogue, Toolbox
from layout_reads import ids_of, table_ids

from docx_agent.tools import FORMAT, GROUPS, TOOLS, docx_format
import word_docs

ICON = (b'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">'
        b'<circle cx="12" cy="12" r="10" fill="#000000"/><path fill="#FFFFFF" d="M11 6h2v8h-2zM11 16h2v2h-2z"/>'
        b'</svg>')
WIDE = b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><rect width="40" height="20"/></svg>'
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
WP = "{http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing}"
A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"


@pytest.fixture(scope="module")
def box():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS) as toolbox:
        yield toolbox


def _parts(session, doc: str) -> dict[str, bytes]:
    with zipfile.ZipFile(io.BytesIO(word_docs.saved(session, doc))) as archive:
        return {name: archive.read(name) for name in archive.namelist()}


def _blank(box) -> tuple[object, str, str]:
    session = box.session()
    d = session.open(word_docs.blank(), "icons.docx")
    first = ids_of(session, d)[0]
    assert box.dispatch(session, "word_set_text", {"doc": d, "target": first, "text": "Icon: "}).ok
    return session, d, first


def _picture(box, session, d: str, at: str, image: bytes, **arguments):
    blob = session.add_blob(image, "picture.svg" if image.lstrip().startswith(b"<") else "picture.png")
    return box.dispatch(session, "word_drawings", {"doc": d, "action": "insert_picture", "image": blob, "at": at,
                                                   **arguments})


def _size(session, d: str, drawing: str) -> tuple[float, float]:
    """A drawing's extent, in points."""
    root = word_docs.tree(word_docs.saved(session, d))
    frame = next(p for p in root.iter(WP + "docPr") if p.get("id") == drawing.partition(":")[2]).getparent()
    extent = frame.find(WP + "extent")
    return int(extent.get("cx")) / 12700, int(extent.get("cy")) / 12700


def _theme_colour(session, d: str, name: str) -> str:
    root = word_docs.tree(word_docs.saved(session, d), "word/theme/theme1.xml")
    return next(root.iter(A + name)).find(A + "srgbClr").get("val")


# -- an SVG picture, tinted ----------------------------------------------------------------------


def test_an_svg_picture_is_stored_as_word_stores_one(box):
    session, d, first = _blank(box)
    made = _picture(box, session, d, f"{first}@6", ICON, alt_text="A made-up icon")
    assert made.ok, made.to_json()
    assert _size(session, d, made.data["id"]) == (18.0, 18.0)          # 24 px at 96 dpi, as Word places it
    parts = _parts(session, d)
    media = sorted(n for n in parts if n.startswith("word/media/"))
    assert [n.rsplit(".", 1)[1] for n in media] == ["png", "svg"]
    svg_name = next(n for n in media if n.endswith(".svg"))
    png_name = next(n for n in media if n.endswith(".png"))
    assert parts[svg_name] == ICON
    assert struct.unpack(">II", parts[png_name][16:24]) == (48, 48)   # twice its size
    assert b'<Default Extension="svg" ContentType="image/svg+xml"/>' in parts["[Content_Types].xml"]
    xml = parts["word/document.xml"].decode()
    assert re.search(r'<wp:docPr id="\d+" name="Graphic \d+"', xml)
    assert '<a:ext uri="{96DAC541-7B7A-43D3-8B79-37D633B846F1}"><asvg:svgBlip' in xml
    rels = parts["word/_rels/document.xml.rels"].decode()
    assert re.search(r'Type="[^"]+/relationships/image" Target="media/[^"]+\.svg"', rels)
    assert word_docs.validation(box, session, d)["new"] == []
    wide = _picture(box, session, d, f"{first}@0", WIDE, width=20, alt_text="A bar")
    assert wide.ok and _size(session, d, wide.data["id"]) == (20.0, 10.0)


def test_a_tint_is_a_theme_colour_with_its_class_or_a_hex_colour(box):
    session, d, first = _blank(box)
    assert _picture(box, session, d, f"{first}@6", ICON, width=12, alt_text="Icon", color="accent2").ok
    svg = next(v for k, v in _parts(session, d).items() if k.endswith(".svg")).decode()
    accent2 = _theme_colour(session, d, "accent2")
    assert f".MsftOfcThm_Accent2_Fill_v2 {{\n fill:#{accent2}; \n}}" in svg
    assert svg.count('class="MsftOfcThm_Accent2_Fill_v2"') == 2 and svg.count(f'fill="#{accent2}"') == 2
    session, d, first = _blank(box)
    assert _picture(box, session, d, f"{first}@6", ICON, alt_text="Icon", color="1f4e79").ok
    svg = next(v for k, v in _parts(session, d).items() if k.endswith(".svg")).decode()
    assert "MsftOfcThm" not in svg and svg.count('fill="#1F4E79"') == 2
    session, d, first = _blank(box)
    assert _picture(box, session, d, f"{first}@6", ICON, alt_text="Icon", color="Text 1").ok
    assert "MsftOfcThm_Text1_Fill_v2" in next(v for k, v in _parts(session, d).items() if k.endswith(".svg")).decode()


def test_what_cannot_be_tinted_or_read_is_refused(box):
    from test_tools_word import png as make_png

    session, d, first = _blank(box)
    for image, arguments, said in (
            (make_png(), {"color": "accent1"}, "only an SVG picture can be tinted"),
            (ICON, {"color": "purple-ish"}, "or RRGGBB"),
            (b'<!DOCTYPE svg><svg xmlns="http://www.w3.org/2000/svg"/>', {}, "document type"),
            (b'<svg xmlns="http://www.w3.org/2000/svg"><rect/></svg>', {}, "states no size")):
        refused = _picture(box, session, d, f"{first}@0", image, alt_text="x", **arguments)
        assert not refused.ok and said in refused.error.message, refused.to_json()


def test_an_svg_that_cannot_be_read_is_refused_and_a_tint_on_it_too(box):
    """R136: an SVG read as untrusted data (docx-agent 0.1's refusals), with a tint or without:
    the tint is read first, then the SVG (docx-agent 0.1's order)."""
    session, d, first = _blank(box)
    for image, said in ((b'<!DOCTYPE svg><svg xmlns="http://www.w3.org/2000/svg"/>', "document type"),
                        (b'<svg xmlns="http://www.w3.org/2000/svg"><rect/></svg>', "states no size")):
        for arguments in ({}, {"color": "accent2"}):
            refused = _picture(box, session, d, f"{first}@0", image, alt_text="x", **arguments)
            assert not refused.ok and said in refused.error.message, refused.to_json()
    sizeless = b'<svg xmlns="http://www.w3.org/2000/svg"><rect/></svg>'
    refused = _picture(box, session, d, f"{first}@0", sizeless, alt_text="x", color="nope")
    assert not refused.ok and refused.error.field == "color" and "or RRGGBB" in refused.error.message


# -- the catalogue ---------------------------------------------------------------------------------


@pytest.fixture
def icons(tmp_path):
    folder = tmp_path / "icons"
    (folder / "icon").mkdir(parents=True)
    (folder / "icon" / "alert-circle.svg").write_bytes(ICON)
    (folder / "index.json").write_text(json.dumps([
        {"id": "icon/alert-circle", "file": "icon/alert-circle.svg", "name": "Alert circle",
         "keywords": ["alert", "warning", "circle"]}]))
    return FolderCatalogue(folder)


def test_without_a_catalogue_nothing_is_sent_for_it():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS) as box:
        names = {d["name"]: d for d in box.definitions("anthropic", defer=False)}
    assert "word_find_asset" not in names
    assert "asset" not in names["word_drawings"]["input_schema"]["properties"]
    assert "color" in names["word_drawings"]["input_schema"]["properties"]


def test_a_catalogue_is_a_folder_or_a_folder_catalogue(icons, tmp_path):
    """R136: the Rust host reads the catalogue itself: a folder's path or an ooxml_edit
    ``FolderCatalogue``; an application's own object is refused, naming what is taken."""
    assert docx_format(assets=icons).host.assets == (str(icons.folder), str(icons.index))
    assert docx_format(assets=icons.folder).host.assets == (str(icons.folder), None)

    class Mine:
        def search(self, query, limit):
            return []

        def get(self, asset_id):
            raise KeyError(asset_id)

    with pytest.raises(ValueError, match="a folder with its index.*FolderCatalogue; not Mine"):
        docx_format(assets=Mine())
    with pytest.raises(ValueError, match="no index.json or index.csv"):
        with Toolbox(TOOLS, formats=[docx_format(assets=tmp_path)], groups=GROUPS) as box:
            box.session()


def test_an_icon_from_the_catalogue_in_a_cell_and_floating(icons):
    """R136, docx-agent 0.1's catalogue test: the definitions with a catalogue, word_find_asset,
    an asset placed in a cell by the team's call as written (size_pt read as width; its text for
    screen readers from its id), tinted, floating, and the refusals."""
    with Toolbox(TOOLS, formats=[docx_format(assets=icons)], groups=GROUPS) as box:
        names = {d["name"]: d for d in box.definitions("anthropic", defer=False)}
        assert "asset" in names["word_drawings"]["input_schema"]["properties"] and "word_find_asset" in names
        assert "or catalogue asset" in names["word_drawings"]["description"]
        session = box.session()
        d = session.open(word_docs.with_body('<w:p/>'), "icons.docx")
        assert box.dispatch(session, "word_insert_markdown", {"doc": d, "at": "end",
                                                              "markdown": "| Item | Note |\n| --- | --- |\n| One | a |"}).ok
        table = table_ids(box, session, d)[0]
        found = box.dispatch(session, "word_find_asset", {"query": "warning"})
        assert found.ok and found.data == {"assets": [{"id": "icon/alert-circle", "name": "Alert circle",
                                                       "keywords": ["alert", "warning", "circle"]}]}
        assert found.summary == "1 asset(s): icon/alert-circle"
        # round 77: the search in a read_batch and before a batch's change, answered as alone
        search = {"tool": "word_find_asset", "arguments": {"query": "warning"}}
        read = box.dispatch(session, "read_batch", {"ops": [search]})
        assert read.ok and read.data["ops"][0]["data"] == found.data, read.to_json()
        both = box.dispatch(session, "batch", {"ops": [search, {"tool": "word_insert_markdown", "arguments": {
            "doc": d, "at": "end", "markdown": "After the search."}}]})
        assert both.ok and both.data["ops"][0]["data"] == found.data, both.to_json()
        result = box.dispatch(session, "word_drawings", {
            "doc": d, "action": "insert_picture", "asset": "icon/alert-circle", "at": f"{table}/c1,0", "size_pt": 12,
            "color": "accent2"})
        assert result.ok, result.error and result.error.to_json()
        assert _size(session, d, result.data["id"]) == (12.0, 12.0)
        root = word_docs.tree(word_docs.saved(session, d))
        frame = next(p for p in root.iter(WP + "docPr") if p.get("id") == result.data["id"].partition(":")[2])
        assert frame.get("descr") == "alert circle"
        floating = box.dispatch(session, "word_drawings", {
            "doc": d, "action": "insert_picture", "asset": "icon/alert-circle", "at": f"{table}/c1,1",
            "width": 24, "wrap": "square", "align": "right", "alt_text": "Warning"})
        assert floating.ok, floating.to_json()
        svgs = [v.decode() for k, v in _parts(session, d).items() if k.endswith(".svg")]
        assert len(svgs) == 2 and sum("MsftOfcThm_Accent2_Fill_v2" in v for v in svgs) == 1, svgs
        refused = box.dispatch(session, "word_drawings", {"doc": d, "action": "insert_picture",
                                                          "at": f"{table}/c1,0", "asset": "icon/none"})
        assert not refused.ok and refused.error.field == "asset" and refused.error.code == "not_found"
        assert "find ids with word_find_asset" in refused.error.message
        refused = box.dispatch(session, "word_drawings", {"doc": d, "action": "insert_picture",
                                                          "at": f"{table}/c1,0", "asset": "icon/alert-circle",
                                                          "color": "x"})
        assert not refused.ok and refused.error.field == "color"
        assert word_docs.validation(box, session, d)["new"] == []


def test_the_rust_host_reads_a_folder_as_ooxml_edit_reads_it(tmp_path):
    """The Rust host and ooxml-edit read one catalogue format (docx-agent takes ooxml-edit's as
    its assets setting): the same folder -- names, keywords from JSON lists and from strings, a CSV
    index, a missing file, a file that is no image -- gives the same searches and the same
    bytes and types."""
    from test_tools_word import png as make_png

    for kind in ("json", "csv"):
        folder = tmp_path / kind
        (folder / "icons").mkdir(parents=True)
        (folder / "icons" / "arrow-up.svg").write_bytes(ICON)
        (folder / "icons" / "arrows.png").write_bytes(make_png())
        (folder / "notes.txt").write_text("words")
        rows = [("arrow-up", "icons/arrow-up.svg", "Arrow up", "arrow;up;increase"),
                ("arrows", "icons/arrows.png", "arrows", "move,arrows"),
                ("", "icons/sparrow.svg", "Bird", "sparrow"),
                ("readme", "notes.txt", "Straße", "")]
        if kind == "json":
            (folder / "index.json").write_text(json.dumps({"assets": [
                {"id": i, "file": f, "name": n, "keywords": k.replace(",", ";").split(";") if k else []}
                for i, f, n, k in rows]}))
        else:
            (folder / "index.csv").write_text("id,file,name,keywords\n" + "".join(
                f'{i},{f},{n},"{k}"\n' for i, f, n, k in rows))
        python = FolderCatalogue(folder)
        with Toolbox(TOOLS, formats=[docx_format(assets=python)], groups=GROUPS) as box:
            session = box.session()
            for query in ("arrow", "ARROW up", "ar", "row", "move", "strasse", "bird", "", "nothing"):
                for limit in (1, 10):
                    rust = box.dispatch(session, "word_find_asset", {"query": query, "limit": limit})
                    assert rust.ok, rust.to_json()
                    # (the tool also gives partial matches, after these; FolderCatalogue.search does not)
                    whole = [a for a in rust.data["assets"] if "matched" not in a]
                    assert whole == [a.to_json() for a in python.search(query, limit)], (kind, query)
            d = session.open(word_docs.blank(), "assets.docx")
            first = ids_of(session, d)[0]
            for asset in ("arrow-up", "arrows"):
                data, mime = python.get(asset)
                made = box.dispatch(session, "word_drawings", {"doc": d, "action": "insert_picture",
                                                               "asset": asset, "at": f"{first}@0"})
                assert made.ok, made.to_json()
                media = _parts(session, d)
                extension = "svg" if mime == "image/svg+xml" else "png"
                assert data in [v for k, v in media.items() if k.endswith("." + extension)], asset
            for asset, code in (("sparrow", "refused"), ("readme", "invalid_arguments"), ("nope", "not_found")):
                refused = box.dispatch(session, "word_drawings", {"doc": d, "action": "insert_picture",
                                                                  "asset": asset, "at": f"{first}@0"})
                assert not refused.ok and refused.error.code == code, refused.to_json()
                if asset == "readme":
                    assert refused.error.message == f"asset 'readme' is {python.get('readme')[1]}, not an image"
                if asset == "sparrow":
                    with pytest.raises(FileNotFoundError) as missing:
                        python.get(asset)
                    assert refused.error.message == f"the asset catalogue failed on 'sparrow': {missing.value}"


def test_an_icon_in_a_cell_tinted_and_floating(box):
    """The catalogue's icon given as a blob: in a cell, tinted, and floating beside it."""
    session = box.session()
    d = session.open(word_docs.with_body('<w:p/>'), "icons.docx")
    assert box.dispatch(session, "word_insert_markdown", {"doc": d, "at": "end",
                                                          "markdown": "| Item | Note |\n| --- | --- |\n| One | a |"}).ok
    table = table_ids(box, session, d)[0]
    result = _picture(box, session, d, f"{table}/c1,0", ICON, width=12, color="accent2", alt_text="alert circle")
    assert result.ok, result.error and result.error.to_json()
    assert _size(session, d, result.data["id"]) == (12.0, 12.0)
    svg = next(v for k, v in _parts(session, d).items() if k.endswith(".svg")).decode()
    assert "MsftOfcThm_Accent2_Fill_v2" in svg
    floating = _picture(box, session, d, f"{table}/c1,1", ICON, width=24, wrap="square", align="right",
                        alt_text="Warning")
    assert floating.ok, floating.to_json()
    root = word_docs.tree(word_docs.saved(session, d))
    frame = next(p for p in root.iter(WP + "docPr") if p.get("id") == floating.data["id"].partition(":")[2])
    assert frame.getparent().tag == WP + "anchor"
    refused = _picture(box, session, d, f"{table}/c1,0", ICON, color="x", alt_text="x")
    assert not refused.ok and refused.error.field == "color"
    assert word_docs.validation(box, session, d)["new"] == []


# -- minimum text sizes by kind -------------------------------------------------------------------


def test_the_setting_is_read_once_for_everything():
    docx_format(min_text_size=9)
    docx_format(min_text_size={"table": 8, "caption": None})
    for bad in ({"chart": 9}, {}, 0, "9", True, {"slides": 10}):
        with pytest.raises(ValueError):
            docx_format(min_text_size=bad)


def _box_session(box, markdown: str):
    session = box.session()
    d = session.open(word_docs.blank(), "sizes.docx")
    result = box.dispatch(session, "word_insert_markdown", {"doc": d, "at": "end", "markdown": markdown})
    assert result.ok, result.error and result.error.to_json()
    return session, d, result


def test_writers_and_check_report_text_below_its_kinds_minimum():
    markdown = "Body text.\n\n| Item | Note |\n| --- | --- |\n| One | a |"
    with Toolbox(TOOLS, formats=[docx_format(min_text_size={"table": 30})], groups=GROUPS) as box:
        session, d, result = _box_session(box, markdown)
        small = result.data["small_text"]
        assert small and {e["kind"] for e in small} == {"table"} and all(e["min"] == 30 for e in small)
        assert any(w.startswith("small_text:") for w in result.warnings)
        checked = box.dispatch(session, "check", {"doc": d, "include": ["layout"]})
        assert checked.ok, checked.to_json()
        layout = checked.data["layout"]
        assert layout["small_text"] and {e["kind"] for e in layout["small_text"]} == {"table"}
        assert all(e["min"] == 30 for e in layout["small_text"])
        # The same paragraphs, whichever reads it.
        assert {e["para"] for e in layout["small_text"]} == {e["para"] for e in small}
    # A caption has a minimum of its own.
    with Toolbox(TOOLS, formats=[docx_format(min_text_size={"caption": 30})], groups=GROUPS) as box:
        session, d, result = _box_session(box, "Body text.")
        assert "small_text" not in result.data
        body = next(p for p, text in word_docs.paragraphs(session, d) if text == "Body text.")
        assert box.dispatch(session, "word_fields", {"doc": d, "action": "insert_caption", "after": body,
                                                     "label": "Table", "text": "Made-up items"}).ok
        found = box.dispatch(session, "check", {"doc": d, "include": ["layout"]}).data["layout"]["small_text"]
        assert [e["kind"] for e in found] == ["caption"]


def test_without_the_setting_nothing_changes():
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS) as box:
        session, d, result = _box_session(box, "Body text.\n\n| a | b |\n| --- | --- |\n| 1 | 2 |")
        assert "small_text" not in result.data and not any(w.startswith("small_text") for w in result.warnings)
        layout = box.dispatch(session, "check", {"doc": d, "include": ["layout"]}).data["layout"]
        assert "small_text" not in layout
        # check's own min_size is one number for every kind, as before: no "min" per entry.
        numbered = box.dispatch(session, "check", {"doc": d, "min_size": 30}).data["layout"]["small_text"]
        assert numbered and all("min" not in e for e in numbered)


def test_pictures_in_markdown_by_blob_asset_and_as_svg(icons):
    """R136b: word_insert_markdown places a picture with its text in one call -- an image blob by
    handle or name (docx-agent 0.1), a catalogue asset (``asset:<id>``) and an SVG (new beyond
    0.1) -- at its natural size capped to the text width, named by its title or Picture N."""
    from test_tools_word import png as make_png

    with Toolbox(TOOLS, formats=[docx_format(assets=icons)], groups=GROUPS) as box:
        session = box.session()
        d = session.open(word_docs.blank(), "md.docx")
        logo = session.add_blob(make_png(), "logo.png")
        session.add_blob(ICON, "icon.svg")
        made = box.dispatch(session, "word_insert_markdown", {
            "doc": d, "at": "end",
            "markdown": f'![Logo]({logo}) and ![Warning](asset:icon/alert-circle "Brand icon") and ![Icon](icon.svg)'})
        assert made.ok, made.to_json()
        xml = _parts(session, d)["word/document.xml"].decode()
        assert xml.count("<asvg:svgBlip") == 2 and 'name="Brand icon" descr="Warning"' in xml
        assert re.search(r'name="Picture \d+" descr="Logo"', xml)
        for markdown, said in (("![x](b99)", "no image blob 'b99'"), ("![x](asset:icon/none)", "no asset"),
                               ("![x](https://example.com/a.png)", "is remote")):
            refused = box.dispatch(session, "word_insert_markdown", {"doc": d, "at": "end", "markdown": markdown})
            assert not refused.ok and said in refused.error.message, refused.to_json()
        assert word_docs.validation(box, session, d)["new"] == []
