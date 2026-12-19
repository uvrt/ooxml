"""A package read where it lies, as Markdown a piece at a time: the Rust core's streamed
readers (round 67, round 71), reached here as the core is reached only through the facade
(decision D6).  Their public faces are the format libraries' converters, each opening its
kind of package with :func:`open_stream`.  The names are the core's own: ``PackageStream``
(``from_path``, ``from_bytes``, ``from_fd``, each given the kind), ``MarkdownChunks`` and its
``DescriptionRequest``, ``PartReader``; its refusals (``NotAPackageError``, and the Word
library's ``NotAWordPackageError``, its subclass); and a picture part prepared for a vision
model (``Prepared``, its ``Image``, ``GridTile`` and ``Tile`` records, and ``PreparedTiles``),
the same handles for every kind.
"""

from __future__ import annotations

import io
import os
from typing import IO, Any, Union

from ooxml_core import (
    DescriptionRequest,
    EncryptedDocumentError,
    GridTile,
    Image,
    MarkdownChunks,
    NotAPackageError,
    NotAWordPackageError,
    PackageLimitError,
    PackageStream,
    PartReader,
    Prepared,
    PreparedTiles,
    Tile,
)

__all__ = [
    "DescriptionRequest",
    "EncryptedDocumentError",
    "GridTile",
    "Image",
    "MarkdownChunks",
    "NotAPackageError",
    "NotAWordPackageError",
    "PackageLimitError",
    "PackageStream",
    "PartReader",
    "Prepared",
    "PreparedTiles",
    "Source",
    "Tile",
    "open_stream",
]

#: What :func:`open_stream` reads: a path, bytes, or a binary file object.
Source = Union[str, "os.PathLike[str]", bytes, bytearray, memoryview, IO[bytes]]


def open_stream(kind: str, source: Source, limits: dict[str, int] | None, *, opener: str,
                **options: Any) -> PackageStream:
    """``source`` opened as a package of ``kind`` (the core's closed set of kinds; another is a
    ``ValueError`` naming them), within ``limits``, with the kind's ``options``.  ``opener``
    is the converter's function, named in a refusal of the source.

    A path is read by position as needed; ``bytes`` or ``bytearray`` where they are (a
    ``memoryview`` copied once); a binary file object with a descriptor on Unix through a
    descriptor of its own, by position, the whole file from its start, the caller's position
    left as it is; any other binary file object once, from its current position.  A text file
    object is refused."""
    core = PackageStream
    if isinstance(source, (str, os.PathLike)):
        return core.from_path(os.fspath(source), kind, limits, **options)
    if isinstance(source, (bytes, bytearray)):
        return core.from_bytes(source, kind, limits, **options)
    if isinstance(source, memoryview):
        return core.from_bytes(source.tobytes(), kind, limits, **options)
    if isinstance(source, io.TextIOBase):
        raise TypeError(f"{opener} reads a binary file object; open the file with mode 'rb'")
    if os.name == "posix" and hasattr(source, "fileno"):
        try:
            fd = source.fileno()
        except (OSError, ValueError, io.UnsupportedOperation):
            fd = None
        if fd is not None and os.path.isfile(f"/dev/fd/{fd}"):
            return core.from_fd(fd, kind, limits, **options)
    if hasattr(source, "read"):
        data = source.read()
        if not isinstance(data, (bytes, bytearray)):
            raise TypeError(f"{opener} reads a binary file object; its read() gave {type(data).__name__}")
        return core.from_bytes(data, kind, limits, **options)
    raise TypeError(f"{opener} reads a path, bytes or a binary file object, not {type(source).__name__}")
