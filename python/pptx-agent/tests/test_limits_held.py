"""``Limits.max_uncompressed_bytes`` and ``max_compression_ratio`` held for decks and Word
documents (workbooks: xlsx-agent's test of this name), through the facade: a document opened, opened from a blob, another editor's version of it, and
the workbook inside a chart; refused past the value (naming the setting), taken within it, also
where the value is above its default.  The Rust host's tests hold the same on a made-up format,
and for a zip of data exports.  Made-up documents, a few KB each."""

from __future__ import annotations

import io
import warnings
import zipfile

import pytest

import pptx_agent.tools as deck
from ooxml_edit.streams import PackageLimitError
from ooxml_edit.tools import LimitError, Limits, Toolbox
from ooxml_edit.tools import limits as limits_module
from ooxml_edit.tools.results import ToolError

docx = pytest.importorskip("docx_agent.tools")

MB = 1 << 20
FORMATS = {"docx": docx, "pptx": deck}
#: The part that makes a package past a limit: zeros, about 1,000 times their size in the file.
PADDING = "customXml/padding.xml"

#: ``(setting, within, past)``: below the default, then above it, for a package padded with 2 MB
#: of zeros; a test of one setting leaves the other out of its way.
CASES = [("max_uncompressed_bytes", 8 * MB, MB, {"max_compression_ratio": 5000}),
         ("max_uncompressed_bytes", 600 * MB, MB, {"max_compression_ratio": 5000}),
         ("max_compression_ratio", 5000, 100, {}),
         ("max_compression_ratio", 5000, 300, {})]


