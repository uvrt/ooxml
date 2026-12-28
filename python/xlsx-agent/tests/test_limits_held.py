"""``Limits.max_uncompressed_bytes`` and ``max_compression_ratio`` held for workbooks: opened,
opened from a blob, saved again, and read as a stream (its own ``limits``).  pptx-agent's test of
this name holds the rest.  A made-up workbook, a few KB."""

from __future__ import annotations

import io
import zipfile

import pytest

from ooxml_edit.streams import PackageLimitError
from ooxml_edit.tools import LimitError, Limits, Toolbox
from xlsx_agent.convert import open_xlsx
from xlsx_agent.tools import FORMAT, GROUPS, TOOLS

MB = 1 << 20


def _box(**limits) -> Toolbox:
    return Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0, limits=Limits(**limits))


@pytest.fixture(scope="module")
def padded() -> bytes:
    """A new workbook with 2 MB of zeros as one more part, about 1,000 times their size in the
    file."""
    with _box() as box:
        session = box.session()
        made = box.dispatch(session, "new_document", {"kind": "xlsx"})
        assert made.ok, made.error
        data = session.save(made.doc).data
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as copy:
        for name in source.namelist():
            text = source.read(name)
            if name == "[Content_Types].xml":
                text = text.replace(b"</Types>", b'<Override PartName="/customXml/padding.xml" '
                                                 b'ContentType="application/xml"/></Types>')
            copy.writestr(name, text)
        copy.writestr("customXml/padding.xml", b"<p>" + b"0" * (2 * MB) + b"</p>")
    return out.getvalue()


@pytest.mark.parametrize("setting, within, past, others", [
    ("max_uncompressed_bytes", 8 * MB, MB, {"max_compression_ratio": 5000}),
    ("max_uncompressed_bytes", 600 * MB, MB, {"max_compression_ratio": 5000}),
    ("max_compression_ratio", 5000, 300, {})])
def test_a_workbook_and_its_blob_are_held_to_the_applications_limits(padded, setting, within, past, others):
    with _box(**{setting: within}, **others) as box:
        session = box.session()
        doc = session.open(padded, "given")            # (its kind found from the bytes)
        saved = box.dispatch(session, "save_document", {"doc": doc, "name": "made.xlsx", "format": "xlsx"})
        assert saved.ok, saved.error                   # (what was let in is saved, and read back)
        opened = box.dispatch(session, "open_document", {"blob": session.add_blob(padded, "made.xlsx")})
        assert opened.ok, opened.error
    with _box(**{setting: past}, **others) as box:
        session = box.session()
        for way_in in (session.open, session.add_blob):
            with pytest.raises(LimitError) as refused:
                way_in(padded, "made.xlsx")
            assert (refused.value.setting, refused.value.limit) == (setting, past)


def test_the_reader_without_a_toolbox_holds_its_own(padded):
    for limits in ({"max_total_size": 8 * MB, "max_ratio": 5000}, {"max_total_size": 4 << 30, "max_ratio": 5000}):
        with open_xlsx(padded, limits=limits):
            pass
    for limits, name in (({"max_total_size": MB, "max_ratio": 5000}, "max_total_size"), ({"max_ratio": 300}, "max_ratio")):
        with pytest.raises(PackageLimitError) as refused, open_xlsx(padded, limits=limits):
            pass
        assert refused.value.limit == name
