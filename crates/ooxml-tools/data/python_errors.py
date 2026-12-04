#!/usr/bin/env python3
"""Write ``tests/golden/python_errors.json``: patterns made at random from the pieces of
Python's pattern syntax (seeded, so the file is the same each run), each with what the
Python the agents run on does with it: ``re.compile`` compiles it (``"pos": null``), or
raises ``re.error`` at ``"pos"`` (``re.error.pos``, 0 where it has none: 0.1's
``(error.pos or 0)``), or raises something else (``"other"``: a repeat count past ``re``'s
limit) -- the oracle ``ooxml_tools::pyre``'s refusal positions are tested against.

    python crates/ooxml-tools/data/python_errors.py [count] [--seed n] [--out path]   # 4000
"""

from __future__ import annotations

import json
import random
import re
import sys
import warnings
from pathlib import Path

HERE = Path(__file__).resolve().parent
OUT = HERE.parent / "tests" / "golden" / "python_errors.json"

PIECES = [
    "a", "b", "é", "1", "_", " ", "#", "\n", "-", ",", "}", "]", ">", "=", "!", ":", "|",
    "(", ")", "[", "[^", "]", "{", "{2}", "{1,3}", "{,2}", "{3,1}", "{1,}", "*", "+", "?",
    "*?", "++", ".", "^", "$", "\\", "\\d", "\\w", "\\s", "\\b", "\\B", "\\A", "\\Z",
    "\\x4", "\\x41", "\\u00e9", "\\u12", "\\U0001F600", "\\U00110000", "\\0", "\\07",
    "\\1", "\\2", "\\12", "\\400", "\\8", "\\q", "\\-", "\\N{", "(?", "(?:", "(?P<",
    "(?P<n>", "(?P<1>", "(?P=n)", "(?P=m)", "(?P", "(?#", "(?=", "(?!", "(?<=", "(?<!",
    "(?<", "(?>", "(?(", "(?(1)", "(?(n)", "(?(0)", "(?i)", "(?x)", "(?m:", "(?-i:",
    "(?i-i:", "(?L)", "(?a)", "(?au)", "(?t:", "(?-", "(?z)", "(?i", "a-z", "z-a",
    "\\d-z", "x{99999999999}",
]


def verdict(pattern: str) -> dict:
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        try:
            re.compile(pattern)
        except re.error as error:
            return {"pattern": pattern, "pos": error.pos or 0}
        except Exception:  # noqa: BLE001 -- OverflowError, ValueError: not re.error
            return {"pattern": pattern, "pos": None, "other": True}
    return {"pattern": pattern, "pos": None}


def patterns(count: int, seed: int = 20261204) -> list[str]:
    rng = random.Random(seed)
    out: list[str] = []
    seen: set[str] = set()
    while len(out) < count:
        pattern = "".join(rng.choice(PIECES) for _ in range(rng.randint(1, 7)))
        if pattern not in seen:
            seen.add(pattern)
            out.append(pattern)
    return out


def main(argv: list[str]) -> int:
    out = OUT
    if "--out" in argv:
        out = Path(argv[argv.index("--out") + 1])
        argv = [a for a in argv if a not in ("--out", str(out))]
    seed = 20261204
    if "--seed" in argv:
        seed = int(argv[argv.index("--seed") + 1])
        argv = [a for a in argv if a not in ("--seed", str(seed))]
    count = int(argv[0]) if argv else 4000
    rows = [verdict(p) for p in patterns(count, seed)]
    out.write_text(json.dumps(rows, ensure_ascii=False, indent=0) + "\n", encoding="utf-8")
    refused = sum(1 for r in rows if r["pos"] is not None)
    print(f"{len(rows)} patterns, {refused} refused by re.compile, "
          f"{sum(1 for r in rows if r.get('other'))} other", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
