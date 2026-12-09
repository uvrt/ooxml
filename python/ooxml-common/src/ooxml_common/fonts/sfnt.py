"""Just enough TrueType to give a face the name a document calls it by, standard library only.

A table directory reader (:func:`read_tables`) and a writer (:func:`write_sfnt`).  Nothing
here interprets an outline.

The other half is :func:`relabel`, which is not a convenience.  See its docstring.
"""

from __future__ import annotations

import struct

__all__ = ["SfntError", "read_tables", "relabel", "write_sfnt"]


class SfntError(Exception):
    """A font file could not be read."""


# --------------------------------------------------------------------------------------
# Reading
# --------------------------------------------------------------------------------------


def read_tables(data: bytes) -> dict[bytes, bytes]:
    """A font file's tables, by tag, as raw bytes, in the order its directory lists them.

    Raises :class:`SfntError` for a file that is not a single TrueType/OpenType face.
    """
    if len(data) < 12:
        raise SfntError("font file is too short to hold an offset table")
    tag = data[:4]
    if tag == b"ttcf":
        raise SfntError("TrueType collections are not supported here")
    if tag not in (b"\x00\x01\x00\x00", b"OTTO", b"true", b"typ1"):
        raise SfntError(f"not a font file: leading bytes are {tag!r}")
    count = struct.unpack_from(">H", data, 4)[0]
    if 12 + 16 * count > len(data):
        raise SfntError("font table directory runs past the end of the file")
    tables: dict[bytes, bytes] = {}
    for i in range(count):
        entry = 12 + 16 * i
        name = data[entry : entry + 4]
        offset, length = struct.unpack_from(">II", data, entry + 8)
        if offset + length > len(data):
            raise SfntError(f"table {name!r} runs past the end of the file")
        tables[name] = data[offset : offset + length]
    return tables


#: ``name`` records this library reads or replaces.  1/2 are the RIBBI family and style,
#: 4 the full name, 6 the PostScript name, 16/17 the typographic family and style, which
#: override 1/2 for a family with more than four cuts.
_NAME_FAMILY = 1
_NAME_SUBFAMILY = 2
_NAME_UNIQUE_ID = 3
_NAME_FULL = 4
_NAME_POSTSCRIPT = 6
_NAME_TYPOGRAPHIC_FAMILY = 16
_NAME_TYPOGRAPHIC_SUBFAMILY = 17


def _name_records(data: bytes | None):
    if not data or len(data) < 6:
        return
    count, string_offset = struct.unpack_from(">HH", data, 2)
    for i in range(count):
        at = 6 + 12 * i
        if at + 12 > len(data):
            return
        platform, encoding, language, name_id, length, offset = struct.unpack_from(
            ">HHHHHH", data, at
        )
        start = string_offset + offset
        yield platform, encoding, language, name_id, data[start : start + length]


# --------------------------------------------------------------------------------------
# Writing
# --------------------------------------------------------------------------------------


def write_sfnt(tables: list[tuple[bytes, bytes]]) -> bytes:
    """Assemble tables into a TrueType file with correct checksums.

    The directory is sorted by tag, as the specification requires, and ``head``'s
    ``checkSumAdjustment`` is recomputed last, which is the only order in which it can
    come out right.
    """
    ordered = sorted(tables, key=lambda item: item[0])
    count = len(ordered)
    largest_power, entry_selector, remaining = 1, 0, count
    while remaining > 1:
        largest_power *= 2
        entry_selector += 1
        remaining //= 2
    search_range = largest_power * 16

    out = bytearray()
    out += struct.pack(
        ">IHHHH", 0x00010000, count, search_range, entry_selector,
        count * 16 - search_range,
    )
    directory_at = len(out)
    out += bytes(16 * count)

    total = 0
    head_at = None
    entries = []
    for tag, buf in ordered:
        offset = len(out)
        if tag == b"head":
            head_at = offset
        padded = buf + bytes(-len(buf) % 4)
        checksum = 0
        for i in range(0, len(padded), 4):
            checksum = (checksum + struct.unpack_from(">I", padded, i)[0]) & 0xFFFFFFFF
        entries.append((tag, checksum, offset, len(buf)))
        out += padded
        total = (total + checksum) & 0xFFFFFFFF

    at = directory_at
    for tag, checksum, offset, length in entries:
        struct.pack_into(">4sIII", out, at, tag, checksum, offset, length)
        at += 16

    prefix = bytes(out[: directory_at + 16 * count])
    for i in range(0, len(prefix), 4):
        total = (total + struct.unpack_from(">I", prefix, i)[0]) & 0xFFFFFFFF

    if head_at is not None:
        # 0xB1B0AFBA is the constant the TrueType specification defines for this field.
        struct.pack_into(">I", out, head_at + 8, (0xB1B0AFBA - total) & 0xFFFFFFFF)
    return bytes(out)


_STYLE_NAMES = {
    (False, False): "Regular",
    (True, False): "Bold",
    (False, True): "Italic",
    (True, True): "Bold Italic",
}


