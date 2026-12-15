"""The font tables a reader of installed faces needs, standard library only, and the faces
CSS font matching picks as resvg's font database applies it (:func:`css_match`): what the
text-as-outlines code (:mod:`ooxml_common.outlines`) reads faces with.

Which folders Word finds faces in on a machine -- macOS's folders, Word's bundle, Office's
cloud-font cache, ``OOXML_FONT_DIRS`` and the folders under them, and the slow-file-system
warning -- is ooxml-fonts' (the Rust core's ``ooxml_core.user_font_dirs`` and
``word_font_folders``), no longer this module's.

**Nothing is copied.**  Files are read where they are installed; only paths and numbers leave
this module.
"""

from __future__ import annotations

import struct

__all__ = [
    "FontError",
    "css_match",
    "weight_order",
]


# --------------------------------------------------------------------------------------
# The font tables, standard library only
# --------------------------------------------------------------------------------------


class FontError(Exception):
    """A font file could not be read."""


def font_offsets(data: bytes) -> list[int]:
    """The offset of every font in a file: one, or each of a collection's."""
    if data[:4] == b"ttcf":
        count = struct.unpack_from(">I", data, 8)[0]
        return list(struct.unpack_from(f">{count}I", data, 12))
    return [0]


def table_directory(data: bytes, offset: int) -> dict[bytes, tuple[int, int]]:
    """``tag -> (offset, length)`` of the font at ``offset`` in ``data``."""
    if len(data) < offset + 12:
        raise FontError("too short for an offset table")
    count = struct.unpack_from(">H", data, offset + 4)[0]
    out: dict[bytes, tuple[int, int]] = {}
    for i in range(count):
        entry = offset + 12 + 16 * i
        tag = data[entry:entry + 4]
        table_offset, length = struct.unpack_from(">II", data, entry + 8)
        out[tag] = (table_offset, length)
    return out


def decode_name(platform: int, encoding: int, raw: bytes) -> str | None:
    """A name record as ``fontTools``' ``toUnicode`` reads it, or ``None`` where that
    would fail."""
    try:
        if platform == 0 or (platform == 3 and encoding in (0, 1, 10)):
            return raw.decode("utf-16-be")
        if platform == 1 and encoding == 0:
            return raw.decode("mac_roman")
        if platform == 3 and encoding == 2:
            return raw.decode("shift_jis")
        if platform == 3 and encoding == 3:
            return raw.decode("gb2312")
        if platform == 3 and encoding == 4:
            return raw.decode("big5")
        if platform == 3 and encoding == 5:
            return raw.decode("euc_kr")
        if platform == 3 and encoding == 6:
            return raw.decode("johab")
    except (UnicodeDecodeError, LookupError):
        return None
    return None


#: The most code points a format 12 or 13 subtable maps (Unicode has 0x110000): a group
#: wider than this is skipped, and a subtable whose groups claim more than this in all is
#: refused.  The format states its groups sorted and apart, so only groups laid over each
#: other again and again can -- an untrusted font's way to ask for billions of insertions.
CMAP_MOST_CODES = 0x110000

#: The most codes a format 4 subtable maps (its codes are 16-bit): one whose segments
#: claim more in all is refused, as :data:`CMAP_MOST_CODES`.
CMAP_MOST_CODES_16 = 0x10000


