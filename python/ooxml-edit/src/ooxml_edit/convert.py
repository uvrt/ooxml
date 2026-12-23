"""The records a format library's converter gives beside its Markdown: the pictures and
embedded objects its reading met, and the package's pictures described.  Every format's
converter gives these; a format whose pictures have a place of its own adds it in a subclass
of its own, so a caller handling any format checks against these types.

Nothing here reads a package: the format libraries fill the records from the Rust core.
:func:`part_of` is what every format's ``prepare`` takes as its target.

:class:`Converter` is every format's converter but for what is its format's own: given the
core's stream of a package (:func:`ooxml_edit.streams.open_stream`), it reads the Markdown in
chunks, answers the descriptions asked for (``picture_text``, ``embedded_text``: one driver
for every format), gives the records, prepares a picture, streams a part.  A format library
subclasses it, naming its record types; :data:`LIMIT_SETTINGS` and :func:`limits_of` check
the ``limits`` its opener takes.
"""

from __future__ import annotations

import io
from collections.abc import Callable, Iterator, Mapping, Sequence
from dataclasses import dataclass
from typing import IO, TYPE_CHECKING, Any, ClassVar, Union

if TYPE_CHECKING:
    from .streams import Prepared

__all__ = ["CELL_DESCRIPTIONS", "Converter", "Describer", "Embedded", "LIMIT_SETTINGS", "MAX_BEFORE_CHARS", "Media",
           "PartReader", "Picture", "limits_of", "part_of"]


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

#: A description's source: a mapping of ordinals to text (or None), or a callable given the
#: ordinal (with ``before_chars``, the ordinal and the request), returning text, None, or a
#: future of either (anything with ``result()``).
Describer = Union[Mapping[int, Union[str, None]], Callable[..., Any]]

#: The most characters of Markdown before a marker a request carries (``before_chars``).
MAX_BEFORE_CHARS = 65536

#: Where the description of a marker in a table cell is written (``cell_descriptions``).
CELL_DESCRIPTIONS = ("inline", "after_table", "auto")


