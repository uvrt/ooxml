"""CPython's answers for the Python-behaviour helpers that have one home in the crates
(``ooxml_base::pyfmt``/``pynum``/``pystr``/``difflib``, ``ooxml_xml::escape``,
``ooxml_zip::crc32``): the cases their tests read.

    python3.12 tools/pyfmt_cases.py
        Writes crates/ooxml-base/tests/data/pyfmt/*.txt,
        crates/ooxml-xml/tests/data/escape/cases.txt and crates/ooxml-zip/tests/data/crc32.txt
        from this CPython. Run it with CPython
        3.12 (the version the gates run): it refuses another version. The cases are drawn
        from a fixed seed, so a run writes the same files.

Every line is space-separated; text is written as the hex of its UTF-8 bytes (``-`` for
empty), a float as the hex of its bits.
"""

from __future__ import annotations

import difflib
import html
import random
import struct
import sys
import zlib
from pathlib import Path
from xml.sax.saxutils import escape, quoteattr

ROOT = Path(__file__).resolve().parents[1]
BASE = ROOT / "crates" / "ooxml-base" / "tests" / "data" / "pyfmt"
XML = ROOT / "crates" / "ooxml-xml" / "tests" / "data" / "escape"
ZIP = ROOT / "crates" / "ooxml-zip" / "tests" / "data"

#: Characters the escapes and parsers treat specially, and some that they must not.
ALPHABET = "&<>\"'\t\n\r ab_1+-.eé  \x1c€\U0001f600;#x"


def hexed(text: str) -> str:
    return text.encode("utf-8").hex() or "-"


def bits(value: float) -> str:
    return struct.pack(">d", value).hex()


def text(rng: random.Random, most: int = 12) -> str:
    return "".join(rng.choice(ALPHABET) for _ in range(rng.randint(0, most)))


def floats(rng: random.Random, count: int) -> list[float]:
    fixed = [0.0, -0.0, 1.0, -1.5, 0.5, 2.5, 1e-4, 9.99995e-5, 999999.5, 1e6, 123456.5, 1e16,
             1e-5, 0.1 + 0.2, 1 / 3, 1234.5678, 9.9999996, 5e-324, 1.7976931348623157e308,
             float("inf"), float("-inf"), float("nan")]
    out = list(fixed)
    while len(out) < count:
        kind = rng.random()
        if kind < 0.4:
            value = struct.unpack(">d", rng.getrandbits(64).to_bytes(8, "big"))[0]
        elif kind < 0.8:
            value = rng.uniform(-1, 1) * 10 ** rng.randint(-8, 20)
        else:
            value = round(rng.uniform(-1000, 1000), rng.randint(0, 6))
        out.append(value)
    return out


def general(rng: random.Random) -> list[str]:
    lines = []
    for value in floats(rng, 400):
        for precision in (1, 3, 6, 10, 15, 17):
            lines.append(f"{bits(value)} {precision} {format(value, f'.{precision}g')}")
    return lines


def modulo(rng: random.Random) -> list[str]:
    values = floats(rng, 300)
    lines = []
    for _ in range(1500):
        x, y = rng.choice(values), rng.choice(values)
        try:
            result = x % y
        except ZeroDivisionError:
            continue
        lines.append(f"{bits(x)} {bits(y)} {bits(result)}")
    return lines


def integers(rng: random.Random) -> list[str]:
    pieces = ["1", "23", "_", "+", "-", " ", "\t", "\x1c", "　", "0", "9", "x", ".", "e", "١"]
    seen, lines = set(), []
    while len(lines) < 1500:
        candidate = "".join(rng.choice(pieces) for _ in range(rng.randint(0, 6)))
        if candidate in seen:
            continue
        seen.add(candidate)
        try:
            value = int(candidate)
        except ValueError:
            value = None
        if value is not None and not -(2**63) <= value < 2**63:
            value = None
        lines.append(f"{hexed(candidate)} {'None' if value is None else value}")
    return lines


def float_texts(rng: random.Random) -> list[str]:
    pieces = ["1", "5", "_", "+", "-", ".", "e", "E", " ", "\t", "\x1c", "\u3000", "inf", "nan", "Infinity", "x", "\u0661"]
    seen, lines = set(), []
    while len(lines) < 1500:
        candidate = "".join(rng.choice(pieces) for _ in range(rng.randint(0, 6)))
        if candidate in seen:
            continue
        seen.add(candidate)
        try:
            value = bits(float(candidate))
        except ValueError:
            value = "None"
        lines.append(f"{hexed(candidate)} {value}")
    return lines


def ratios(rng: random.Random) -> list[str]:
    lines = []
    for _ in range(800):
        a = "".join(rng.choice("abcde-") for _ in range(rng.randint(0, 10)))
        b = "".join(rng.choice("abcde-") for _ in range(rng.randint(0, 10)))
        lines.append(f"{hexed(a)} {hexed(b)} {difflib.SequenceMatcher(None, a, b).ratio()!r}")
    return lines


def close(rng: random.Random) -> list[str]:
    lines = []
    for _ in range(200):
        options = sorted({"".join(rng.choice("abcd-") for _ in range(rng.randint(1, 6))) for _ in range(12)})
        word = "".join(rng.choice("abcd-") for _ in range(rng.randint(1, 6)))
        found = difflib.get_close_matches(word, options, 6, 0.5)
        lines.append(" ".join([hexed(word), ",".join(map(hexed, options)), ",".join(map(hexed, found)) or "-"]))
    return lines


def crcs(rng: random.Random) -> list[str]:
    return [f"{hexed(t)} {zlib.crc32(t.encode('utf-8')):08x}" for t in (text(rng, 40) for _ in range(200))]


def escapes(rng: random.Random) -> list[str]:
    lines = []
    for _ in range(600):
        t = text(rng)
        lines.append(" ".join([hexed(t), hexed(escape(t)), hexed(quoteattr(t)), hexed(html.escape(t, quote=True))]))
    return lines


def write(path: Path, lines: list[str]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> int:
    if sys.version_info[:2] != (3, 12):
        print("run with CPython 3.12, the version the gates run", file=sys.stderr)
        return 2
    rng = random.Random(20261215)
    write(BASE / "general.txt", general(rng))
    write(BASE / "mod.txt", modulo(rng))
    write(BASE / "int.txt", integers(rng))
    write(BASE / "float.txt", float_texts(rng))
    write(BASE / "ratio.txt", ratios(rng))
    write(BASE / "close.txt", close(rng))
    write(ZIP / "crc32.txt", crcs(rng))
    write(XML / "cases.txt", escapes(rng))
    return 0


if __name__ == "__main__":
    sys.exit(main())
