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
docs/convert.md says what follows the body and where it differs from ``word_read``.

Refusals: :class:`EncryptedDocumentError`, :class:`NotAWordPackageError` (no ZIP, no OPC
package, a legacy ``.doc``, no Word main part) and :class:`PackageLimitError` (its ``limit``
names the setting of ``limits`` to raise); a damaged package is a ``ValueError``.
"""

from __future__ import annotations

import io
import os
from collections.abc import Iterator, Mapping
from contextlib import contextmanager
from dataclasses import dataclass
from typing import IO, Any, Union

from ooxml_edit.streams import EncryptedDocumentError, NotAWordPackageError, PackageLimitError, WordStream

__all__ = [
    "Converter",
    "Embedded",
    "EncryptedDocumentError",
    "LIMIT_SETTINGS",
    "Media",
    "NotAWordPackageError",
    "PackageLimitError",
    "PartReader",
    "Picture",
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


@dataclass(frozen=True)
class Picture:
    """A picture met in the body."""

    #: Its place among the pictures, from 1.
    ordinal: int
    #: Where its marker (``![``) starts in the Markdown, in characters; ``None`` where the
    #: Markdown shows none (a picture in a code block).
    offset: int | None
    #: What the marker links to: the media part, or an external picture's URI.
    target: str
    #: The relationship that names it.
    rel_id: str | None
    #: The part it is in.
    source_part: str
    #: Its alternative text.
    alt: str
    #: Its title (the drawing's name).
    title: str | None
    #: Its displayed size in EMU, and in pixels at 96 dpi.
    size_emu: tuple[int, int] | None
    size_px: tuple[int, int] | None
    #: Whether it is outside the package (never fetched).
    external: bool


@dataclass(frozen=True)
class Embedded:
    """An embedded object met in the body."""

    ordinal: int
    #: Where its marker (``[Embedded object: ``) starts in the Markdown, in characters.
    offset: int | None
    #: Its ProgID (``Excel.Sheet.12``).
    prog_id: str
    #: The part it embeds, or an external URI.
    target: str
    rel_id: str | None
    source_part: str
    external: bool


@dataclass(frozen=True)
class Media:
    """A picture of the package, described without decoding it."""

    #: Its part (``None`` for an external picture).
    part: str | None
    #: Its part, or an external picture's URI.
    target: str
    content_type: str | None
    #: Its size in the archive and uncompressed, in bytes.
    compressed_size: int | None
    size: int | None
    #: Width and height in pixels, from its header (PNG, JPEG, GIF, BMP, WebP).
    pixels: tuple[int, int] | None
    #: ``png``, ``jpeg``, ``gif``, ``bmp``, ``webp``, ``tiff``, ``emf``, ``wmf``, ...
    format: str | None
    external: bool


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

    def markdown(self, chunk_chars: int = 65536) -> Iterator[str]:
        """The body as Markdown, in chunks of at most ``chunk_chars`` characters, read as they
        are asked for.  Joined, they are the same text whatever ``chunk_chars`` is."""
        if not isinstance(chunk_chars, int) or isinstance(chunk_chars, bool) or chunk_chars < 1:
            raise ValueError(f"chunk_chars must be an int of at least 1, not {chunk_chars!r}")
        return self._open().markdown(chunk_chars)

    def write_markdown(self, sink: IO[Any], chunk_chars: int = 65536) -> int:
        """The body as Markdown written to ``sink`` a chunk at a time: text to a text sink,
        UTF-8 to a binary one (``io.RawIOBase``, ``io.BufferedIOBase``).  Returns the
        characters written."""
        binary = isinstance(sink, (io.RawIOBase, io.BufferedIOBase))
        written = 0
        for chunk in self.markdown(chunk_chars):
            sink.write(chunk.encode("utf-8") if binary else chunk)
            written += len(chunk)
        return written

    def pictures(self) -> list[Picture]:
        """The pictures met in the body, in the order of their markers.  Those of the last
        :meth:`markdown` read to its end; before one, the body is read once now (its Markdown
        discarded)."""
        return [Picture(**_tuples(r)) for r in self._open().pictures()]

    def embedded(self) -> list[Embedded]:
        """The embedded objects met in the body, as :meth:`pictures` gives them."""
        return [Embedded(**r) for r in self._open().embedded()]

    def media(self) -> list[Media]:
        """The package's pictures (its parts declared ``image/...``), in archive order, then
        the main part's external pictures; none is decoded or fetched."""
        return [Media(**_tuples(r)) for r in self._open().media()]

    def open_part(self, name: str) -> PartReader:
        """A binary file object reading the part ``name`` as it is inflated (``KeyError``
        naming :meth:`part_names` where there is no such part)."""
        return PartReader(self._open().open_part(name))

    def close(self) -> None:
        """Let the package go (an open :class:`PartReader` keeps its part readable)."""
        self._stream = None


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
