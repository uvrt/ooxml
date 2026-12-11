#!/usr/bin/env python3
"""What Excel makes of a CSV it opens (ph5-data step 4, ooxml-data's locale readings): made-up
CSV files opened by Excel as it opens such a file (``Session.open_text``), under each locale
Excel is started in (``-AppleLocale`` for the run only), saved as a .xlsx and read back: each
cell's stored value, its type and its number format.

- ``delimiters``: one file per delimiter (`,`, `;`, tab, and a ``sep=;`` first line): which
  splits into columns under which locale;
- ``values``: one quoted value per line, numbers and dates written for several locales, in
  UTF-8 with a byte order mark (without one, Excel reads a CSV in the system's code page);
- ``per_cell``: a column of ``03/04/2026`` and ``13/04/2026`` unquoted, whether Excel reads
  each cell on its own (ooxml-data decides a column on all its values);
- ``conversions`` (en_US only, each value in a file and an Excel of its own, last): values
  Excel's automatic data conversion takes (leading zeros, more than 15 digits, an ``E``
  exponent). Opening such a CSV, Excel asks whether to convert (``Convert``, ``Don't
  Convert``); the probe does not answer, and records the outcome: that dialog, or a hang
  when the screen is locked and the dialog cannot be seen.

    python crates/ooxml-oracle/excel/probes/csv_open_probe.py [locale ...]

writes crates/ooxml-oracle/excel/observations/csv-open-excel.json (default locales: en_US,
en_GB, nl_NL, de_DE, fr_FR, ja_JP).
"""

from __future__ import annotations

import json
import re
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "csv-open-excel.json"
LOCALES = ("en_US", "en_GB", "nl_NL", "de_DE", "fr_FR", "ja_JP")
NS = {"m": "http://schemas.openxmlformats.org/spreadsheetml/2006/main"}

DELIMITERS = {
    "comma": "a,b,c\r\n1,2,3\r\n",
    "semicolon": "a;b;c\r\n1;2;3\r\n",
    "tab": "a\tb\tc\r\n1\t2\t3\r\n",
    "sep_line": "sep=;\r\na;b;c\r\n1;2;3\r\n",
}

VALUES = (
    # Numbers.
    "1,234.56", "1.234,56", "1 234,56", "1 234,56", "1 234,56", "1,234", "1.234",
    "1,234,567", "1.234.567", "(12.5)", "(12,5)", "12-", "-12", "+12", "12%", "12,5 %", "12.5 %",
    "12,5%", " 42 ", " 1,5 ", ".5", ",5", "-.5", "3.", "5,", "1,23", "1.2.3", "$12", "€ 12", "1775000000",
    "1775000000000",
    # Dates.
    "03/04/2026", "13/04/2026", "04/13/2026", "3.4.2026", "03.04.2026", "03-04-2026", "2026/04/03",
    "2026.04.03", "2026-4-3", "2026-04-03", "03/04/26", "03/04/29", "03/04/30", "03/04/49", "03/04/50", " 03/04/2026 ", "03/04/2026 13:45",
    "03/04/2026 1:45 PM", "03/04/2026 13:45:10.250", "2026-04-03 13:45", "2026-04-03T13:45:00",
    "2026-04-03T13:45:00+02:00", "1.5", "5 Jan 2026", "10:30", "TRUE", "WAHR", "VRAI",
)

PER_CELL = "03/04/2026\r\n13/04/2026\r\n"

#: Values Excel's automatic data conversion takes; each opened alone, under en_US.
CONVERSIONS = ("007", "9007199254740993", "1e3")


def values_csv() -> str:
    return "\ufeff" + "".join(f'"{v}"\r\n' for v in VALUES)


def formats(archive: zipfile.ZipFile) -> list[str]:
    """Each cell style's number format: its code, or ``builtin <id>``."""
    try:
        styles = ElementTree.fromstring(archive.read("xl/styles.xml"))
    except KeyError:
        return []
    codes = {f.get("numFmtId"): f.get("formatCode") for f in styles.iterfind("m:numFmts/m:numFmt", NS)}
    out = []
    for xf in styles.iterfind("m:cellXfs/m:xf", NS):
        n = xf.get("numFmtId", "0")
        out.append(codes.get(n) or f"builtin {n}")
    return out