def cmap_subtable_claim(table: bytes, offset: int) -> int:
    """How many codes the subtable at ``offset`` of a ``cmap`` claims, each a map insertion
    when it is read: formats 0 and 6 their entries, format 4 its segments' codes, formats
    12 and 13 their groups' codes (as far as the table holds them, a group wider than
    :data:`CMAP_MOST_CODES` skipped); 0 for a format not read.  Read without inserting
    anything; a format 4 header cut short raises :class:`struct.error`."""
    fmt = struct.unpack_from(">H", table, offset)[0]
    if fmt == 0:
        return 256
    if fmt == 4:
        segments = struct.unpack_from(">H", table, offset + 6)[0] // 2
        ends = struct.unpack_from(f">{segments}H", table, offset + 14)
        starts = struct.unpack_from(f">{segments}H", table, offset + 16 + 2 * segments)
        return sum(end - start + 1 for start, end in zip(starts, ends) if start != 0xFFFF and end >= start)
    if fmt == 6:
        return struct.unpack_from(">H", table, offset + 8)[0]
    if fmt in (12, 13):
        groups = struct.unpack_from(">I", table, offset + 12)[0]
        claimed = 0
        for i in range(min(groups, max(0, (len(table) - offset - 16) // 12))):
            start, end, _ = struct.unpack_from(">III", table, offset + 16 + 12 * i)
            if start <= end and end - start < CMAP_MOST_CODES:
                claimed += end - start + 1
        return claimed
    return 0


def cmap_subtable_refused(table: bytes, offset: int) -> bool:
    """Whether the subtable at ``offset`` claims more codes than its codespace holds in
    all (:data:`CMAP_MOST_CODES`, :data:`CMAP_MOST_CODES_16`): ranges laid over each
    other, refused before any is read."""
    fmt = struct.unpack_from(">H", table, offset)[0]
    if fmt == 4:
        return cmap_subtable_claim(table, offset) > CMAP_MOST_CODES_16
    if fmt in (12, 13):
        return cmap_subtable_claim(table, offset) > CMAP_MOST_CODES
    return False


def _cmap_subtable(table: bytes, offset: int) -> dict[int, int]:
    """One subtable's code point -> glyph id; ``{}`` for one whose ranges claim more than
    its codespace (:func:`cmap_subtable_refused`)."""
    fmt = struct.unpack_from(">H", table, offset)[0]
    out: dict[int, int] = {}
    if fmt in (4, 12, 13) and cmap_subtable_refused(table, offset):
        return out
    if fmt == 0:
        for code, glyph in enumerate(table[offset + 6:offset + 262]):
            if glyph:
                out[code] = glyph
    elif fmt == 4:
        segments = struct.unpack_from(">H", table, offset + 6)[0] // 2
        ends = struct.unpack_from(f">{segments}H", table, offset + 14)
        starts_at = offset + 16 + 2 * segments
        starts = struct.unpack_from(f">{segments}H", table, starts_at)
        deltas = struct.unpack_from(f">{segments}h", table, starts_at + 2 * segments)
        ranges_at = starts_at + 4 * segments
        ranges = struct.unpack_from(f">{segments}H", table, ranges_at)
        for k in range(segments):
            start, end, delta, range_offset = starts[k], ends[k], deltas[k], ranges[k]
            if start == 0xFFFF:
                continue
            for code in range(start, end + 1):
                if range_offset == 0:
                    glyph = (code + delta) & 0xFFFF
                else:
                    at = ranges_at + 2 * k + range_offset + 2 * (code - start)
                    if at + 2 > len(table):
                        continue
                    glyph = struct.unpack_from(">H", table, at)[0]
                    if glyph:
                        glyph = (glyph + delta) & 0xFFFF
                if glyph:
                    out[code] = glyph
    elif fmt == 6:
        first, count = struct.unpack_from(">HH", table, offset + 6)
        for i, glyph in enumerate(struct.unpack_from(f">{count}H", table, offset + 10)):
            if glyph:
                out[first + i] = glyph
    elif fmt in (12, 13):
        groups = struct.unpack_from(">I", table, offset + 12)[0]
        for i in range(groups):
            start, end, glyph = struct.unpack_from(">III", table, offset + 16 + 12 * i)
            if end - start >= CMAP_MOST_CODES:
                continue
            for code in range(start, end + 1):
                value = glyph if fmt == 13 else glyph + (code - start)
                if value:
                    out[code] = value
    return out


def read_legacy_kern(table: bytes) -> dict[tuple[int, int], int]:
    """The legacy ``kern`` table's horizontal format 0 pairs, glyph id to glyph id, the
    first subtable's value winning -- the table PowerPoint and Word charge for a static
    face (:mod:`ooxml_common.text.kerning`)."""
    out: dict[tuple[int, int], int] = {}
    if len(table) < 4:
        return out
    version = struct.unpack_from(">H", table, 0)[0]
    # A well-formed table states each pair once, in 6 bytes of its own: more pairs than
    # that can only be the same bytes read again (subtables whose lengths lay them over
    # each other), and the table is read no further.
    budget = len(table) // 6
    try:
        if version == 0:
            count = struct.unpack_from(">H", table, 2)[0]
            at = 4
            for _ in range(count):
                _, length, coverage = struct.unpack_from(">HHH", table, at)
                if coverage >> 8 == 0:
                    pairs = struct.unpack_from(">H", table, at + 6)[0]
                    read = min(pairs, budget)
                    budget -= read
                    for i in range(read):
                        left, right, value = struct.unpack_from(">HHh", table, at + 14 + 6 * i)
                        out.setdefault((left, right), value)
                    if read < pairs:
                        break
                at += length
        else:
            # Apple's version 1.0 header: a 32-bit version and a 32-bit count.
            count = struct.unpack_from(">I", table, 4)[0]
            at = 8
            for _ in range(count):
                length, coverage = struct.unpack_from(">IH", table, at)
                if coverage & 0xFF == 0:
                    pairs = struct.unpack_from(">H", table, at + 8)[0]
                    read = min(pairs, budget)
                    budget -= read
                    for i in range(read):
                        left, right, value = struct.unpack_from(">HHh", table, at + 16 + 6 * i)
                        out.setdefault((left, right), value)
                    if read < pairs:
                        break
                # A subtable holds at least its 8-byte header: a shorter length lays the
                # next one over it (the count is 32-bit: billions of the same subtable).
                if length < 8:
                    break
                at += length
    except struct.error:
        # A subtable whose length field overflowed past what is there: keep what was read.
        pass
    return out


# --------------------------------------------------------------------------------------
# What a rasteriser draws for a CSS font query (resvg's font database)
# --------------------------------------------------------------------------------------

def weight_order(desired: int, weights) -> list[int]:
    """CSS Fonts 3 (5.2, step 4d), as resvg's font database applies it: the weights
    tried for ``desired``, best first."""
    available = sorted(set(weights))
    if 400 <= desired <= 500:
        return ([w for w in available if desired <= w <= 500] + [w for w in reversed(available) if w < desired]
                + [w for w in available if w > 500])
    if desired < 400:
        return [w for w in reversed(available) if w <= desired] + [w for w in available if w > desired]
    return [w for w in available if w >= desired] + [w for w in reversed(available) if w < desired]


def css_match(faces: list, stretch: int, style: str, weight: int) -> list:
    """The faces CSS font matching ends with, for ``(usWidthClass, style, weight)``
    among ``faces`` (each with a ``css`` key, :attr:`Face.css`): one, or several that tie
    -- which one a rasteriser then draws is its load order, not anything an SVG can say."""
    if not faces:
        return []
    widths = sorted({face.css[1] for face in faces})
    if stretch in widths:
        chosen_width = stretch
    elif stretch <= 5:
        narrower = [w for w in reversed(widths) if w < stretch]
        chosen_width = narrower[0] if narrower else [w for w in widths if w > stretch][0]
    else:
        wider = [w for w in widths if w > stretch]
        chosen_width = wider[0] if wider else [w for w in reversed(widths) if w < stretch][0]
    faces = [face for face in faces if face.css[1] == chosen_width]
    order = {"italic": ("italic", "oblique", "normal"), "oblique": ("oblique", "italic", "normal"),
             "normal": ("normal", "oblique", "italic")}[style]
    present = {face.css[2] for face in faces}
    chosen_style = next(s for s in order if s in present)
    faces = [face for face in faces if face.css[2] == chosen_style]
    chosen_weight = weight_order(weight, [face.css[0] for face in faces])[0]
    return [face for face in faces if face.css[0] == chosen_weight]