def relabel(data: bytes, family: str, *, bold: bool, italic: bool) -> bytes:
    """Rewrite a face's identity to the family and slot the deck assigned it.

    This is not cosmetic.  ``<p:embeddedFont><p:font typeface="X"/><p:bold r:id="Y"/>``
    is an assertion: *Y is the bold cut of X, for this deck*.  The file behind Y need not
    agree, and in the local corpus it frequently does not --
    ``ppt/fonts/MerriweatherSansLight-bold.fntdata`` decodes to a font whose ``name``
    table reads "Merriweather Sans / Regular" at ``usWeightClass`` 400, because PowerPoint
    had no Light Bold cut to embed and substituted one.  PowerPoint still draws bold
    "Merriweather Sans Light" runs with that file.

    Left alone, such a file is unaddressable: the SVG asks for
    ``font-family: 'Merriweather Sans Light'; font-weight: bold`` and the rasteriser's
    font database has it filed under "Merriweather Sans" at weight 400.  The face would be
    handed over and then silently passed over -- the same silent-substitution failure this
    subsystem exists to prevent, and one that would have looked fine in a screenshot
    because a *similar* face would have drawn in its place.

    So the identity fields are rewritten to what the deck says:

    * ``name`` 1/2/4/6 become the deck's typeface and the slot's style name, and 16/17
      (typographic family/subfamily) are dropped, because their whole purpose is to
      override 1/2 and here 1/2 are now the correct answer.  Every other record --
      copyright (0), trademark (7), licence (13) and licence URL (14) -- is preserved
      byte for byte, which matters for a file this library writes to disk.
    * ``OS/2.usWeightClass`` becomes 700 or 400.  Discarding the original is deliberate:
      a Light face filling a family's regular slot has to match ``font-weight: normal``,
      or the same non-match recurs one level down.
    * ``OS/2.fsSelection`` and ``head.macStyle`` get the slot's bold and italic bits.

    The measured widths come from this same file, so measure-equals-draw holds whatever
    the label says.
    """
    tables = dict(read_tables(data))

    tables[b"name"] = _rebuild_name(
        tables.get(b"name"), family, _STYLE_NAMES[(bold, italic)]
    )

    os2 = tables.get(b"OS/2")
    if os2 is not None and len(os2) >= 64:
        patched = bytearray(os2)
        struct.pack_into(">H", patched, 4, 700 if bold else 400)
        selection = struct.unpack_from(">H", patched, 62)[0]
        selection &= ~0x0061  # clear ITALIC, BOLD, REGULAR and OBLIQUE
        selection |= (0x20 if bold else 0) | (0x01 if italic else 0)
        if not bold and not italic:
            selection |= 0x40
        struct.pack_into(">H", patched, 62, selection)
        tables[b"OS/2"] = bytes(patched)

    head = tables.get(b"head")
    if head is not None and len(head) >= 46:
        patched = bytearray(head)
        mac_style = struct.unpack_from(">H", patched, 44)[0] & ~0x0003
        struct.pack_into(
            ">H", patched, 44, mac_style | (0x01 if bold else 0) | (0x02 if italic else 0)
        )
        tables[b"head"] = bytes(patched)

    return write_sfnt(list(tables.items()))


def _postscript_name(family: str, style: str) -> str:
    """``Family-Style`` with the characters the PostScript name grammar forbids removed."""
    forbidden = set(" [](){}<>/%")
    clean = "".join(
        c for c in f"{family}-{style}" if 33 <= ord(c) <= 126 and c not in forbidden
    )
    return clean[:63] or "EmbeddedFont-Regular"


def _rebuild_name(data: bytes | None, family: str, style: str) -> bytes:
    full = family if style == "Regular" else f"{family} {style}"
    replacements = {
        _NAME_FAMILY: family,
        _NAME_SUBFAMILY: style,
        _NAME_UNIQUE_ID: f"relabelled: {full}",
        _NAME_FULL: full,
        _NAME_POSTSCRIPT: _postscript_name(family, style),
    }
    dropped = set(replacements) | {_NAME_TYPOGRAPHIC_FAMILY, _NAME_TYPOGRAPHIC_SUBFAMILY}

    records: list[tuple[int, int, int, int, bytes]] = [
        record for record in _name_records(data) if record[3] not in dropped
    ]
    # Windows Unicode (3, 1, 0x409) and Macintosh Roman (1, 0, 0): fontconfig, DirectWrite
    # and fontdb between them read one or the other, and writing both costs ten records.
    for name_id, value in replacements.items():
        records.append((3, 1, 0x409, name_id, value.encode("utf-16-be")))
        records.append((1, 0, 0, name_id, value.encode("mac-roman", "replace")))
    records.sort(key=lambda record: record[:4])

    strings = bytearray()
    header = bytearray(struct.pack(">HHH", 0, len(records), 6 + 12 * len(records)))
    for platform, encoding, language, name_id, raw in records:
        header += struct.pack(
            ">HHHHHH", platform, encoding, language, name_id, len(raw), len(strings)
        )
        strings += raw
    return bytes(header + strings)
