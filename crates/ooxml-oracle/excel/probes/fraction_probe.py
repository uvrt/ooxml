#!/usr/bin/env python3
"""Which fraction Excel shows of a number through a fraction code (round 72, R1b): a made-up
workbook, one row per value and code -- ``number_text_probe``'s workbook, column B each value
with the code as its number format -- opened by Excel started in en_US and each B cell's text
read as Excel shows it (``string value``, Range.Text).

The values: edge cases (zero, whole numbers, values that round to a whole number or to 0,
halfway between two fractions over a fixed denominator, very small and very large, negatives,
text) and made-up values from a seeded generator, through codes with an integer part
(``# ?/?``, ``# ??/??``, ``# ???/???``), without one (``?/?``, ``??/??``, ``???/???``), fixed
denominators (``?/2`` .. ``?/100``, ``# ?/8``) and a code with a text section.

    python crates/ooxml-oracle/excel/probes/fraction_probe.py

writes crates/ooxml-oracle/excel/observations/fraction-excel-en_US.json (``Session.launch``:
``-AppleLocale`` and ``-AppleLanguages`` for the run, nothing of the machine's settings changes).
"""

from __future__ import annotations

import json
import math
import random
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
import number_text_probe as ntp  # noqa: E402

OUT = HERE.parent / "observations" / "fraction-excel-en_US.json"
LOCALE = "en_US"

#: Codes whose denominator Excel chooses, with and without an integer part.
FITTED = ("# ?/?", "# ??/??", "# ???/???", "?/?", "??/??", "???/???", "0 ??/??")
#: Codes with a fixed denominator.
FIXED = ("?/2", "?/4", "?/8", "?/16", "?/10", "?/100", "# ?/8", "# ??/100")
#: A code with negative, zero and text sections.
SECTIONS = '# ??/??;(# ??/??);"zero";"t:"@'

EDGES = (
    0.0, 1.0, -1.0, 2.0, 0.5, -0.5, 2.75, -2.75, 0.25, 0.75, 1 / 3, 2 / 3, -1 / 3, 1 / 7, 0.1,
    0.999, 0.9999, 0.99999, 0.999999, 0.001, 0.0001, 0.00001, 1e-7, 1e-12, -0.0001, -0.999,
    0.04, 0.05, 0.051, 0.06, 0.94, 0.95, 0.96, 0.0049, 0.005, 0.0051, 0.995, 0.9951, 0.9949,
    math.pi, math.e, math.sqrt(2), (1 + math.sqrt(5)) / 2, 0.6045196759, 1.6045196759,
    46037.6045196759, -46037.6045196759, 1234.5678, -1234.5678, 1234567.891, 123456789.123,
    10000000000.37, 1e15, 12345678901234.5, 99999.99999, 0.0625, 0.1875, 0.3125, 0.4375,
    0.03125, 0.09375, 0.15625, 0.46875, 0.53125, 0.96875, 0.125, 0.375, 0.625, 0.875, 0.15,
    0.35, 0.45, 0.55, 0.65, 0.85, 0.015, 0.025, 0.035, 0.125, 0.045, 0.955, 0.985, 1.5, 2.25,
    0.333, 0.3333, 0.33333, 0.142857, 0.1428571, 0.66, 0.666, 0.6666, 0.7071, 0.70710678,
    0.31831, 0.5772156649, 0.4142135624, 0.2360679775, 0.0123456789, 0.987654321,
    # where a numerator stops fitting: over a fixed denominator and a chosen one
    16383.5, 16384.0, 4095.875, 4096.0, 327.67, 327.68, 32767.0, 32768.0, 2147483647.0,
    2147483648.0, 1073741823.5, 1073741824.5, 2147483647.5, 715827882.3333334, 3000000000.0,
    4294967295.0, 4294967296.0, 268435455.875, 268435456.125,
)


def made_up(count: int, seed: int, scale: float, digits: int) -> list[float]:
    rng = random.Random(seed)
    return [float(f"{rng.random() * scale:.{digits}g}") for _ in range(count)]


#: Made-up values: in (0, 1) at 10 significant digits, with an integer part, short ones.
RANDOM = made_up(160, 72, 1.0, 10) + made_up(40, 721, 1000.0, 12) + made_up(40, 722, 1.0, 4)


def values() -> list[float]:
    return list(dict.fromkeys((*EDGES, *RANDOM)))


def cases() -> list[tuple[str, object, str]]:
    numbers = values()
    out = [("number", v, code) for code in FITTED for v in numbers]
    out += [("number", v, code) for code in FIXED for v in numbers]
    out += [("number", v, SECTIONS) for v in EDGES]
    out += [("text", "abc", code) for code in (SECTIONS, "# ??/??", "?/8")]
    return out


#: Rows per workbook: each run is read within the session's time limit.
CHUNK = 700


def main() -> int:
    rows = cases()
    shown: dict[int, str] = {}
    with oracle.session() as excel:
        excel.launch(LOCALE, "en-US")
        for start in range(0, len(rows), CHUNK):
            part = rows[start:start + CHUNK]
            shown_file = oracle.ORACLE_DIR / f"fraction-{start}-shown.txt"
            outcome = excel.operate(ntp.workbook(part), [f"text|Fmt|B1:B{len(part)}|{shown_file}"],
                                    name=f"fraction-{start}", script=oracle.VALUES_SCRIPT)
            if outcome.outcome != "ok" or not shown_file.exists():
                print(f"Excel: {outcome.outcome} {outcome.detail}")
                return 1
            for line in shown_file.read_text(encoding="utf-8").splitlines():
                address, _, text = line.partition("\t")
                if address.startswith("B"):
                    shown[start + int(address[1:])] = text
    observed = {
        "_about": (
            "Which fraction Excel for Mac shows of a number through a fraction code (round 72, "
            "R1b): each case a cell holding the value with the code as its number format, its "
            "column wide enough for every number, read as Excel shows it (string value, "
            "Range.Text), Excel started in en_US. Made-up values. Regenerate with python "
            "crates/ooxml-oracle/excel/probes/fraction_probe.py."),
        "excel": ntp.oracle_version(),
        "locale": LOCALE,
        "launched": True,
        "cases": [{"kind": kind, "value": value, "code": code, "shown": shown.get(n)}
                  for n, (kind, value, code) in enumerate(rows, 1)],
    }
    OUT.write_text(json.dumps(observed, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {OUT}: {len(rows)} cases")
    return 0


if __name__ == "__main__":
    sys.exit(main())
