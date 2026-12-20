"""``Converter.prepare``: a picture part made ready for a vision model (round 71, P5).  Every
picture and document is made up here (``zlib``, ``zipfile``)."""

from __future__ import annotations

import hashlib
import struct
import sys
import threading
import zlib

import pytest

from test_convert import IMAGE, docx, paragraph, picture, rel

import ooxml_edit.streams
from docx_agent.convert import GridTile, Image, Media, Picture, Prepared, PreparedTiles, Tile, open_docx


def chunk(kind: bytes, data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))


def png(width: int, height: int, pixel) -> bytes:
    """A whole RGB PNG: ``pixel(x, y)`` gives each pixel's ``(r, g, b)``."""
    rows = b"".join(b"\0" + bytes(c for x in range(width) for c in pixel(x, y)) for y in range(height))
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows))
            + chunk(b"IEND", b""))


def noise(x: int, y: int) -> tuple[int, int, int]:
    v = (x * 7919 + y * 104729) * 2654435761 % 251
    return (v, 255 - v, (v * 3) % 256)


def half_blank(x: int, y: int) -> tuple[int, int, int]:
    """Busy on the left 256 columns, white on the right."""
    return noise(x, y) if x < 256 else (255, 255, 255)


SMALL = png(40, 30, noise)
WIDE = png(600, 400, half_blank)
BIG = png(1200, 900, noise)

DOC = docx(
    paragraph("Plans")
    + picture("rIdA", 1, "small", "Picture 1")
    + picture("rIdB", 2, "wide", "Picture 2")
    + picture("rIdC", 3, "big", "Picture 3")
    + picture("rIdX", 4, "far", "Picture 4"),
    rels=rel("rIdA", IMAGE, "media/image1.png") + rel("rIdB", IMAGE, "media/image2.png")
    + rel("rIdC", IMAGE, "media/image3.png") + rel("rIdX", IMAGE, "https://example.invalid/x.png", external=True),
    media={"word/media/image1.png": SMALL, "word/media/image2.png": WIDE, "word/media/image3.png": BIG},
    extra={"word/notes.txt": b"not a picture"},
)

#: Small sides, so that the made-up pictures get tiles.
OPTS = {"max_side": 100, "tile": 256}


def test_small_picture_overview_only() -> None:
    with open_docx(DOC) as doc:
        prepared = doc.prepare("word/media/image1.png")
    assert isinstance(prepared, Prepared)
    assert prepared.format == "png" and prepared.source_pixels == (40, 30)
    assert prepared.sha256 == hashlib.sha256(SMALL).hexdigest()
    overview = prepared.overview
    assert isinstance(overview, Image)
    # an opaque RGB PNG, both formats allowed: the smaller at the overview (this one: PNG), noted
    assert overview.format == "png" and overview.pixels == (40, 30) and overview.box == (0, 0, 40, 30)
    assert overview.scale == 1.0 and overview.data.startswith(b"\x89PNG")
    assert prepared.notes[0].startswith("png chosen: ") and 'send formats ["jpeg"] or ["png"]' in prepared.notes[0]
    assert prepared.grid == [] and prepared.skipped == [] and prepared.tile_scale == 1.0
    assert list(prepared.tiles()) == []


def test_tiles_cover_the_grid() -> None:
    with open_docx(DOC) as doc:
        prepared = doc.prepare("word/media/image3.png", **OPTS)
    assert max(prepared.overview.pixels) <= 100
    grid = prepared.grid
    assert all(isinstance(t, GridTile) for t in grid)
    assert [(t.row, t.col) for t in grid] == [(r, c) for r in range(4) for c in range(5)]
    assert sum(t.box[2] for t in grid if t.row == 0) == 1200
    assert sum(t.box[3] for t in grid if t.col == 0) == 900
    tiles = prepared.tiles()
    assert isinstance(tiles, PreparedTiles)
    made = list(tiles)
    assert all(isinstance(t, Tile) for t in made)
    assert [(t.row, t.col) for t in made] == [(t.row, t.col) for t in grid]
    for t, planned in zip(made, grid):
        assert t.image.box == planned.box and t.image.pixels == planned.box[2:]
        assert t.image.scale == 1.0 and t.detail == planned.detail > 0.5
        assert t.image.format == "jpeg" and t.image.data.startswith(b"\xff\xd8\xff")
    assert next(tiles, None) is None
    # Each call reads the part again: a second iterator makes the same tiles.
    again = list(prepared.tiles())
    assert [t.image.data for t in again] == [t.image.data for t in made]


