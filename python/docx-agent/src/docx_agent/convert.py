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

Refusals: :class:`EncryptedDocumentError`, :class:`NotAWordPackageError` (no ZIP, no OPC
package, a legacy ``.doc``, no Word main part) and :class:`PackageLimitError` (its ``limit``
names the setting of ``limits`` to raise); a damaged package is a ``ValueError``.
"""

from __future__ import annotations

import io
import os
from collections.abc import Callable, Iterator, Mapping, Sequence
from contextlib import contextmanager
from typing import IO, Any, Union

from ooxml_edit.convert import Embedded, Media, Picture, part_of
from ooxml_edit.streams import (
    EncryptedDocumentError,
    GridTile,
    Image,
    NotAWordPackageError,
    PackageLimitError,
    Prepared,
    PreparedTiles,
    Tile,
    WordStream,
)

__all__ = [
    "Converter",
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
    "Tile",
    "open_docx",
]

#: The settings ``limits`` may name, each in bytes or a count; those not named keep their
#: defaults.  The archive's: ``max_entries`` (100,000), ``max_entry_size`` (1 GiB),
#: ``max_total_size`` (2 GiB), ``max_ratio`` (1,000) checked on parts larger than
#: ``ratio_floor`` (1 MiB); each XML part's: ``max_depth`` (256), ``max_text_len`` and
#: ``max_attribute_len`` (10,000,000), ``max_name_len`` (50,000), ``max_attributes`` (4,096),
#: ``max_nodes`` (50,000,000).
LIMIT_SETTINGS = (
    "max_entries", "max_entry_size", "max_total_size", "max_ratio", "ratio_floor",
    "max_depth", "max_text_len", "max_attribute_len", "max_name_len", "max_attributes", "max_nodes",
)

Source = Union[str, "os.PathLike[str]", bytes, bytearray, memoryview, IO[bytes]]

#: A description's source: a mapping of ordinals to text (or None), or a callable given the
#: ordinal, returning text, None, or a future of either (anything with ``result()``).
Describer = Union[Mapping[int, Union[str, None]], Callable[[int], Any]]


class PartReader(io.RawIOBase):
    """A part's bytes as they are inflated, its checksum checked at its end."""

    def __init__(self, reader: Any) -> None:
        super().__init__()
        self._reader = reader

    @property
    def size(self) -> int | None:
        """The part's size, uncompressed."""
        return self._reader.size

    def readable(self) -> bool:
        return True

    def read(self, size: int = -1) -> bytes:
        self._checkClosed()
        return self._reader.read(-1 if size is None else size)

    def readall(self) -> bytes:
        return self.read(-1)

    def readinto(self, buffer: Any) -> int:
        data = self.read(len(memoryview(buffer)))
        memoryview(buffer).cast("B")[: len(data)] = data
        return len(data)

    def close(self) -> None:
        if not self.closed:
            self._reader.close()
        super().close()


