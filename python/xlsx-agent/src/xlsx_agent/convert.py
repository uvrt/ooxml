"""A workbook's sheets as Markdown, read where the package lies: a window of rows at a time, so
memory does not grow with the sheets; no bound on the package's size but the ``limits``
given.

::

    from xlsx_agent.convert import open_xlsx

    with open_xlsx("inventory.xlsx") as book:
        for chunk in book.markdown():
            out.write(chunk)
        pictures = book.pictures()

The source is a path, ``bytes`` (read where they are, not copied), or a binary file object,
as ``docx_agent.convert.open_docx`` takes them.

Each sheet in the workbook's order is a label line (``Sheet: Sales (A1:F2000)``, with
`` (hidden)`` for a hidden or very hidden sheet), then its cells as a GFM table (the first
row showing a value is its header; values as their number formats show them in en-US), then
the pictures (``![alt](xl/media/image1.png "Picture 2")``) and charts its drawings show, in
anchor order.  ``markdown(repeated_rows="once")`` writes a run of identical rows once, with a
row that says which rows it stands for.  docs/convert.md says more, and lists where a reading
a window at a time differs from one of the whole sheet.

The reading is ooxml-edit's (:class:`ooxml_edit.convert.Converter`, every format's
converter, with its ``picture_text`` and ``prepare``); the picture records are ooxml-edit's
with the sheet and cell they are at (:class:`Picture`).  A sheet shows no embedded object:
``embedded()`` is always empty (:class:`Embedded` is ooxml-edit's, as it is); :class:`Media`
as it is.

Refusals: :class:`EncryptedDocumentError`, :class:`NotAPackageError` (no ZIP, no OPC
package, a legacy ``.xls``, a binary ``.xlsb``, no workbook part, another format's main
part) and :class:`PackageLimitError` (its ``limit`` names the setting of ``limits`` to
raise), as the Word library's; a damaged package or sheet is a ``ValueError``.
"""

from __future__ import annotations

from collections.abc import Iterator, Mapping
from contextlib import contextmanager
from dataclasses import dataclass
from typing import IO, Any

import ooxml_edit.convert
from ooxml_edit.convert import LIMIT_SETTINGS, Describer, Embedded, Media, PartReader, limits_of
from ooxml_edit.streams import (
    EncryptedDocumentError,
    GridTile,
    Image,
    NotAPackageError,
    PackageLimitError,
    Prepared,
    PreparedTiles,
    Source,
    Tile,
    open_stream,
)

__all__ = [
    "Converter",
    "Describer",
    "Embedded",
    "EncryptedDocumentError",
    "GridTile",
    "Image",
    "LIMIT_SETTINGS",
    "Media",
    "NotAPackageError",
    "PackageLimitError",
    "PartReader",
    "Picture",
    "Prepared",
    "PreparedTiles",
    "REPEATED_ROWS",
    "Source",
    "Tile",
    "open_xlsx",
]


#: How a run of identical rows is written (``repeated_rows``).
REPEATED_ROWS = ("all", "once")


@dataclass(frozen=True)
class Picture(ooxml_edit.convert.Picture):
    """A picture a sheet's drawing shows.  ``heading`` is the sheet's name; ``caption`` is
    ``None`` (a workbook has none); ``title`` the shape's name; ``source_part`` the drawing
    part."""

    #: The sheet's name.
    sheet: str
    #: The cell its anchor starts at (``B3``); ``None`` for an absolute anchor.
    anchor: str | None


class Converter(ooxml_edit.convert.Converter):
    """A workbook opened by :func:`open_xlsx`: its sheets read as Markdown, a window of rows
    at a time."""

    opener = "open_xlsx"
    picture_type = Picture

    def markdown(self, chunk_chars: int = 65536, *, picture_text: Describer | None = None,
                 embedded_text: Describer | None = None, ahead: int = 64,
                 max_held_bytes: int = 8 << 20, before_chars: int | None = None,
                 cell_descriptions: str = "inline", repeated_rows: str = "all") -> Iterator[str]:
        """The sheets as Markdown in chunks, as :meth:`ooxml_edit.convert.Converter.markdown`,
        whose options these are, but for one of a workbook's own.

        ``repeated_rows`` (one of :data:`REPEATED_ROWS`): how rows that show the same as the
        row before them are written, as where formulas or default values are filled down past
        a register's last entry.  ``"all"`` (the default): each in full.  ``"once"``: from 3
        repeats on, a run of them is its first row, then one row whose first cell says which
        of the sheet's rows it stands for, the others empty:
        ``| (rows 303–10301: the same as row 302) |  |  |``.  A run holds only rows whose
        numbers follow each other by one: a row that shows nothing, a gap, or a row out of
        order ends it.  ``counters()["rows_repeated"]`` counts the rows the notes stand for."""
        if repeated_rows not in REPEATED_ROWS:
            raise ValueError(f"repeated_rows must be one of {', '.join(map(repr, REPEATED_ROWS))}, "
                             f"not {repeated_rows!r}")
        return self._chunks(chunk_chars, picture_text, embedded_text, ahead, max_held_bytes, before_chars,
                            cell_descriptions, repeated_rows=repeated_rows)

    def write_markdown(self, sink: IO[Any], chunk_chars: int = 65536, *,
                       picture_text: Describer | None = None, embedded_text: Describer | None = None,
                       ahead: int = 64, max_held_bytes: int = 8 << 20, before_chars: int | None = None,
                       cell_descriptions: str = "inline", repeated_rows: str = "all") -> int:
        """The Markdown written to ``sink`` (text, or UTF-8 to a binary one) a chunk at a time;
        returns the characters written.  The options as :meth:`markdown`'s."""
        return self._written(sink, self.markdown(
            chunk_chars, picture_text=picture_text, embedded_text=embedded_text, ahead=ahead,
            max_held_bytes=max_held_bytes, before_chars=before_chars, cell_descriptions=cell_descriptions,
            repeated_rows=repeated_rows))


@contextmanager
def open_xlsx(source: Source, *, limits: Mapping[str, int] | None = None) -> Iterator[Converter]:
    """``source``, an Excel workbook package (``.xlsx``, ``.xlsm``, ``.xltx``, ``.xltm``),
    opened to be read as Markdown within the ``with`` block: its structure (the sheet list,
    shared strings and styles) read now, its sheets when asked for.

    ``limits``: the settings of :data:`LIMIT_SETTINGS` to change, by name (no bound on the
    file's size beyond them).
    """
    converter = Converter(open_stream("xlsx", source, limits_of(limits), opener="open_xlsx"))
    try:
        yield converter
    finally:
        converter.close()