def test_min_detail_lists_blank_tiles_in_skipped() -> None:  # rule 4: nothing cut silently
    with open_docx(DOC) as doc:
        prepared = doc.prepare("word/media/image2.png", min_detail=0.1, **OPTS)
    skipped = {(t.row, t.col) for t in prepared.skipped}
    assert skipped and all(t.box[0] >= 256 for t in prepared.skipped)
    assert any("min_detail" in n and "skipped" in n for n in prepared.notes)
    made = {(t.row, t.col) for t in prepared.tiles()}
    assert made == {(t.row, t.col) for t in prepared.grid} - skipped


def test_max_tiles_halves_and_says_so() -> None:
    with open_docx(DOC) as doc:
        prepared = doc.prepare("word/media/image3.png", max_tiles=4, **OPTS)
    assert prepared.tile_scale < 1 and len(prepared.grid) <= 4
    assert any("max_tiles" in n for n in prepared.notes)
    assert all(t.image.scale == prepared.tile_scale for t in prepared.tiles())


def test_targets_are_records_or_part_names() -> None:
    with open_docx(DOC) as doc:
        pictures = doc.pictures()
        media = {m.target: m for m in doc.media()}
        by_name = doc.prepare("word/media/image2.png")
        by_picture = doc.prepare(pictures[1])
        by_media = doc.prepare(media["word/media/image2.png"])
    assert isinstance(pictures[1], Picture) and isinstance(media["word/media/image2.png"], Media)
    assert by_name.sha256 == by_picture.sha256 == by_media.sha256 == pictures[1].sha256


def test_external_picture_is_refused_never_fetched() -> None:  # rule 2
    with open_docx(DOC) as doc:
        external = doc.pictures()[3]
        with pytest.raises(ValueError, match="never fetched.*media\\(\\)"):
            doc.prepare(external)
        with pytest.raises(ValueError, match="never fetched"):
            doc.prepare([m for m in doc.media() if m.external][0])
        with pytest.raises(TypeError, match="Picture, a Media record or a part name"):
            doc.prepare(3)


def test_refusals_carry_the_way_out() -> None:  # rule 2
    with open_docx(DOC) as doc:
        with pytest.raises(KeyError, match="part_names"):
            doc.prepare("word/media/missing.png")
        with pytest.raises(ValueError, match="not a picture|PNG"):
            doc.prepare("word/notes.txt")
        with pytest.raises(ValueError, match='formats is empty; send \\["jpeg", "png"\\]'):
            doc.prepare("word/media/image1.png", formats=())
        with pytest.raises(ValueError, match="quality must be an int from 1 to 100"):
            doc.prepare("word/media/image1.png", quality=0)
        with pytest.raises(ValueError, match="overlap .* less than tile"):
            doc.prepare("word/media/image1.png", overlap=10, tile=10)
        with pytest.raises(ValueError, match="min_detail .* from 0 to 1"):
            doc.prepare("word/media/image1.png", min_detail=2)
        with pytest.raises(ValueError, match="max_side must be a non-negative int"):
            doc.prepare("word/media/image1.png", max_side=-1)
        with pytest.raises(ValueError, match="min_shrink must be a number"):
            doc.prepare("word/media/image1.png", min_shrink=True)
        with pytest.raises(ValueError, match="formats must be"):
            doc.prepare("word/media/image1.png", formats=[1])


