"""The records a format library's converter gives beside its Markdown: the pictures and
embedded objects its reading met, and the package's pictures described.  Every format's
converter gives these; a format whose pictures have a place of its own adds it in a subclass
of its own, so a caller handling any format checks against these types.

Nothing here reads a package: the format libraries fill the records from the Rust core.
:func:`part_of` is what every format's ``prepare`` takes as its target.
"""

from __future__ import annotations

from dataclasses import dataclass

__all__ = ["Embedded", "Media", "Picture", "part_of"]


@dataclass(frozen=True)
class Picture:
    """A picture met in the document."""

    #: Its place among the pictures, from 1.
    ordinal: int
    #: Where its marker starts in the Markdown, in characters (its ``![``, or its ``<img`` in
    #: a table written as HTML); ``None`` where the Markdown shows none (in a code block).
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
    #: The SHA-256 digest of its part's bytes, as lower-case hex: the same bytes give the
    #: same key in any document.  ``None`` for an external picture, or when not asked for.
    sha256: str | None
    #: Its part's width and height in pixels and its format, from the part's header (nothing
    #: decoded), and its content type.
    pixels: tuple[int, int] | None
    format: str | None
    content_type: str | None
    #: The text of its caption, where one is found (at most 1,000 characters).
    caption: str | None
    #: The text of the heading it comes under (at most 1,000 characters).
    heading: str | None


@dataclass(frozen=True)
class Embedded:
    """An embedded object met in the document."""

    ordinal: int
    #: Where its marker (``[Embedded object: ``) starts in the Markdown, in characters.
    offset: int | None
    #: Its ProgID.
    prog_id: str
    #: The part it embeds, or an external URI.
    target: str
    rel_id: str | None
    source_part: str
    external: bool
    #: The SHA-256 digest of its part's bytes, as lower-case hex (``None`` for an external
    #: one, or when not asked for).
    sha256: str | None
    #: The text of the heading it comes under.
    heading: str | None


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
    #: The SHA-256 digest of its bytes, as lower-case hex (``None`` for an external picture,
    #: or when not asked for).
    sha256: str | None
    external: bool


def part_of(target: Picture | Media | str) -> str:
    """The package part ``target`` names: a :class:`Picture`'s or :class:`Media`'s part, or a
    part name.  An external picture is refused: it is never fetched."""
    if isinstance(target, str):
        return target
    if isinstance(target, (Picture, Media)):
        part = target.part if isinstance(target, Media) else target.target
        if target.external or part is None:
            raise ValueError(f"{target.target!r} is an external picture, and an external picture is "
                             "never fetched; send a picture in the package (media() lists them, "
                             "external: False) or a part name")
        return part
    raise TypeError(f"target must be a Picture, a Media record or a part name, "
                    f"not {type(target).__name__}")
