"""A deck's slides as Markdown, read where the package lies: a slide at a time, so memory does
not grow with the deck; no bound on the package's size but the ``limits`` given.

::

    from pptx_agent.convert import open_pptx

    with open_pptx("review.pptx") as deck:
        for chunk in deck.markdown():
            out.write(chunk)
        pictures = deck.pictures()

The source is a path, ``bytes`` (read where they are, not copied), or a binary file object,
as ``docx_agent.convert.open_docx`` takes them.

Each slide in the deck's order is a label line (``Slide 3``, ``Slide 3 (hidden)``), then its
title as a heading, its shapes' text, tables, pictures (``![alt](ppt/media/image2.png
"Picture 4")``), charts and SmartArt, and its speaker notes after ``Notes:``.  A redline
copy (a hidden slide the redline review keeps) is left out.  docs/convert.md says more.

The reading is ooxml-edit's (:class:`ooxml_edit.convert.Converter`, every format's
converter, with its ``picture_text``, ``embedded_text`` and ``prepare``); the records are
ooxml-edit's with the slide they are on (:class:`Picture`, :class:`Embedded`; :class:`Media`
as it is).

Refusals: :class:`EncryptedDocumentError`, :class:`NotAPackageError` (no ZIP, no OPC
package, a legacy ``.ppt``, no presentation part) and :class:`PackageLimitError` (its
``limit`` names the setting of ``limits`` to raise), as the Word library's; a damaged
package is a ``ValueError``.
"""

from __future__ import annotations

from collections.abc import Iterator, Mapping
from contextlib import contextmanager
from dataclasses import dataclass

import ooxml_edit.convert
from ooxml_edit.convert import LIMIT_SETTINGS, Describer, Media, PartReader, limits_of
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
    "Source",
    "Tile",
    "open_pptx",
]


@dataclass(frozen=True)
class Picture(ooxml_edit.convert.Picture):
    """A picture a slide shows.  ``heading`` is the slide's title; ``caption`` is ``None``
    (a deck has none); ``title`` the shape's name."""

    #: The slide's number, from 1 (redline copies counted).
    slide: int


@dataclass(frozen=True)
class Embedded(ooxml_edit.convert.Embedded):
    """An embedded object a slide shows; ``heading`` is the slide's title."""

    #: The slide's number, from 1.
    slide: int


class Converter(ooxml_edit.convert.Converter):
    """A deck opened by :func:`open_pptx`: its slides read as Markdown, a slide at a time."""

    opener = "open_pptx"
    picture_type = Picture
    embedded_type = Embedded


@contextmanager
def open_pptx(source: Source, *, limits: Mapping[str, int] | None = None) -> Iterator[Converter]:
    """``source``, a PowerPoint package (``.pptx``, ``.pptm``, ``.potx``, ``.potm``,
    ``.ppsx``, ``.ppsm``), opened to be read as Markdown within the ``with`` block: its
    structure (the slide list, masters, layouts and themes) read now, its slides when asked
    for.

    ``limits``: the settings of :data:`LIMIT_SETTINGS` to change, by name (no bound on the
    file's size beyond them).
    """
    converter = Converter(open_stream("pptx", source, limits_of(limits), opener="open_pptx"))
    try:
        yield converter
    finally:
        converter.close()
