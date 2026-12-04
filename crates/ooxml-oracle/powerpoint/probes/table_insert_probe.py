#!/usr/bin/env python3
"""What PowerPoint writes for a new table and for a new row (Phase 4 T4b-1; lane ph4-t2).

Two questions, each on made-up decks from the frozen ``sample.pptx``
(``frozen/pptx2svg/decks/vrt``), PowerPoint launched in en_US (``oracle.Session.launch``)
under the driver's lock, each answer the deck PowerPoint saved:

* **A new table's style** (tool design rule 6; ``ppt_add_table``'s default): a table made on an
  empty slide 1, in a deck whose ``ppt/tableStyles.xml`` names another default (``def`` Light
  Style 1 - Accent 2) and in a deck with no ``tableStyles.xml``.  Made twice: through
  PowerPoint's object model (``make new shape table``, which runs with the screen locked), and
  as a person makes one (Insert > Table..., ``Session.insert_table``, which needs it
  unlocked).  Read back: the table's ``a:tblPr`` (flags, ``a:tableStyleId``) and the saved
  ``tableStyles.xml``'s ``def``.
* **A new row's look** (R145, ``ppt_edit_table`` ``insert_row``): a 4 x 3 table whose row 1
  has a stored height, cell fills, borders and margins, two paragraphs of centred bold
  coloured text, and a merge down column 2 over rows 1-2; the table Layout tab's Insert Below
  with the cursor in row 1 (inside the merge's rows), Insert Below in the last row, and Insert
  Above in row 0 (``Session.insert_row``, needs the screen unlocked).  Read back: the saved
  table, its rows as written.

    python crates/ooxml-oracle/powerpoint/probes/table_insert_probe.py

writes crates/ooxml-oracle/powerpoint/observations/table-insert.json.  A step through the user
interface asked while the screen is locked is recorded as ``rejected`` (the screen is locked);
run it again unlocked.
"""

from __future__ import annotations

import io
import json
import plistlib
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import oracle  # noqa: E402

SAMPLE = HERE.parents[1] / "frozen/pptx2svg/decks/vrt/sample.pptx"
OBSERVATIONS = HERE.parent / "observations"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")
NS = ('xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"')
A16 = 'xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main"'
TABLE_URI = "http://schemas.openxmlformats.org/drawingml/2006/table"
#: pptx-agent 0.1's default for a new table, Medium Style 2 - Accent 1.
MEDIUM_2 = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}"
#: The other default the first deck names, Light Style 1 - Accent 2.
LIGHT_1_ACCENT_2 = "{0E3FDE45-AF77-4B5C-9715-49D594BDF05E}"

#: A table made through the object model (AppleScript ``make new shape table``: AddTable).
MAKE_TABLE = """
on run argv
  set inFile to POSIX file (item 1 of argv)
  set outFile to POSIX file (item 2 of argv)
  tell application "Microsoft PowerPoint"
    open inFile
    delay 4
    set p to active presentation
    make new shape table at end of slide 1 of p with properties {number of rows:2, number of columns:3, left position:50, top:50, width:300, height:80}
    save p in outFile as save as Open XML presentation
    close p saving no
  end tell
end run
"""

EMPTY_SLIDE = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld><p:spTree>"
               '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>'
               '</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')


def _ext(uri: str, tag: str, value: int) -> str:
    return f'<a:extLst><a:ext uri="{uri}"><a16:{tag} {A16} val="{value}"/></a:ext></a:extLst>'


def _cell(text: str, row: int, column: int) -> str:
    """A cell; row 1's carry the look a new row may copy, the merge down column 2 over rows 1-2."""
    spans = ' rowSpan="2"' if (row, column) == (1, 2) else ' vMerge="1"' if (row, column) == (2, 2) else ""
    if row == 1:
        run = ('<a:rPr lang="en-US" sz="1400" b="1"><a:solidFill><a:srgbClr val="C00000"/></a:solidFill>'
               f'</a:rPr><a:t>{text}</a:t>')
        body = (f'<a:p><a:pPr algn="ctr"/><a:r>{run}</a:r></a:p>'
                f'<a:p><a:pPr algn="ctr"/><a:r><a:rPr lang="en-US" sz="1400" i="1"/><a:t>more</a:t></a:r>'
                '<a:endParaRPr lang="en-US" sz="1400" i="1"/></a:p>')
        properties = ('<a:tcPr marL="45720" marR="45720" anchor="ctr"><a:lnB w="28575"><a:solidFill>'
                      '<a:srgbClr val="00B050"/></a:solidFill></a:lnB><a:solidFill><a:srgbClr val="FFF2CC"/>'
                      '</a:solidFill></a:tcPr>')
    else:
        body = f'<a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p>'
        properties = "<a:tcPr/>"
    return f'<a:tc{spans}><a:txBody><a:bodyPr/><a:lstStyle/>{body}</a:txBody>{properties}</a:tc>'


def rows_slide() -> str:
    """Slide 1: the 4 x 3 table the row questions are asked of."""
    grid = "".join(f'<a:gridCol w="1905000">{_ext("{9D8B030D-6E8A-4147-A177-3AD203B41FA5}", "colId", 2001 + c)}'
                   "</a:gridCol>" for c in range(3))
    rows = "".join(
        f'<a:tr h="{762000 if r == 1 else 370840}">'
        + "".join(_cell(f"r{r}c{c}", r, c) for c in range(3))
        + _ext("{0D108BD9-81ED-4DB2-BD59-A6C34878D82A}", "rowId", 1001 + r) + "</a:tr>"
        for r in range(4))
    frame = ('<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="2" name="Table 1"/><p:cNvGraphicFramePr>'
             '<a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>'
             '<p:xfrm><a:off x="635000" y="635000"/><a:ext cx="5715000" cy="1874520"/></p:xfrm>'
             f'<a:graphic><a:graphicData uri="{TABLE_URI}"><a:tbl><a:tblPr firstRow="1" bandRow="1">'
             f'<a:tableStyleId>{MEDIUM_2}</a:tableStyleId></a:tblPr><a:tblGrid>{grid}</a:tblGrid>{rows}</a:tbl>'
             '</a:graphicData></a:graphic></p:graphicFrame>')
    return EMPTY_SLIDE.replace("<p:grpSpPr/>", "<p:grpSpPr/>" + frame)