def _padded(data: bytes) -> bytes:
    """``data``, a package, with 2 MB of zeros as one more part."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for name in source.namelist():
            text = source.read(name)
            if name == "[Content_Types].xml":
                text = text.replace(b"</Types>", b'<Override PartName="/' + PADDING.encode()
                                    + b'" ContentType="application/xml"/></Types>')
            made.writestr(name, text)
        made.writestr(PADDING, b"<p>" + b"0" * (2 * MB) + b"</p>")
    return out.getvalue()


def _box(kind: str, **limits) -> Toolbox:
    module = FORMATS[kind]
    return Toolbox(module.TOOLS, formats=[module.FORMAT], groups=module.GROUPS, workers=0,
                   limits=Limits(**limits))


def _new(kind: str) -> bytes:
    with _box(kind) as box:
        session = box.session()
        made = box.dispatch(session, "new_document", {"kind": kind})
        assert made.ok, made.error
        return session.save(made.doc).data


@pytest.mark.parametrize("setting, within, past, others", CASES)
@pytest.mark.parametrize("kind", FORMATS)
def test_a_document_and_its_blob_are_held_to_the_applications_limits(kind, setting, within, past, others):
    data = _padded(_new(kind))
    with _box(kind, **{setting: within}, **others) as box:
        session = box.session()
        doc = session.open(data, "given")              # (its kind found from the bytes)
        assert session.save(doc).data                  # and what was let in is saved again
        blob = session.add_blob(data, f"made.{kind}")
        opened = box.dispatch(session, "open_document", {"blob": blob})
        assert opened.ok, opened.error
    with _box(kind, **{setting: past}, **others) as box:
        session = box.session()
        for way_in in (session.open, session.add_blob):
            with pytest.raises(LimitError) as refused:
                way_in(data, f"made.{kind}")
            assert (refused.value.setting, refused.value.limit) == (setting, past)
            assert refused.value.given > past


@pytest.mark.parametrize("setting, within, past, others", CASES)
@pytest.mark.parametrize("kind", FORMATS)
def test_another_editors_version_is_held_to_them(kind, setting, within, past, others):
    ours = _new(kind)
    theirs = _padded(ours)
    for value in (within, past):
        with _box(kind, **{setting: value}, **others) as box:
            session = box.session()
            doc = session.open(ours, f"made.{kind}")
            base = session.changes(doc, pages=False)["token"]
            if value == within:
                session.refresh(doc, theirs, base=base, editor="Editor B")
                continue
            with pytest.raises(ToolError) as refused:
                session.refresh(doc, theirs, base=base, editor="Editor B")
            assert refused.value.code == "limit"
            assert refused.value.details["setting"] == setting


@pytest.mark.parametrize("past", [{"max_uncompressed_bytes": 3 * MB // 2}, {"max_compression_ratio": 300}])
def test_a_workbook_inside_a_chart_is_held_to_them(past):
    """The workbook is stored in the deck as it is: within the deck's limits as a file, past them
    once opened."""
    with _box("pptx") as box:
        session = box.session()
        doc = box.dispatch(session, "new_document", {"kind": "pptx"}).doc
        slide = box.dispatch(session, "ppt_add_slide", {"doc": doc, "layout": "Blank"})
        assert slide.ok, slide.error
        made = box.dispatch(session, "edit_chart", {
            "doc": doc, "target": "256", "action": "add", "chart_type": "column",
            "categories": ["North", "South"], "data": [{"name": "Sales", "values": [3, 4]}],
            "box": {"x": 60, "y": 60, "w": 400, "h": 260}})
        assert made.ok, made.error
        target = made.data["address"]
        data = session.save(doc).data
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as copy:
        for name in source.namelist():
            text = source.read(name)
            copy.writestr(name, _padded(text) if name.endswith(".xlsx") else text)
    for limits, ok in ((past, False), ({"max_compression_ratio": 5000}, True)):
        with _box("pptx", **limits) as box:
            session = box.session()
            doc = session.open(out.getvalue(), "charts.pptx")
            result = box.dispatch(session, "edit_chart", {
                "doc": doc, "target": target, "action": "set_value", "series": "Sales", "category": "South",
                "value": 9})
            assert result.ok is ok, result.error
            if not ok:
                assert "max_uncompressed_bytes" in result.error.message, result.error


#: Every action of ``edit_chart`` that changes a chart, but ``add`` and the two a horizontal
#: dot chart refuses (``set_series_type``, ``set_gap_width``): those of the data, which open its workbook, and those of
#: its look, which do not.
DATA_EDITS = [
    {"action": "set_values", "series": "Sales", "values": [5, 6]},
    {"action": "set_value", "series": "Sales", "category": "South", "value": 9},
    {"action": "add_category", "text": "East", "values": [7]},
    {"action": "remove_category", "category": "South"},
    {"action": "rename_category", "category": "South", "text": "West"},
    {"action": "add_series", "text": "Costs", "values": [1, 2]},
    {"action": "rename_series", "series": "Sales", "text": "Turnover"},
    {"action": "set_point_labels", "series": "Sales", "labels": ["a", "b"], "cells": True},
]
LOOK_EDITS = [
    {"action": "set_title", "text": "Made up"},
    {"action": "set_axis_title", "axis": "value", "text": "Number"},
    {"action": "set_legend", "position": "bottom"},
    {"action": "show_data_labels"},
    {"action": "hide_data_labels"},
    {"action": "set_axis_scale", "axis": "value", "scale": {"min": 1, "max": 20}},
    {"action": "set_gridlines", "axis": "value", "gridlines": "none"},
    {"action": "format_series", "series": "Sales", "style": {"marker_fill": "C00000"}},
    {"action": "format_point", "series": "Sales", "category": "South", "style": {"marker_fill": "C00000"}},
    {"action": "set_text_style", "style": {"size": 14}},
    {"action": "set_point_labels", "series": "Sales", "labels": ["a", "b"]},
]


def _workbooks(data: bytes) -> list[bytes]:
    with zipfile.ZipFile(io.BytesIO(data)) as package:
        return [package.read(name) for name in package.namelist() if name.endswith(".xlsx")]


@pytest.fixture(scope="module")
def dots() -> tuple[bytes, str]:
    """A deck of one horizontal dot chart, whose helper columns every edit takes out of its
    workbook and writes back, the workbook padded; and the chart's address."""
    with _box("pptx") as box:
        session = box.session()
        doc = box.dispatch(session, "new_document", {"kind": "pptx"}).doc
        assert box.dispatch(session, "ppt_add_slide", {"doc": doc, "layout": "Blank"}).ok
        made = box.dispatch(session, "edit_chart", {
            "doc": doc, "target": "256", "action": "add", "chart_type": "dot", "orientation": "horizontal",
            "connector": "axis", "categories": ["North", "South"], "data": [{"name": "Sales", "values": [3, 4]}],
            "box": {"x": 60, "y": 60, "w": 400, "h": 260}})
        assert made.ok, made.error
        data = session.save(doc).data
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as copy:
        for name in source.namelist():
            text = source.read(name)
            copy.writestr(name, _padded(text) if name.endswith(".xlsx") else text)
    return out.getvalue(), made.data["address"]


