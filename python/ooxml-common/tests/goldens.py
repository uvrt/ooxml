"""The golden-output harness of the metafile players: made-up EMF, WMF and DIB inputs
(``tests/metafile_sweep.py``), what this package makes of them under ``tests/golden/metafiles``.

The goldens are a photograph of this package's own output on the day they were written:
they say that the output *changed*, never that it is *right*.

Regenerate after a deliberate change with ``python -m pytest tests/test_goldens.py
--update-goldens``.  The flag rewrites the files and *skips* rather than passes, so it can
never make a run green; read the diff before committing it.

The rest of ``tests/fixtures/`` and ``tests/golden/`` (charts, scenes, presets) is the
data of the Rust goldens in ``crates/ooxml-oracle/tests/integration``, which read it in place.
"""

from __future__ import annotations

import dataclasses
import enum
import hashlib
import re
import struct
import zlib
from pathlib import Path

import pytest

HERE = Path(__file__).resolve().parent
GOLDEN = HERE / "golden"


def png_identity(data: bytes) -> str:
    """A PNG as its size, colour type and the SHA-256 of its *inflated* image data: the
    pixels, whichever zlib build deflated them (deflate output differs between builds,
    and the goldens are checked on every platform)."""
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        return f"not-png:{hashlib.sha256(data).hexdigest()[:16]}"
    offset, idat, head = 8, b"", ""
    while offset + 8 <= len(data):
        (length,) = struct.unpack_from(">I", data, offset)
        tag, body = data[offset + 4 : offset + 8], data[offset + 8 : offset + 8 + length]
        if tag == b"IHDR":
            width, height, depth, colour = struct.unpack_from(">IIBB", body)
            head = f"{width}x{height}:{depth}:{colour}"
        elif tag == b"IDAT":
            idat += body
        else:
            head += f":{tag.decode('latin-1')}" if tag != b"IEND" else ""
        offset += 12 + length
    try:
        pixels = hashlib.sha256(zlib.decompress(idat)).hexdigest()[:16]
    except zlib.error:
        pixels = "undecodable"
    return f"{head}:{pixels}"


_PNG_URI = re.compile(r"data:image/png;base64,([A-Za-z0-9+/=]+)")


def stable(svg: str) -> str:
    """``svg`` with each embedded PNG written as :func:`png_identity`."""
    import base64

    return _PNG_URI.sub(lambda found: "data:image/png;pixels," + png_identity(base64.b64decode(found.group(1))), svg)


def dump(value):
    """A model (dataclasses all the way down) as JSON-able data: each dataclass a dict
    led by its class name, its fields that differ from their defaults after it."""
    if dataclasses.is_dataclass(value) and not isinstance(value, type):
        out = {"@": type(value).__name__}
        for item in dataclasses.fields(value):
            current = getattr(value, item.name)
            if item.default is not dataclasses.MISSING and _same(current, item.default):
                continue
            if item.default_factory is not dataclasses.MISSING and _same(current, item.default_factory()):
                continue
            out[item.name] = dump(current)
        return out
    if isinstance(value, enum.Enum):
        return value.value
    if isinstance(value, dict):
        return {str(key): dump(item) for key, item in value.items()}
    if isinstance(value, (list, tuple)):
        return [dump(item) for item in value]
    if isinstance(value, (bytes, bytearray)):
        return {"bytes": len(value), "sha256": hashlib.sha256(value).hexdigest()[:16]}
    if isinstance(value, float):
        return round(value, 6)
    if value is None or isinstance(value, (str, int, bool)):
        return value
    return repr(value)


def _same(current, default) -> bool:
    try:
        return type(current) is type(default) and current == default
    except Exception:  # noqa: BLE001 -- an incomparable value is simply written
        return False


def check(request, path: Path, produced: str) -> None:
    """``produced`` must be ``path``'s bytes; with ``--update-goldens`` it becomes them
    and the test skips."""
    if request.config.getoption("--update-goldens"):
        path.parent.mkdir(parents=True, exist_ok=True)
        if not path.exists() or path.read_text(encoding="utf-8") != produced:
            path.write_text(produced, encoding="utf-8", newline="\n")
        pytest.skip(f"golden written: {path.relative_to(HERE)}")
    assert path.exists(), (
        f"no golden at {path.relative_to(HERE)}; write it with "
        "`python -m pytest tests/test_goldens.py --update-goldens` and read it before committing"
    )
    expected = path.read_text(encoding="utf-8")
    if produced != expected:
        failed = HERE / "golden-diffs" / path.relative_to(GOLDEN)
        failed.parent.mkdir(parents=True, exist_ok=True)
        failed.write_text(produced, encoding="utf-8", newline="\n")
        pytest.fail(
            f"{path.relative_to(HERE)} changed; the new output is at {failed.relative_to(HERE)}. "
            "If the change is meant, rewrite the goldens with --update-goldens and say in the "
            "commit which change the new bytes are.",
            pytrace=False,
        )