class Converter:
    """A Word package opened by :func:`open_docx`."""

    def __init__(self, stream: Any) -> None:
        self._stream = stream

    def _open(self) -> Any:
        if self._stream is None:
            raise ValueError("the document is closed: read it within open_docx's with block")
        return self._stream

    @property
    def main_part(self) -> str:
        """The main document part's name (``word/document.xml``)."""
        return self._open().main_part

    def part_names(self) -> list[str]:
        """The package's part names, in archive order."""
        return self._open().part_names()

    def markdown(self, chunk_chars: int = 65536, *, picture_text: Describer | None = None,
                 embedded_text: Describer | None = None, ahead: int = 64,
                 max_held_bytes: int = 8 << 20) -> Iterator[str]:
        """The body as Markdown, in chunks of at most ``chunk_chars`` characters, read as they
        are asked for.  Joined, they are the same text whatever ``chunk_chars`` is.

        ``picture_text`` / ``embedded_text``: a description of each picture / embedded object
        whose marker the Markdown shows, written into it: a mapping of ordinals to text, or a
        callable given the ordinal, returning the text, ``None`` (the marker alone), or a
        future of either (anything with ``result()``, e.g. ``executor.submit(...)``).  A
        callable is called the moment its marker is read, on the thread reading the chunks;
        the reading goes on while answers are outstanding, at most ``ahead`` of them and
        ``max_held_bytes`` of text held behind the oldest, and waits on the oldest only when
        a bound or the end is reached.  Text is written after the block that holds the marker
        (indented in a list item, quoted in a quote), or inline after it in a table cell (its
        lines joined by ``<br>``, escaped).  Without either, the text is as without them.
        An exception from the callable or a future ends the reading; the chunks given stay
        valid, and futures still outstanding are left as they are (not cancelled)."""
        if not isinstance(chunk_chars, int) or isinstance(chunk_chars, bool) or chunk_chars < 1:
            raise ValueError(f"chunk_chars must be an int of at least 1, not {chunk_chars!r}")
        if picture_text is None and embedded_text is None:
            return self._open().markdown(chunk_chars)
        for name, given in (("picture_text", picture_text), ("embedded_text", embedded_text)):
            if given is not None and not (callable(given) or isinstance(given, Mapping)):
                raise TypeError(f"{name} must be a mapping of ordinals to text or a callable "
                                f"given the ordinal, not {type(given).__name__}")
        for name, value in (("ahead", ahead), ("max_held_bytes", max_held_bytes)):
            if not isinstance(value, int) or isinstance(value, bool) or value < (1 if name == "ahead" else 0):
                raise ValueError(f"{name} must be an int of at least {1 if name == 'ahead' else 0}, "
                                 f"not {value!r}")
        chunks = self._open().markdown(chunk_chars, picture_text is not None, embedded_text is not None,
                                       ahead, max_held_bytes)
        return _described(chunks, picture_text, embedded_text)

    def write_markdown(self, sink: IO[Any], chunk_chars: int = 65536, *,
                       picture_text: Describer | None = None, embedded_text: Describer | None = None,
                       ahead: int = 64, max_held_bytes: int = 8 << 20) -> int:
        """The body as Markdown written to ``sink`` a chunk at a time: text to a text sink,
        UTF-8 to a binary one (``io.RawIOBase``, ``io.BufferedIOBase``).  Returns the
        characters written.  ``picture_text``, ``embedded_text``, ``ahead`` and
        ``max_held_bytes`` as :meth:`markdown`'s."""
        binary = isinstance(sink, (io.RawIOBase, io.BufferedIOBase))
        written = 0
        for chunk in self.markdown(chunk_chars, picture_text=picture_text, embedded_text=embedded_text,
                                   ahead=ahead, max_held_bytes=max_held_bytes):
            sink.write(chunk.encode("utf-8") if binary else chunk)
            written += len(chunk)
        return written

    def pictures(self, *, hash: bool = True) -> list[Picture]:
        """The pictures met in the body, in the order of their markers, each with its caption,
        the heading it comes under, and its part's pixels, format and content type.  Those of
        the last :meth:`markdown` read to its end; before one, the body is read once now (its
        Markdown discarded).  ``hash``: each picture part's SHA-256 digest, the parts read once
        on the first call and kept (``False``: none, nothing read for them)."""
        return [Picture(**_tuples(r)) for r in self._open().pictures(_flag("hash", hash))]

    def embedded(self, *, hash: bool = True) -> list[Embedded]:
        """The embedded objects met in the body, as :meth:`pictures` gives them, ``hash`` as
        there."""
        return [Embedded(**r) for r in self._open().embedded(_flag("hash", hash))]

    def media(self, *, hash: bool = True) -> list[Media]:
        """The package's pictures (its parts declared ``image/...``), in archive order, then
        the main part's external pictures; none is decoded or fetched.  ``hash`` as
        :meth:`pictures`'s."""
        return [Media(**_tuples(r)) for r in self._open().media(_flag("hash", hash))]

    def prepare(self, target: Picture | Media | str, *, max_side: int = 2048, tile: int = 1536,
                min_shrink: float = 2.0, overlap: int = 0, formats: str | Sequence[str] = ("jpeg", "png"),
                quality: int = 85, max_tiles: int = 64, min_detail: float | None = None) -> Prepared:
        """The picture ``target`` (a :class:`Picture` or :class:`Media` record, or a part name)
        made ready for a vision model: its overview, its long side at most ``max_side``, made
        now; and, where the overview shrinks it by more than ``min_shrink``, its tiles planned
        (``Prepared.grid``): ``tile`` pixels square at source resolution, sharing ``overlap``
        pixels, halved as often as needed to stay within ``max_tiles`` (``tile_scale`` says
        so); those whose detail is below ``min_detail`` only listed (``skipped``).
        ``Prepared.tiles()`` makes the tiles, each as the decode reaches it, reading the part
        again.  Only rows are held, never the whole picture; nothing is kept after.

        ``formats``: the output formats allowed.  A JPEG stays JPEG; a picture with alpha, a
        palette or vector content is PNG; any other, with both allowed, takes the format
        smaller at its overview (written both ways; the tiles follow; ``notes`` says which),
        and one format alone forces it; where the one preferred is not allowed, the other is
        used (alpha flattened onto white for JPEG, and ``notes`` says so).  ``quality`` (1 to 100) is JPEG's: the standard's tables,
        scaled as libjpeg scales them, and its standard Huffman tables (one pass, written as
        the rows arrive; not optimised).  The call releases the interpreter:
        threads may prepare many pictures at once (memory adds up per call).  An external
        picture is refused (never fetched); a part that is not a picture prepared (PNG, JPEG,
        GIF, WebP, BMP, EMF, WMF, SVG) or over its budget is a ``ValueError`` saying why."""
        part = part_of(target)
        sizes = {"max_side": max_side, "tile": tile, "overlap": overlap, "max_tiles": max_tiles}
        if not isinstance(quality, int) or isinstance(quality, bool) or not 1 <= quality <= 100:
            raise ValueError(f"quality must be an int from 1 to 100 (85 by default), not {quality!r}")
        for name, value in sizes.items():
            if not isinstance(value, int) or isinstance(value, bool) or not 0 <= value < 1 << 32:
                raise ValueError(f"{name} must be a non-negative int, not {value!r}")
        for name, number in (("min_shrink", min_shrink), ("min_detail", min_detail)):
            if not (number is None and name == "min_detail") and (
                    not isinstance(number, (int, float)) or isinstance(number, bool)):
                raise ValueError(f"{name} must be a number{' or None' if name == 'min_detail' else ''}, "
                                 f"not {number!r}")
        names = [formats] if isinstance(formats, str) else formats
        if not isinstance(names, Sequence) or not all(isinstance(n, str) for n in names):
            raise ValueError(f'formats must be a format name or a sequence of them ("jpeg", "png"), not {formats!r}')
        return self._open().prepare(part, max_side, tile, float(min_shrink), overlap, list(names), quality, max_tiles,
                                    None if min_detail is None else float(min_detail))

    def open_part(self, name: str) -> PartReader:
        """A binary file object reading the part ``name`` as it is inflated (``KeyError``
        naming :meth:`part_names` where there is no such part)."""
        return PartReader(self._open().open_part(name))

    def close(self) -> None:
        """Let the package go (an open :class:`PartReader` keeps its part readable)."""
        self._stream = None