@pytest.mark.parametrize("edit", DATA_EDITS + LOOK_EDITS, ids=lambda edit: edit["action"] + "-cells" * ("cells" in edit))
def test_no_edit_of_a_horizontal_dot_chart_opens_a_workbook_past_them(dots, edit):
    data, target = dots
    for past in ({"max_uncompressed_bytes": 3 * MB // 2}, {"max_compression_ratio": 300}):
        with _box("pptx", **past) as box:
            session = box.session()
            doc = session.open(data, "dots.pptx")
            result = box.dispatch(session, "edit_chart", {"doc": doc, "target": target, **edit})
            assert result.ok is (edit in LOOK_EDITS), (edit, result.error or result.summary)
            if not result.ok:
                assert "max_uncompressed_bytes" in result.error.message, result.error
            assert _workbooks(session.save(doc).data) == _workbooks(data)      # (as it came in)
    with _box("pptx", max_compression_ratio=5000) as box:                      # within them: written
        session = box.session()
        doc = session.open(data, "dots.pptx")
        result = box.dispatch(session, "edit_chart", {"doc": doc, "target": target, **edit})
        assert result.ok, (edit, result.error)
        if edit in DATA_EDITS:
            assert _workbooks(session.save(doc).data) != _workbooks(data)


@pytest.mark.parametrize("kind", FORMATS)
def test_the_readers_without_a_toolbox_hold_their_own_and_refuse_another_name(kind):
    import docx_agent.convert
    import pptx_agent.convert

    opened = {"docx": docx_agent.convert.open_docx, "pptx": pptx_agent.convert.open_pptx}[kind]
    data = _padded(_new(kind))

    def read(**limits):
        with opened(data, limits=limits):
            return True

    assert read(max_total_size=8 * MB, max_ratio=5000)
    assert read(max_total_size=4 << 30, max_ratio=5000)         # (above both defaults)
    for limits, name in (({"max_total_size": MB, "max_ratio": 5000}, "max_total_size"), ({"max_ratio": 300}, "max_ratio")):
        with pytest.raises(PackageLimitError) as refused:
            read(**limits)
        assert refused.value.limit == name
    with pytest.raises(ValueError, match="max_uncompressed_bytes"):
        read(max_uncompressed_bytes=MB)


def test_a_field_nothing_reads_is_said_once(monkeypatch):
    monkeypatch.setattr(limits_module, "_warned", set())
    with _box("pptx", soft_deadline=1.0) as box:
        with pytest.warns(UserWarning, match="Limits.soft_deadline is set, and nothing reads it"):
            box.session()
    with warnings.catch_warnings():
        warnings.simplefilter("error")
        for limits in ({"soft_deadline": 2.0}, {"max_parts": 100, "render_timeout": 5.0}, {}):
            with _box("pptx", **limits) as box:
                box.session()