def tiff(width: int, height: int, pixel, *, rows: int = 2, sample_format: int = 1) -> bytes:
    """A little-endian RGB TIFF, 8 bits, uncompressed, in strips of ``rows`` rows after its IFD."""
    strips = [b"".join(bytes(pixel(x, y)) for y in range(top, min(top + rows, height)) for x in range(width))
              for top in range(0, height, rows)]
    entries = [(256, 3, [width]), (257, 3, [height]), (258, 3, [8, 8, 8]), (259, 3, [1]), (262, 3, [2]),
               (273, 4, [0] * len(strips)), (277, 3, [3]), (278, 3, [rows]), (279, 4, [len(s) for s in strips]),
               (339, 3, [sample_format] * 3)]
    values_at = 8 + 2 + 12 * len(entries) + 4
    values = b""
    data_at = values_at + sum(len(struct.pack(f"<{len(v)}{'H' if k == 3 else 'I'}", *v)) for _, k, v in entries
                              if len(v) * (2 if k == 3 else 4) > 4)
    offsets = [data_at + sum(len(s) for s in strips[:i]) for i in range(len(strips))]
    ifd = struct.pack("<H", len(entries))
    for tag, kind, vals in entries:
        vals = offsets if tag == 273 else vals
        raw = struct.pack(f"<{len(vals)}{'H' if kind == 3 else 'I'}", *vals)
        if len(raw) <= 4:
            ifd += struct.pack("<HHI", tag, kind, len(vals)) + raw.ljust(4, b"\0")
        else:
            ifd += struct.pack("<HHII", tag, kind, len(vals), values_at + len(values))
            values += raw
    return b"II*\0" + struct.pack("<I", 8) + ifd + b"\0\0\0\0" + values + b"".join(strips)


def test_tiff_picture_is_prepared() -> None:
    """A TIFF in a document (its first page, read strip by strip): its pixels, and a kind not
    read refused by name."""
    picture_tiff = tiff(6, 5, lambda x, y: (x * 40, y * 50, 200))
    float_tiff = tiff(6, 5, lambda x, y: (0, 0, 0), sample_format=3)
    doc_bytes = docx(paragraph("Scan"), media={"word/media/scan.tiff": picture_tiff,
                                               "word/media/float.tiff": float_tiff})
    with open_docx(doc_bytes) as doc:
        prepared = doc.prepare("word/media/scan.tiff", formats="png")
        assert prepared.format == "tiff" and prepared.source_pixels == (6, 5)
        assert prepared.sha256 == hashlib.sha256(picture_tiff).hexdigest()
        rows = png_rows(prepared.overview.data)
        assert rows == [[(x * 40, y * 50, 200) for x in range(6)] for y in range(5)]
        with pytest.raises(ValueError, match="not unsigned integers.*convert it to PNG first"):
            doc.prepare("word/media/float.tiff")


