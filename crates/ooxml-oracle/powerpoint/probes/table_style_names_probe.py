#!/usr/bin/env python3
"""The name PowerPoint gives each of its built-in table styles, by the GUID a deck refers to it
with (Phase 4 T1, describe's ``table_styles``; lane ph4-t1).

A made-up deck from the frozen ``sample.pptx`` (``frozen/pptx2svg/decks/vrt``): its slide 1
replaced by one small table per GUID of pptx-agent 0.1's list (``GUIDS``), each table's
``a:tableStyleId`` that GUID, and ``ppt/tableStyles.xml`` empty but for its ``def``. PowerPoint
opens it and saves it again (``oracle.py``, its lock, the deck staged in ~); a style a table uses
is written into the saved ``tableStyles.xml`` as PowerPoint defines it, ``styleName`` included.
The probe reads each ``a:tblStyle``'s ``styleId`` and ``styleName`` back and compares them with
0.1's list: equal, a different name, or not written (a GUID PowerPoint does not know).

    python crates/ooxml-oracle/powerpoint/probes/table_style_names_probe.py

writes crates/ooxml-oracle/powerpoint/observations/table-style-names.json.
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
TABLE_URI = "http://schemas.openxmlformats.org/drawingml/2006/table"
EMU = 12700  # per point

#: pptx-agent 0.1.27's built-in table styles (``pptx_agent.edit.tablestyles``), GUID -> name:
#: what PowerPoint is asked to confirm.
GUIDS: dict[str, str] = json.loads((HERE / "table_style_guids.json").read_text())


def table(shape_id: int, guid: str, x: int, y: int) -> str:
    cell = '<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></a:txBody><a:tcPr/></a:tc>'
    return (f'<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{shape_id}" name="T{shape_id}"/>'
            '<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>'
            f'<p:xfrm><a:off x="{x * EMU}" y="{y * EMU}"/><a:ext cx="{60 * EMU}" cy="{20 * EMU}"/></p:xfrm>'
            f'<a:graphic><a:graphicData uri="{TABLE_URI}"><a:tbl><a:tblPr firstRow="1" bandRow="1">'
            f'<a:tableStyleId>{guid}</a:tableStyleId></a:tblPr><a:tblGrid><a:gridCol w="{60 * EMU}"/></a:tblGrid>'
            f'<a:tr h="{20 * EMU}">{cell}</a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>')


def slide() -> str:
    tables = "".join(table(2 + i, guid, 10 + (i % 10) * 70, 10 + (i // 10) * 30) for i, guid in enumerate(GUIDS))
    return (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld><p:spTree>"
            '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'
            '<p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/>'
            f'<a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>{tables}</p:spTree></p:cSld>'
            '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')


def deck() -> bytes:
    """sample.pptx with slide 1 the tables."""
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if item.filename == "ppt/slides/slide1.xml":
                data = slide().encode()
            dst.writestr(item, data)
    return out.getvalue()


def written(saved: Path) -> dict[str, str]:
    """``styleId`` -> ``styleName`` of each ``a:tblStyle`` in the saved deck's tableStyles.xml."""
    with zipfile.ZipFile(saved) as package:
        xml = package.read("ppt/tableStyles.xml").decode()
    return {m.group(1).upper(): m.group(2)
            for m in re.finditer(r'<a:tblStyle\b[^>]*?styleId="([^"]+)"[^>]*?styleName="([^"]*)"', xml)}


def main() -> int:
    with oracle.session() as ppt:
        outcome = ppt.save_as(deck(), name="table-style-names")
    if not outcome:
        print(f"PowerPoint did not save: {outcome}", file=sys.stderr)
        return 1
    names = written(outcome.path)
    cases = []
    for guid, expected in GUIDS.items():
        got = names.get(guid.upper())
        verdict = "equal" if got == expected else "not written" if got is None else "different"
        cases.append({"guid": guid, "pptx_agent_0_1": expected, "powerpoint": got, "verdict": verdict})
    version = plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString") if APP.exists() else None
    report = {
        "probe": "table-style-names",
        "measured": date.today().isoformat(),
        "powerpoint": version,
        "how": "one table per GUID on a slide, opened and saved again by PowerPoint; "
               "the saved ppt/tableStyles.xml's styleId and styleName read back",
        "summary": {v: sum(1 for c in cases if c["verdict"] == v) for v in ("equal", "different", "not written")},
        "extra": sorted(set(names) - {g.upper() for g in GUIDS}),
        "cases": cases,
    }
    OBSERVATIONS.mkdir(exist_ok=True)
    (OBSERVATIONS / "table-style-names.json").write_text(json.dumps(report, indent=1) + "\n")
    print(json.dumps(report["summary"]), report["extra"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
