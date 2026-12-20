#!/usr/bin/env python3
"""What Excel shows of a value styled with a built-in number format id (0-81) when the file
holds no ``numFmt`` for it (round 72, R1a): a made-up workbook, one row per id and value --
column A the id, column B the value with a cell format whose ``numFmtId`` is that id and no
``numFmts`` in the styles -- opened by Excel and each B cell's text read as Excel shows it
(``string value``, Range.Text: ``excel_values.applescript``'s ``text`` step).  From the file
Excel saves, each B cell's ``numFmtId`` and, where Excel writes one, its ``formatCode``: the
code Excel resolved the id to (currency and accounting ids are written out).  Below them, the
locale's month and day names through ``mmm``, ``mmmm``, ``ddd`` and ``dddd`` (``names``).

Built-in ids follow the locale Excel runs in (round 72 plan: id 14 is 1/15/26 in en_US,
15/01/2026 in en_GB), so the probe takes the locale Excel is started in:

    python crates/ooxml-oracle/excel/probes/builtin_formats_probe.py --locale nl_BE

writes crates/ooxml-oracle/excel/observations/builtin-formats-excel-nl_BE.json (``Session.launch``:
``-AppleLocale`` and ``-AppleLanguages`` for the run, nothing of the machine's settings changes).
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
import number_text_probe as ntp  # noqa: E402

#: The ids: every one §18.8.30 or Excel knows up to 81.
IDS = tuple(range(82))
#: Each id shows: 2026-01-15 14:30:30.5, the same day, a time, a time past a day, 2026-10-21
#: 06:00, negatives, zero and a text.
VALUES = (("number", 46037.6045196759), ("number", 46037.0), ("number", 0.6045196759),
          ("number", 1.6045196759), ("number", 46316.25), ("number", -1234.5), ("number", -0.5),
          ("number", 0.0), ("text", "abc"))


#: The locale's month and day names, through codes the file gives (ids 164 on): the 15th of
#: each month of 2026, and Monday 12 to Sunday 18 January 2026.
NAME_CODES = ("mmm", "mmmm", "ddd", "dddd")
MONTHS = (46037.0, 46068.0, 46096.0, 46127.0, 46157.0, 46188.0, 46218.0, 46249.0, 46280.0,
          46310.0, 46341.0, 46371.0)
DAYS = tuple(46034.0 + n for n in range(7))


def cases() -> list[tuple[int, str, object]]:
    return [(i, kind, value) for i in IDS for kind, value in VALUES]


def name_cases() -> list[tuple[str, float]]:
    return [(code, value) for code in NAME_CODES for value in (MONTHS if code.startswith("m") else DAYS)]


def workbook(rows: list[tuple[int, str, object]]) -> bytes:
    """``number_text_probe``'s workbook with its styles and sheet replaced: no ``numFmts``,
    one cell format per id."""
    src = zipfile.ZipFile(io.BytesIO(ntp.workbook([("number", 0, "General")])))
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name in src.namelist():
            text = src.read(name).decode()
            if name == "xl/styles.xml":
                text = re.sub(r"<numFmts.*?</numFmts>", "", text)
                text = text.replace("<fonts", "<numFmts count=\"{}\">{}</numFmts><fonts".format(
                    len(NAME_CODES), "".join(f'<numFmt numFmtId="{164 + n}" formatCode="{code}"/>'
                                             for n, code in enumerate(NAME_CODES))), 1)
                xfs = '<xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>' + "".join(
                    f'<xf numFmtId="{i}" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/>'
                    for i in (*IDS, *range(164, 164 + len(NAME_CODES))))
                text = re.sub(r"<cellXfs.*?</cellXfs>",
                              f'<cellXfs count="{len(IDS) + len(NAME_CODES) + 1}">{xfs}</cellXfs>', text)
            if name == "xl/worksheets/sheet1.xml":
                body = "".join(
                    f'<row r="{n}"><c r="A{n}"><v>{i}</v></c>'
                    f'{ntp.cell_xml(f"B{n}", kind, value, IDS.index(i) + 1)}</row>'
                    for n, (i, kind, value) in enumerate(rows, 1)) + "".join(
                    f'<row r="{n}"><c r="B{n}" s="{len(IDS) + 1 + NAME_CODES.index(code)}"><v>{value!r}</v></c></row>'
                    for n, (code, value) in enumerate(name_cases(), len(rows) + 1))
                text = re.sub(r"<sheetData>.*</sheetData>", f"<sheetData>{body}</sheetData>", text)
            archive.writestr(name, text)
    return out.getvalue()


def saved_formats(saved: Path) -> dict[int, tuple[int, str | None]]:
    """Each B row of the saved file: the ``numFmtId`` of its cell format and the code Excel
    wrote for it (``None`` where it wrote none: a built-in it leaves implied)."""
    with zipfile.ZipFile(saved) as archive:
        styles = archive.read("xl/styles.xml").decode()
        sheet = archive.read("xl/worksheets/sheet1.xml").decode()
    codes = {}
    for attrs in re.findall(r"<numFmt ([^>]*)/>", styles):
        num = re.search(r'numFmtId="(\d+)"', attrs)
        code = re.search(r'formatCode="([^"]*)"', attrs)
        if num and code:
            codes[int(num.group(1))] = (code.group(1).replace("&quot;", '"').replace("&amp;", "&")
                                        .replace("&lt;", "<").replace("&gt;", ">"))
    cell_xfs = re.search(r"<cellXfs.*?</cellXfs>", styles, re.S).group(0)
    xf_ids = [int(x) for x in re.findall(r'<xf [^>]*?numFmtId="(\d+)"', cell_xfs)]
    out = {}
    for row, style in re.findall(r'<c r="B(\d+)"(?: [^>]*?)? s="(\d+)"', sheet):
        num = xf_ids[int(style)]
        out[int(row)] = (num, codes.get(num))
    return out


def main(argv: list[str]) -> int:
    locale = argv[argv.index("--locale") + 1] if "--locale" in argv else "en_US"
    rows = cases()
    name = f"builtin-formats-{locale}"
    out = HERE.parent / "observations" / f"builtin-formats-excel-{locale}.json"
    shown_file = oracle.ORACLE_DIR / f"{name}-shown.txt"
    with oracle.session() as excel:
        excel.launch(locale, locale.replace("_", "-"))
        outcome = excel.operate(workbook(rows), [f"text|Fmt|B1:B{len(rows) + len(name_cases())}|{shown_file}"], name=name,
                                script=oracle.VALUES_SCRIPT)
    if outcome.outcome != "ok" or not shown_file.exists() or not outcome.saved:
        print(f"Excel: {outcome.outcome} {outcome.detail}")
        return 1
    shown = {}
    for line in shown_file.read_text(encoding="utf-8").splitlines():
        address, _, text = line.partition("\t")
        if address.startswith("B"):
            shown[int(address[1:])] = text
    saved = saved_formats(outcome.saved)
    observed = {
        "_about": (
            "What Excel for Mac shows of a value styled with a built-in number format id and "
            "no numFmt in the file (round 72, R1a): each case a cell holding the value, read as "
            "Excel shows it (string value, Range.Text), and the numFmtId and code Excel saved "
            "for the cell (code null: none written); 'names' the locale's month and day names through "
            "mmm, mmmm, ddd and dddd (the 15th of each month of 2026, Monday 12 to Sunday 18 "
            "January 2026). Names follow the region, not only the interface language: under "
            "fr_BE ddd is 'lun' without a dot, where the Dutch (Belgium) region with a French "
            "interface showed 'lun.' (2026-10-16/17). 'locale' is the -AppleLocale Excel ran in. "
            "Regenerate with python crates/ooxml-oracle/excel/probes/builtin_formats_probe.py "
            "--locale <locale>."),
        "source": "mac",
        "excel": ntp.oracle_version(),
        "locale": locale,
        "cases": [{"id": i, "kind": kind, "value": value, "shown": shown.get(n),
                   "saved_id": saved.get(n, (None, None))[0], "saved_code": saved.get(n, (None, None))[1]}
                  for n, (i, kind, value) in enumerate(rows, 1)],
        "names": [{"code": code, "value": value, "shown": shown.get(n)}
                  for n, (code, value) in enumerate(name_cases(), len(rows) + 1)],
    }
    out.write_text(json.dumps(observed, indent=1, ensure_ascii=False) + "\n", encoding="utf-8")
    print(f"wrote {out}: {len(rows)} cases")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