def cells(saved: Path) -> dict[str, dict[str, str]]:
    """Each cell of the saved workbook's first sheet: its value, type and number format."""
    with zipfile.ZipFile(saved) as archive:
        names = archive.namelist()
        shared = []
        if "xl/sharedStrings.xml" in names:
            root = ElementTree.fromstring(archive.read("xl/sharedStrings.xml"))
            shared = ["".join(t.text or "" for t in si.iter(f"{{{NS['m']}}}t")) for si in root.iterfind("m:si", NS)]
        styles = formats(archive)
        sheet = next(n for n in sorted(names) if re.fullmatch(r"xl/worksheets/sheet\d+\.xml", n))
        root = ElementTree.fromstring(archive.read(sheet))
    out = {}
    for c in root.iter(f"{{{NS['m']}}}c"):
        kind = c.get("t", "n")
        v = c.find("m:v", NS)
        text = v.text if v is not None else "".join(t.text or "" for t in c.iter(f"{{{NS['m']}}}t"))
        if kind == "s" and text is not None:
            text = shared[int(text)]
        style = int(c.get("s", "0"))
        out[c.get("r")] = {"value": text or "", "type": kind,
                           "format": styles[style] if style < len(styles) else "builtin 0"}
    return out


def measure(locale: str) -> dict[str, object] | str:
    files = {**DELIMITERS, "values": values_csv(), "per_cell": PER_CELL}
    found: dict[str, object] = {}
    with oracle.session() as excel:
        excel.launch(locale, locale.split("_")[0] + "-" + locale.split("_")[-1])
        for name, text in files.items():
            outcome = excel.open_text(text.encode("utf-8"), name=f"csv-open-{locale}-{name}")
            if outcome.outcome != "ok" or outcome.saved is None:
                return f"{name}: {outcome.outcome} {outcome.detail}"
            found[name] = cells(outcome.saved)
    values = found.pop("values")
    assert isinstance(values, dict)
    found["values"] = [{"text": t, **values.get(f"A{n}", {})} for n, t in enumerate(VALUES, 1)]
    return found


def conversion(value: str) -> dict[str, object]:
    """``value`` alone in a CSV, opened by an Excel of its own under en_US: its cell, or the
    outcome when Excel did not save it."""
    with oracle.session() as excel:
        excel.launch("en_US", "en-US")
        outcome = excel.open_text(f'"{value}"\r\n'.encode(), name="csv-open-conversion")
        if outcome.outcome != "ok" or outcome.saved is None:
            return {"text": value, "outcome": outcome.outcome, "detail": outcome.detail}
        return {"text": value, **cells(outcome.saved).get("A1", {})}


def main(argv: list[str]) -> int:
    locales = tuple(argv) or LOCALES
    measured = {}
    for locale in locales:
        found = measure(locale)
        if isinstance(found, str):
            print(f"Excel under {locale}: {found}")
            return 1
        measured[locale] = found
    conversions = [conversion(v) for v in CONVERSIONS] if "en_US" in locales else []
    observed = {
        "_about": (
            "What Excel for Mac makes of a CSV it opens, per locale Excel was started in "
            "(-AppleLocale for the run): each cell's stored value, type (n: number or date serial, "
            "s/str/inlineStr: text, b: boolean) and number format, of made-up files: delimiters, "
            "values (one quoted value per line, in VALUES order) and per_cell; conversions: values "
            "of Excel's automatic data conversion, each alone under en_US, with the outcome "
            "where Excel did not save (its question whether to convert, not answered). "
            "Regenerate with "
            "python crates/ooxml-oracle/excel/probes/csv_open_probe.py."),
        "excel": oracle_version(),
        "locales": measured,
        "conversions": conversions,
    }
    OUT.write_text(json.dumps(observed, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {OUT}: {len(VALUES)} values under {', '.join(locales)}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
