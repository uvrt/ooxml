"""A Word package read where it lies, its body as Markdown a block at a time: the Rust core's
streamed reader (round 67), reached here as the core is reached only through the facade
(decision D6).  Its public face is the Word library's converter; the names are the
core's own (``WordStream.from_path``, ``from_bytes``, ``from_fd``; ``MarkdownChunks`` and its
``DescriptionRequest``; ``PartReader``) and its refusals; and a picture part prepared for a
vision model (``Prepared``, its ``Image``, ``GridTile`` and ``Tile`` records, and
``PreparedTiles``), the same handles for every format's reader.
"""

from __future__ import annotations

from ooxml_core import (
    DescriptionRequest,
    EncryptedDocumentError,
    GridTile,
    Image,
    MarkdownChunks,
    NotAWordPackageError,
    PackageLimitError,
    PartReader,
    Prepared,
    PreparedTiles,
    Tile,
    WordStream,
)

__all__ = [
    "DescriptionRequest",
    "EncryptedDocumentError",
    "GridTile",
    "Image",
    "MarkdownChunks",
    "NotAWordPackageError",
    "PackageLimitError",
    "PartReader",
    "Prepared",
    "PreparedTiles",
    "Tile",
    "WordStream",
]