def _described(chunks: Any, picture_text: Describer | None,
               embedded_text: Describer | None) -> Iterator[str]:
    """The chunks' text, each request answered: at once where the answer is text or None, else
    (a future) when it is done or when the reading waits on it."""
    outstanding: dict[tuple[str, int], Any] = {}
    for item in chunks:
        if isinstance(item, str):
            yield item
        elif item.waiting:
            chunks.supply(item.kind, item.ordinal, outstanding.pop((item.kind, item.ordinal)).result())
        else:
            given = picture_text if item.kind == "picture" else embedded_text
            answer = given(item.ordinal) if callable(given) else given.get(item.ordinal)  # type: ignore[union-attr]
            if answer is not None and not isinstance(answer, str) and callable(getattr(answer, "result", None)):
                outstanding[(item.kind, item.ordinal)] = answer
            else:
                chunks.supply(item.kind, item.ordinal, answer)
        # futures already done are answered now, so the text behind them goes out sooner
        for key in [k for k, f in outstanding.items() if _done(f)]:
            chunks.supply(*key, outstanding.pop(key).result())


def _done(future: Any) -> bool:
    done = getattr(future, "done", None)
    return bool(done()) if callable(done) else False


def _flag(name: str, value: bool) -> bool:
    if not isinstance(value, bool):
        raise TypeError(f"{name} must be True or False, not {value!r}")
    return value


def _tuples(record: dict[str, Any]) -> dict[str, Any]:
    return {k: tuple(v) if isinstance(v, list) else v for k, v in record.items()}


def _limits(limits: Mapping[str, int] | None) -> dict[str, int] | None:
    if limits is None:
        return None
    if not isinstance(limits, Mapping):
        raise TypeError(f"limits must be a mapping of {', '.join(LIMIT_SETTINGS)} to ints, "
                        f"not {type(limits).__name__}")
    return dict(limits)


def _stream(source: Source, limits: dict[str, int] | None, comments: bool) -> Any:
    core = WordStream
    if isinstance(source, (str, os.PathLike)):
        return core.from_path(os.fspath(source), limits, comments)
    if isinstance(source, (bytes, bytearray)):
        return core.from_bytes(source, limits, comments)
    if isinstance(source, memoryview):
        return core.from_bytes(source.tobytes(), limits, comments)
    if isinstance(source, io.TextIOBase):
        raise TypeError("open_docx reads a binary file object; open the file with mode 'rb'")
    if os.name == "posix" and hasattr(source, "fileno"):
        try:
            fd = source.fileno()
        except (OSError, ValueError, io.UnsupportedOperation):
            fd = None
        if fd is not None and os.path.isfile(f"/dev/fd/{fd}"):
            return core.from_fd(fd, limits, comments)
    if hasattr(source, "read"):
        data = source.read()
        if not isinstance(data, (bytes, bytearray)):
            raise TypeError(f"open_docx reads a binary file object; its read() gave {type(data).__name__}")
        return core.from_bytes(data, limits, comments)
    raise TypeError(f"open_docx reads a path, bytes or a binary file object, not {type(source).__name__}")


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
    converter = Converter(_stream(source, _limits(limits), comments))
    try:
        yield converter
    finally:
        converter.close()