def png_rows(data: bytes) -> list[list[tuple[int, int, int]]]:
    """An 8-bit RGB PNG's pixels (filters undone), as rows."""
    width, height, depth, colour = struct.unpack(">IIBB", data[16:26])
    assert (depth, colour) == (8, 2)
    at, idat = 8, b""
    while at < len(data):
        (length,), kind = struct.unpack(">I", data[at:at + 4]), data[at + 4:at + 8]
        idat += data[at + 8:at + 8 + length] if kind == b"IDAT" else b""
        at += 12 + length
    raw, stride, rows, previous = zlib.decompress(idat), width * 3, [], bytes(width * 3)
    for y in range(height):
        kind, line = raw[y * (stride + 1)], bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = line[i - 3] if i >= 3 else 0
            b, c = previous[i], previous[i - 3] if i >= 3 else 0
            p = a + b - c
            predictor = [0, a, b, (a + b) // 2, min((a, b, c), key=lambda v: (abs(p - v), (a, b, c).index(v)))][kind]
            line[i] = (line[i] + predictor) % 256
        rows.append([tuple(line[x * 3:x * 3 + 3]) for x in range(width)])
        previous = bytes(line)
    return rows


def test_formats_and_quality() -> None:
    with open_docx(DOC) as doc:
        as_png = doc.prepare("word/media/image3.png", formats="png", **OPTS)
        assert as_png.overview.format == "png" and as_png.overview.data.startswith(b"\x89PNG")
        assert all(t.image.format == "png" for t in as_png.tiles())
        assert doc.prepare("word/media/image1.png", formats=("png", "jpeg")).overview.format == "png"
        assert doc.prepare("word/media/image1.png", formats="jpeg").overview.format == "jpeg"
        # both allowed: the smaller at the overview, the tiles following it, and a note
        both = doc.prepare("word/media/image3.png", **OPTS)
        assert both.overview.format == "jpeg" and both.notes[0].startswith("jpeg chosen: ")
        assert all(t.image.format == "jpeg" for t in both.tiles())
        low = doc.prepare("word/media/image3.png", formats="jpeg", quality=30)
        high = doc.prepare("word/media/image3.png", formats="jpeg", quality=95).overview
        assert low.overview.format == high.format == "jpeg" and len(low.overview.data) < len(high.data)
        assert as_png.notes == low.notes == []


def test_prepared_outlives_the_with_block() -> None:
    with open_docx(DOC) as doc:
        prepared = doc.prepare("word/media/image3.png", **OPTS)
    assert len(list(prepared.tiles())) == len(prepared.grid)


def test_facade_reexports_the_core_classes() -> None:  # D6
    for name in ("Prepared", "PreparedTiles", "Image", "GridTile", "Tile"):
        assert getattr(ooxml_edit.streams, name).__module__ == "ooxml_core"


def test_many_threads_prepare_at_once() -> None:
    """8 threads prepare and tile pictures of one document at once.  The calls release the
    interpreter, so they overlap on either build; no timing is asserted."""
    lock = threading.Lock()
    state = {"in_flight": 0, "most": 0}
    barrier = threading.Barrier(8)
    results: list[tuple[str, int]] = []
    errors: list[BaseException] = []

    with open_docx(DOC) as doc:
        def work() -> None:
            try:
                barrier.wait()
                for _ in range(3):
                    with lock:
                        state["in_flight"] += 1
                        state["most"] = max(state["most"], state["in_flight"])
                    try:
                        prepared = doc.prepare("word/media/image3.png", **OPTS)
                        made = sum(1 for _ in prepared.tiles())
                    finally:
                        with lock:
                            state["in_flight"] -= 1
                    with lock:
                        results.append((prepared.sha256, made))
            except BaseException as error:  # noqa: BLE001 - reported below
                errors.append(error)

        threads = [threading.Thread(target=work) for _ in range(8)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
    assert not errors, errors
    assert len(results) == 24 and len(set(results)) == 1
    assert results[0] == (hashlib.sha256(BIG).hexdigest(), 20)
    assert state["most"] >= 2, (state, getattr(sys, "_is_gil_enabled", lambda: True)())


def test_one_tile_iterator_shared_by_threads() -> None:
    """Threads sharing one iterator get each tile once."""
    with open_docx(DOC) as doc:
        prepared = doc.prepare("word/media/image3.png", **OPTS)
    tiles = prepared.tiles()
    seen: list[tuple[int, int]] = []
    lock = threading.Lock()

    def drain() -> None:
        for t in tiles:
            with lock:
                seen.append((t.row, t.col))

    threads = [threading.Thread(target=drain) for _ in range(4)]
    for t in threads:
        t.start()
    for t in threads:
        t.join()
    assert sorted(seen) == sorted((t.row, t.col) for t in prepared.grid)