def limits_of(limits: Mapping[str, int] | None) -> dict[str, int] | None:
    """``limits`` as the core takes them (it checks the names and values): ``None``, or a
    mapping of :data:`LIMIT_SETTINGS` to ints."""
    if limits is None:
        return None
    if not isinstance(limits, Mapping):
        raise TypeError(f"limits must be a mapping of {', '.join(LIMIT_SETTINGS)} to ints, "
                        f"not {type(limits).__name__}")
    return dict(limits)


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
    """A package opened by a format library's opener, read as Markdown.  A format's subclass
    names its record types (``picture_type``, ``embedded_type``) and its opener."""

    #: The opener's name, in the refusal of a closed converter.
    opener: ClassVar[str] = "the opener"
    #: The record types the subclass gives (a subclass of :class:`Picture`, :class:`Embedded`
    #: where its format adds a place of its own).
    picture_type: ClassVar[type[Picture]] = Picture
    embedded_type: ClassVar[type[Embedded]] = Embedded

    def __init__(self, stream: Any) -> None:
        self._stream = stream

    def _open(self) -> Any:
        if self._stream is None:
            raise ValueError(f"the document is closed: read it within {self.opener}'s with block")
        return self._stream

    @property
    def main_part(self) -> str:
        """The main part's name."""
        return self._open().main_part

    def part_names(self) -> list[str]:
        """The package's part names, in archive order."""
        return self._open().part_names()

    def markdown(self, chunk_chars: int = 65536, *, picture_text: Describer | None = None,
                 embedded_text: Describer | None = None, ahead: int = 64,
                 max_held_bytes: int = 8 << 20, before_chars: int | None = None,
                 cell_descriptions: str = "inline") -> Iterator[str]:
        """The Markdown, in chunks of at most ``chunk_chars`` characters, read as they are
        asked for.  Joined, they are the same text whatever ``chunk_chars`` is.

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
        valid, and futures still outstanding are left as they are (not cancelled).

        ``before_chars`` (0 to :data:`MAX_BEFORE_CHARS`): a callable is called with the
        ordinal and the request (``ooxml_edit.streams.DescriptionRequest``), which also
        carries ``record`` (the :class:`Picture` or :class:`Embedded` as read so far, of this
        converter's types; its ``offset`` ``None``, its part described but not hashed),
        ``before`` (the last ``before_chars`` characters of the Markdown before the marker)
        and ``plain_offset`` (where the marker starts in that Markdown).  That Markdown is
        the reading's own, written without descriptions, so both are the same whatever order
        the answers come in.  A Word picture's request comes once the paragraph after its own
        is read, so its record has its caption.  Memory: that many characters of text, and
        one such text per request outstanding.

        ``cell_descriptions`` (one of :data:`CELL_DESCRIPTIONS`): where the description of a
        marker in a table cell is written.  ``"inline"`` (the default): in the cell, as
        above.  ``"after_table"``: the cell gets a pointer ``[^picture-N]`` (``[^embedded-N]``)
        right after the marker, and after the table (the outermost one) comes the note
        ``[^picture-N]: first line``, its other lines indented by 4, written as Markdown line
        for line; several follow in the order of their markers; the request's ``context`` is
        ``"after_table"``.  ``"auto"``: after the table where the answer has more than one
        line that is not blank, or a line that starts a block (``|``, ``#``, ``>``, a list
        marker, a code fence), else in the cell; the request's ``context`` is ``"cell"``.
        ``None`` or empty: no pointer, the cell as without it.  A marker's offset stays its
        own.  A reading whose table cells hold no marker is unchanged."""
        return self._chunks(chunk_chars, picture_text, embedded_text, ahead, max_held_bytes, before_chars,
                            cell_descriptions)

    def _chunks(self, chunk_chars: int, picture_text: Describer | None, embedded_text: Describer | None,
                ahead: int, max_held_bytes: int, before_chars: int | None, cell_descriptions: str,
                **own: Any) -> Iterator[str]:
        """:meth:`markdown`'s chunks, its options checked; ``own``: options of the format's
        own, which its subclass's ``markdown`` has checked, given to the core as they are."""
        if not isinstance(chunk_chars, int) or isinstance(chunk_chars, bool) or chunk_chars < 1:
            raise ValueError(f"chunk_chars must be an int of at least 1, not {chunk_chars!r}")
        if before_chars is not None and (not isinstance(before_chars, int) or isinstance(before_chars, bool)
                                         or not 0 <= before_chars <= MAX_BEFORE_CHARS):
            raise ValueError(f"before_chars must be None or an int from 0 to {MAX_BEFORE_CHARS:,} (the most "
                             f"characters a request carries), not {before_chars!r}")
        if cell_descriptions not in CELL_DESCRIPTIONS:
            raise ValueError(f"cell_descriptions must be one of {', '.join(map(repr, CELL_DESCRIPTIONS))}, "
                             f"not {cell_descriptions!r}")
        if picture_text is None and embedded_text is None:
            return self._open().markdown(chunk_chars, **own)
        for name, given in (("picture_text", picture_text), ("embedded_text", embedded_text)):
            if given is not None and not (callable(given) or isinstance(given, Mapping)):
                raise TypeError(f"{name} must be a mapping of ordinals to text or a callable "
                                f"given the ordinal, not {type(given).__name__}")
        for name, value in (("ahead", ahead), ("max_held_bytes", max_held_bytes)):
            if not isinstance(value, int) or isinstance(value, bool) or value < (1 if name == "ahead" else 0):
                raise ValueError(f"{name} must be an int of at least {1 if name == 'ahead' else 0}, "
                                 f"not {value!r}")
        chunks = self._open().markdown(chunk_chars, picture_text is not None, embedded_text is not None,
                                       ahead, max_held_bytes, before_chars, cell_descriptions, **own)
        return _described(chunks, picture_text, embedded_text, self._typed)

    def write_markdown(self, sink: IO[Any], chunk_chars: int = 65536, *,
                       picture_text: Describer | None = None, embedded_text: Describer | None = None,
                       ahead: int = 64, max_held_bytes: int = 8 << 20, before_chars: int | None = None,
                       cell_descriptions: str = "inline") -> int:
        """The Markdown written to ``sink`` a chunk at a time: text to a text sink, UTF-8 to a
        binary one (``io.RawIOBase``, ``io.BufferedIOBase``).  Returns the characters
        written.  ``picture_text``, ``embedded_text``, ``ahead``, ``max_held_bytes``,
        ``before_chars`` and ``cell_descriptions`` as :meth:`markdown`'s."""
        return self._written(sink, self.markdown(
            chunk_chars, picture_text=picture_text, embedded_text=embedded_text, ahead=ahead,
            max_held_bytes=max_held_bytes, before_chars=before_chars, cell_descriptions=cell_descriptions))

    @staticmethod
    def _written(sink: IO[Any], chunks: Iterator[str]) -> int:
        """``chunks`` written to ``sink``, a text or a binary one; the characters written."""
        binary = isinstance(sink, (io.RawIOBase, io.BufferedIOBase))
        written = 0
        for chunk in chunks:
            sink.write(chunk.encode("utf-8") if binary else chunk)
            written += len(chunk)
        return written

    def pictures(self, *, hash: bool = True) -> list[Picture]:
        """The pictures met, in the order of their markers, each with the heading it comes
        under, its caption where its format has them, and its part's pixels, format and
        content type.  Those of the last :meth:`markdown` read to its end; before one, the
        package is read once now (its Markdown discarded).  ``hash``: each picture part's
        SHA-256 digest, the parts read once on the first call and kept (``False``: none,
        nothing read for them)."""
        return [self.picture_type(**_tuples(r)) for r in self._open().pictures(_flag("hash", hash))]

    def embedded(self, *, hash: bool = True) -> list[Embedded]:
        """The embedded objects met, as :meth:`pictures` gives them, ``hash`` as there."""
        return [self.embedded_type(**r) for r in self._open().embedded(_flag("hash", hash))]

    def media(self, *, hash: bool = True) -> list[Media]:
        """The package's pictures (its parts declared ``image/...``), in archive order, then
        the external pictures the parts read link to, each once; none is decoded or fetched.
        ``hash`` as :meth:`pictures`'s."""
        return [Media(**_tuples(r)) for r in self._open().media(_flag("hash", hash))]

    def counters(self) -> dict[str, int] | None:
        """What the last reading to its end met and held at most, as a new dict of ints, or
        ``None`` before a reading has ended.  A reading ends when :meth:`markdown`'s chunks
        are read to their end (:meth:`write_markdown` returns), or when :meth:`pictures` or
        :meth:`embedded` read the package before one; a reading left part way leaves the
        last ended one's.  The keys are the format's own, each format library's
        ``docs/convert.md`` lists them, and every format has ``outstanding_peak`` and
        ``held_peak`` (the most description requests outstanding at once, the most Markdown
        held behind one; 0 without descriptions).
        Sizes are in bytes."""
        found = self._open().counters()
        return None if found is None else dict(found)

    def prepare(self, target: Picture | Media | str, *, max_side: int = 2048, tile: int = 1536,
                min_shrink: float = 2.0, overlap: int = 0, formats: str | Sequence[str] = ("jpeg", "png"),
                quality: int = 85, max_tiles: int = 64, min_detail: float | None = None) -> Prepared:
        """The picture ``target`` (a :class:`Picture` or :class:`Media` record, or a part name)
        made ready for a vision model: its overview, its long side at most
        ``max_side``, made now; and, where the overview shrinks it by more than
        ``min_shrink``, its tiles planned (``Prepared.grid``): ``tile`` pixels square at
        source resolution, sharing ``overlap`` pixels, halved as often as needed to stay
        within ``max_tiles`` (``tile_scale`` says so); those whose detail is below
        ``min_detail`` only listed (``skipped``).  ``Prepared.tiles()`` makes the tiles, each
        as the decode reaches it, reading the part again.  Only rows are held, never the whole
        picture; nothing is kept after.

        ``formats``: the output formats allowed.  A JPEG stays JPEG; a picture with alpha, a
        palette or vector content is PNG; any other, with both allowed, takes the format
        smaller at its overview (written both ways; the tiles follow; ``notes`` says which),
        and one format alone forces it; where the one preferred is not allowed, the other is
        used (alpha flattened onto white for JPEG, and ``notes`` says so).  ``quality`` (1 to
        100) is JPEG's: the standard's tables, scaled as libjpeg scales them, and its standard
        Huffman tables (one pass, written as the rows arrive; not optimised).  The call
        releases the interpreter: threads may prepare many pictures at once (memory adds up
        per call).  An external picture is refused (never fetched); a part that is not a
        picture prepared (PNG, JPEG, GIF, WebP, BMP, TIFF, EMF, WMF, SVG) or over its budget is a
        ``ValueError`` saying why."""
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

    def _typed(self, request: Any) -> Any:
        """``request`` with its record (a dict) as this converter's record type."""
        if request.record is None:
            return request
        made = self.picture_type if request.kind == "picture" else self.embedded_type
        return request.with_record(made(**_tuples(request.record)))


def _described(chunks: Any, picture_text: Describer | None, embedded_text: Describer | None,
               typed: Callable[[Any], Any]) -> Iterator[str]:
    """The chunks' text, each request answered: at once where the answer is text or None, else
    (a future) when it is done or when the reading waits on it.  A request carrying the text
    before its marker is given to a callable with its ordinal, its record ``typed``."""
    outstanding: dict[tuple[str, int], Any] = {}
    for item in chunks:
        if isinstance(item, str):
            yield item
        elif item.waiting:
            chunks.supply(item.kind, item.ordinal, outstanding.pop((item.kind, item.ordinal)).result())
        else:
            given = picture_text if item.kind == "picture" else embedded_text
            if not callable(given):
                answer = given.get(item.ordinal)  # type: ignore[union-attr]
            elif item.before is None:
                answer = given(item.ordinal)
            else:
                answer = given(item.ordinal, typed(item))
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
