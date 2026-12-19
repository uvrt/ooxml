"""A Word document's body as Markdown, read where the package lies: memory that does not grow
with the document, no bound on the package's size but the ``limits`` given.

::

    from docx_agent.convert import open_docx

    with open_docx("report.docx") as doc:
        for chunk in doc.markdown():
            out.write(chunk)
        pictures = doc.pictures()

The source is a path, ``bytes`` (read where they are, not copied), or a binary file object.
On Unix a file object with a descriptor (``fileno()``) is read through a descriptor of its
own, by position: the whole file, from its start, the caller's position left as it is.
Any other file object (``io.BytesIO``, a stream) is read once from its current position.

The Markdown is the final view (Accept All). A picture is a Markdown image to its media part
(``![alt](word/media/image3.png "title")``, an external picture to its URI), an embedded
object a link to its part (``[Embedded object: Excel.Sheet.12](word/embeddings/x.xlsx)``).
The records (:class:`Picture`, :class:`Embedded`, :class:`Media`) are ooxml-edit's
(``ooxml_edit.convert``), shared by every format's converter; so are :class:`Prepared` and
its :class:`Image`, :class:`GridTile` and :class:`Tile` (:meth:`Converter.prepare`, a picture
made ready for a vision model).
docs/convert.md says what follows the body and where it differs from ``word_read``.

The reading itself is ooxml-edit's (:class:`ooxml_edit.convert.Converter`, every format's
converter); what is Word's is the kind opened and the comments.

Refusals: :class:`EncryptedDocumentError`, :class:`NotAWordPackageError` (no ZIP, no OPC
package, a legacy ``.doc``, no Word main part; a subclass of ooxml-edit's
``NotAPackageError``, every format's) and :class:`PackageLimitError` (its ``limit``
names the setting of ``limits`` to raise); a damaged package is a ``ValueError``.
"""

from __future__ import annotations

from collections.abc import Iterator, Mapping
from contextlib import contextmanager

from ooxml_edit.convert import LIMIT_SETTINGS, Describer, Embedded, Media, PartReader, Picture, limits_of
from ooxml_edit.convert import Converter as _Converter
from ooxml_edit.streams import (
    EncryptedDocumentError,
    GridTile,
    Image,
    NotAWordPackageError,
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
    "NotAWordPackageError",
    "PackageLimitError",
    "PartReader",
    "Picture",
    "Prepared",
    "PreparedTiles",
    "Source",
    "Tile",
    "open_docx",
]


class Converter(_Converter):
    """A Word package opened by :func:`open_docx`: its body read as Markdown, then the other
    stories (docs/convert.md); the records ooxml-edit's own (a picture's caption found)."""

    opener = "open_docx"


@contextmanager
def open_docx(source: Source, *, comments: bool = False,
              limits: Mapping[str, int] | None = None) -> Iterator[Converter]:
    """``source``, a Word package (``.docx``, ``.docm``, ``.dotx``, ``.dotm``), opened to be
    read as Markdown within the ``with`` block: its structure and its style, numbering,
    settings and theme parts read now, its body when asked for.

    ``limits``: the settings of :data:`LIMIT_SETTINGS` to change, by name (no bound on the
    file's size beyond them).  ``comments``: list the comments after the other stories, each a
    quote naming its author, with the text it is anchored to (``> Comment (Ann): Source?``,
    then ``> On: "grew by half"``); off by default.
    """
    if not isinstance(comments, bool):
        raise TypeError(f"comments must be True or False, not {comments!r}")
    converter = Converter(open_stream("docx", source, limits_of(limits), opener="open_docx", comments=comments))
    try:
        yield converter
    finally:
        converter.close()
