"""Untrusted fonts (a document's embedded faces, a font folder) whose ``cmap`` or ``kern``
ranges are laid over each other again and again: refused in a moment, not read for
hours.  The Rust reader's fuzz timeout (``glyph_ink``), the same tables made up here."""

from __future__ import annotations

import struct
import time

from ooxml_common.fonts import office


def _cmap(fmt_body: bytes, key: tuple[int, int] = (3, 1)) -> bytes:
    return struct.pack(">HHHHI", 0, 1, *key, 12) + fmt_body


def _format12(groups: list[tuple[int, int, int]]) -> bytes:
    body = struct.pack(">HHIII", 12, 0, 16 + 12 * len(groups), 0, len(groups))
    return body + b"".join(struct.pack(">III", *g) for g in groups)


def _format4(segments: list[tuple[int, int]]) -> bytes:
    n = len(segments)
    body = struct.pack(">HHHHHHH", 4, 0, 0, 2 * n, 0, 0, 0)
    body += struct.pack(f">{n}H", *(end for _, end in segments)) + b"\0\0"
    body += struct.pack(f">{n}H", *(start for start, _ in segments))
    return body + struct.pack(f">{n}h", *([1] * n)) + struct.pack(f">{n}H", *([0] * n))


def _made_up_font() -> bytes:
    """The Rust reader's regression font (``crates/ooxml-fonts/tests/data/
    cmap-groups-laid-over.ttf``, byte for byte; ``*.ttf`` is not committed here): ``head``
    and a ``cmap`` whose one (3, 0) format 12 subtable states 200 groups, each claiming
    every code point."""
    head = bytearray(54)
    head[18:20] = struct.pack(">H", 1000)
    tables = sorted([(b"cmap", _cmap(_format12([(0, 0x10FFFF, 1)] * 200), (3, 0))), (b"head", bytes(head))])
    out = struct.pack(">IHHHH", 0x00010000, len(tables), 32, 1, 0)
    body = b""
    for tag, data in tables:
        out += tag + struct.pack(">III", 0, 12 + 16 * len(tables) + len(body), len(data))
        body += data + b"\0" * (-len(data) % 4)
    return out + body


def _quick(read, *args):
    started = time.perf_counter()
    out = read(*args)
    assert time.perf_counter() - started < 1.0
    return out


def test_kern_subtables_laid_over_each_other_are_read_no_further_than_the_table_holds():
    # 65,535 subtables of length 0, each the same one of 10,000 pairs.
    pairs = b"".join(struct.pack(">HHh", k, k, 1) for k in range(10_000))
    table = struct.pack(">HH", 0, 0xFFFF) + struct.pack(">HHHHHHH", 0, 0, 1, 10_000, 0, 0, 0) + pairs
    assert len(_quick(office.read_legacy_kern, table)) == 10_000
    # Apple's header: 2^32 - 1 subtables, the first of length 0 and not format 0.
    table = struct.pack(">II", 0x00010000, 0xFFFFFFFF) + struct.pack(">IHH", 0, 2, 0)
    assert _quick(office.read_legacy_kern, table) == {}




