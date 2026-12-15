"""An SFNT read into its tables, written back, and relabelled (:mod:`ooxml_common.fonts.sfnt`):
what docx-agent does to a face it hands the rasteriser under the name a document gives it."""

from __future__ import annotations

import struct

import pytest

from ooxml_common.fonts import bundle_dir
from ooxml_common.fonts.sfnt import SfntError, read_tables, relabel, write_sfnt

BUNDLE = bundle_dir()
needs_bundle = pytest.mark.skipif(BUNDLE is None, reason="the ooxml-fonts bundle is not installed")


def _decode_name(platform: int, raw: bytes) -> str | None:
    """A ``name`` record's text: UTF-16BE on the Unicode and Windows platforms, Mac Roman on
    the Macintosh one."""
    try:
        return raw.decode("utf-16-be" if platform in (0, 3) else "mac_roman")
    except UnicodeDecodeError:
        return None


def _names(table: bytes) -> dict[int, str]:
    count, start = struct.unpack_from(">HH", table, 2)
    out = {}
    for i in range(count):
        platform, _, _, name_id, length, offset = struct.unpack_from(">HHHHHH", table, 6 + 12 * i)
        text = _decode_name(platform, table[start + offset:start + offset + length])
        if text is not None:
            out.setdefault(name_id, text)
    return out


def test_tables_written_are_the_tables_read():
    tables = [(b"cmap", b"\x00\x00\x00\x00"), (b"head", bytes(54)), (b"name", b"\x00" * 6)]
    read = read_tables(write_sfnt(tables))
    assert sorted(read) == [b"cmap", b"head", b"name"]
    assert read[b"cmap"] == tables[0][1] and read[b"name"] == tables[2][1]
    # head's checksum adjustment is the file's own, written with it; the rest is as given.
    assert read[b"head"][:8] + read[b"head"][12:] == bytes(50)


def test_what_is_not_a_font_is_refused():
    with pytest.raises(SfntError):
        read_tables(b"not a font at all")


@needs_bundle
@pytest.mark.parametrize(("bold", "italic", "style", "weight"), [
    (True, False, "Bold", 700), (False, True, "Italic", 400), (False, False, "Regular", 400)])
def test_a_relabelled_face_takes_the_name_and_slot_it_is_given(bold, italic, style, weight):
    source = (BUNDLE / "Cousine-Regular.ttf").read_bytes()
    before = read_tables(source)
    after = read_tables(relabel(source, "Document Says This", bold=bold, italic=italic))
    names = _names(after[b"name"])
    assert names[1] == "Document Says This" and names[2] == style
    assert 16 not in names and 17 not in names
    assert struct.unpack_from(">H", after[b"OS/2"], 4)[0] == weight
    selection = struct.unpack_from(">H", after[b"OS/2"], 62)[0]
    assert bool(selection & 0x20) == bold and bool(selection & 0x01) == italic
    mac_style = struct.unpack_from(">H", after[b"head"], 44)[0]
    assert mac_style & 0x03 == (1 if bold else 0) | (2 if italic else 0)
    # Everything but the identity is the file's own: the advances measure the same.
    assert after[b"hmtx"] == before[b"hmtx"] and after[b"cmap"] == before[b"cmap"]