def deck(slide: str, styles: str = "sample") -> bytes:
    """sample.pptx with slide 1 ``slide``; ``styles``: its tableStyles.xml as it is (``sample``,
    def Medium Style 2 - Accent 1), naming Light Style 1 - Accent 2 (``def``), or none (``none``:
    the part, its relationship and its content type gone)."""
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            name = item.filename
            if name == "ppt/slides/slide1.xml":
                data = slide.encode()
            elif name == "ppt/tableStyles.xml":
                if styles == "none":
                    continue
                if styles == "def":
                    data = data.replace(MEDIUM_2.encode(), LIGHT_1_ACCENT_2.encode())
            elif styles == "none" and name == "ppt/_rels/presentation.xml.rels":
                data = re.sub(rb"<Relationship [^>]*tableStyles[^>]*/>", b"", data)
            elif styles == "none" and name == "[Content_Types].xml":
                data = re.sub(rb"<Override [^>]*tableStyles[^>]*/>", b"", data)
            dst.writestr(item, data)
    return out.getvalue()


def _read(saved: Path, part: str) -> str | None:
    with zipfile.ZipFile(saved) as package:
        return package.read(part).decode() if part in package.namelist() else None


def table_facts(saved: Path) -> dict:
    """The saved slide 1's last table: its ``a:tblPr``, style id, size; the saved ``def``."""
    slide = _read(saved, "ppt/slides/slide1.xml") or ""
    tables = re.findall(r"<a:tbl>.*?</a:tbl>", slide, re.S)
    table = tables[-1] if tables else ""
    properties = re.search(r"<a:tblPr\b[^>]*>", table)
    style = re.search(r"<a:tableStyleId>([^<]*)</a:tableStyleId>", table)
    styles = _read(saved, "ppt/tableStyles.xml")
    default = re.search(r'\bdef="([^"]*)"', styles or "")
    return {"tblPr": properties.group(0) if properties else None,
            "tableStyleId": style.group(1) if style else None,
            "rows": table.count("<a:tr "), "columns": table.count("<a:gridCol "),
            "tableStyles_def": default.group(1) if default else None,
            "tableStyles_written": styles is not None}


def row_facts(saved: Path) -> dict:
    """The saved slide 1's table: each row as PowerPoint wrote it."""
    slide = _read(saved, "ppt/slides/slide1.xml") or ""
    table = re.search(r"<a:tbl>.*?</a:tbl>", slide, re.S)
    rows = re.findall(r"<a:tr\b.*?</a:tr>", table.group(0) if table else "", re.S)
    frame = re.search(r'<p:xfrm>.*?<a:ext cx="(\d+)" cy="(\d+)"/>', slide, re.S)
    return {"rows": rows, "frame_cy": int(frame.group(2)) if frame else None}


def answer(outcome: oracle.Outcome, facts) -> dict:
    out = {"outcome": outcome.outcome, "detail": outcome.detail}
    if outcome:
        out.update(facts(outcome.path))
    return out


def main() -> int:
    cases: dict[str, dict] = {}
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        for styles in ("def", "none"):
            data = deck(EMPTY_SLIDE, styles)
            cases[f"new_table_object_model_{styles}"] = answer(
                ppt.run_script(MAKE_TABLE, data, name=f"table-insert-{styles}", tag="made"), table_facts)
            cases[f"new_table_insert_menu_{styles}"] = answer(
                ppt.insert_table(data, name=f"table-insert-{styles}"), table_facts)
        rows = deck(rows_slide())
        cases["rows_before"] = {"outcome": "given", "rows": re.findall(r"<a:tr\b.*?</a:tr>", rows_slide(), re.S)}
        for case, row, button in (("insert_below_row_1", 2, "Insert Below"),
                                  ("insert_below_last_row", 4, "Insert Below"),
                                  ("insert_above_row_0", 1, "Insert Above")):
            cases[case] = answer(ppt.insert_row(rows, row, 1, button, name=f"table-insert-{case}"), row_facts)
    version = plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString") if APP.exists() else None
    report = {
        "probe": "table-insert",
        "measured": date.today().isoformat(),
        "powerpoint": version,
        "locale": "en_US",
        "how": "made-up decks from sample.pptx; a table made through the object model and through Insert > "
               "Table...; rows given through the table Layout tab's Insert Below / Insert Above; the decks "
               "PowerPoint saved read back",
        # what the Rust tools follow from it: a new table takes the deck's def (ppt_add_table)
        "decision": "table-style-def-2026-12-04",
        "cases": cases,
    }
    OBSERVATIONS.mkdir(exist_ok=True)
    (OBSERVATIONS / "table-insert.json").write_text(json.dumps(report, indent=1, ensure_ascii=False) + "\n")
    for name, case in cases.items():
        print(name, case["outcome"], case.get("tableStyleId", ""), case.get("detail", "")[:120])
    return 0


if __name__ == "__main__":
    sys.exit(main())
