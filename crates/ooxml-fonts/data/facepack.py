"""The packed measured tables ``ooxml-fonts`` reads (``office.rs``): one file, each face's rows
deflated on their own, so a face is inflated only when a deck names it.

Layout, little-endian::

    b"OXFP"  u32 version (2: a face's italic cuts' rows beside its upright's and bold's)  u32 count
    count x (u16 name length, name UTF-8, u32 offset, u32 length)   -- sorted by name
    the faces' blobs: zlib streams of their rows (``generate.face_rows``' lines, ``#``
    provenance lines first), offsets counted from the end of the index

Deflate output can differ between zlib builds, so a pack is compared by what it holds
(:func:`read`), never byte for byte.  Beside each pack its summary (``<pack>.txt``): per face its
name, packed and unpacked size and provenance, so a review reads what changed without the binary.
"""

from __future__ import annotations

import struct
import zlib
from pathlib import Path

MAGIC = b"OXFP"
VERSION = 2
#: The versions :func:`read` reads, to rewrite: 1's layout is 2's, without italic rows.
READABLE = (1, VERSION)


def write(path: Path, faces: dict[str, list[str]]) -> None:
    """Packs ``faces`` (name -> its rows) into ``path`` and writes its summary beside it."""
    names = sorted(faces)
    blobs = [zlib.compress(("\n".join(faces[name]) + "\n").encode("utf-8"), 9) for name in names]
    index, offset = [], 0
    for name, blob in zip(names, blobs):
        encoded = name.encode("utf-8")
        index.append(struct.pack("<H", len(encoded)) + encoded + struct.pack("<II", offset, len(blob)))
        offset += len(blob)
    path.write_bytes(MAGIC + struct.pack("<II", VERSION, len(names)) + b"".join(index) + b"".join(blobs))
    summary = [f"# {path.name}: face, packed bytes, unpacked bytes, provenance (generated with the pack)"]
    for name, blob in zip(names, blobs):
        rows = faces[name]
        note = " / ".join(row[2:] for row in rows if row.startswith("# "))
        summary.append(f"{name}\t{len(blob)}\t{len(chr(10).join(rows)) + 1}\t{note}")
    summary_path(path).write_text("\n".join(summary) + "\n", encoding="utf-8", newline="\n")


def read(path: Path) -> dict[str, list[str]]:
    """``path``'s faces, name -> rows; empty where there is no pack."""
    if not path.exists():
        return {}
    data = path.read_bytes()
    if data[:4] != MAGIC:
        raise SystemExit(f"{path}: not a face pack")
    version, count = struct.unpack_from("<II", data, 4)
    if version not in READABLE:
        raise SystemExit(f"{path}: pack version {version}, expected {VERSION}")
    at, entries = 12, []
    for _ in range(count):
        (size,) = struct.unpack_from("<H", data, at)
        name = data[at + 2:at + 2 + size].decode("utf-8")
        offset, length = struct.unpack_from("<II", data, at + 2 + size)
        entries.append((name, offset, length))
        at += 2 + size + 8
    return {name: zlib.decompress(data[at + offset:at + offset + length]).decode("utf-8").splitlines()
            for name, offset, length in entries}


def holds(path: Path, faces: dict[str, list[str]]) -> bool:
    """Whether ``path`` is a pack of this :data:`VERSION` holding ``faces``: compared by content,
    as deflate output can differ between zlib builds."""
    if not path.exists() or struct.unpack_from("<I", path.read_bytes(), 4)[0] != VERSION:
        return False
    return read(path) == faces


def summary_path(path: Path) -> Path:
    return path.with_suffix(".txt")
