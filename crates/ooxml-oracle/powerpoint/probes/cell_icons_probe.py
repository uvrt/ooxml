#!/usr/bin/env python3
"""What PowerPoint keeps of the record that ties an icon to a table's cell
(``ooxml_slides::cell_bond``), and of the ids it names (round 83, lane cells).

A made-up slide (from the frozen ``sample.pptx``) holds a table of three rows and two columns, a
picture in its second row and a group (a tile and a picture) in its third, the last two with the
record as an extension in ``p:cNvPr/a:extLst``. PowerPoint opens the deck through the oracle's
Session (its lock, the deck staged in ~), does one thing through its object model and saves it; read
back are each shape's id, stamp, box and record, and the table's ``a16:rowId`` and ``a16:colId``.

``unnumbered`` and ``repeated`` are opened and saved with a table that has no such ids, as other
programs write one, and with one id on two rows and on two columns. A slide duplicated and a row put
in between two others need the user interface: the slide is copied and pasted, a cell split instead.

    python crates/ooxml-oracle/powerpoint/probes/cell_icons_probe.py [case ...]

writes crates/ooxml-oracle/powerpoint/observations/cell-icons.json where every case is run.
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
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
from inserted_ids_probe import png  # noqa: E402
from table_insert_probe import APP, EMPTY_SLIDE, MEDIUM_2, SAMPLE, TABLE_URI, _ext  # noqa: E402

PT = 12700
STAMP = ('<a:ext uri="{{4D9F3A21-7C6B-4E52-9E1A-PPTXAGENTID01}}"><pa:id xmlns:pa="https://github.com/uvrt/pptx-agent/'
         '2026/ids" val="{}"/></a:ext>')
#: The record as ooxml_slides::cell_bond writes it.
BOND = "urn:uvrt:pptx-agent:on-cell:v1"
#: The extensions a row's and a column's id are in.
ROW, COLUMN = "{0D108BD9-81ED-4DB2-BD59-A6C34878D82A}", "{9D8B030D-6E8A-4147-A177-3AD203B41FA5}"
IMAGE = ('<Relationship Id="rIdPng" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" '
         'Target="../media/probe.png"/></Relationships>')

#: What is done, ``s`` the slide, whose shapes are the table, the picture and the group, and ``t``
#: the table.
ACTIONS = {
    "saved": "",
    "text": 'set content of text range of text frame of shape of (get cell from t row 1 column 2) to '
            '"one" & return & "two" & return & "three" & return & "four"',
    "row added": "make new row at end of t",
    "row added first": "make new row at beginning of t",
    "row deleted": "delete row 2 of t",
    "column added": "make new column at end of t",
    "column deleted": "delete column 2 of t",
    "cells merged": "merge (get cell from t row 2 column 1) merge with (get cell from t row 3 column 1)",
    "cell split": "split (get cell from t row 2 column 1) number of rows 2 number of columns 1",
    "table moved": "set left position of shape 1 of s to 200",
    "table sized": "set height of shape 1 of s to 300",
    "table duplicated": "duplicate shape 1 of s",
    "picture duplicated": "duplicate shape 2 of s",
    "group duplicated": "duplicate shape 3 of s",
    "picture moved": "set top of shape 2 of s to 20",
    "group sized": "set width of shape 3 of s to 60",
    "picture copied to slide 2": "copy shape shape 2 of s\ngo to slide (view of document window 1) number 2\n"
                                 "paste object (view of document window 1)",
    "slide copied": "copy object s\npaste object p",
}
SCRIPT = """
on run argv
  set inFile to POSIX file (item 1 of argv)
  set outFile to POSIX file (item 2 of argv)
  with timeout of 100 seconds
    tell application "Microsoft PowerPoint"
      open inFile
      delay 3
      set p to active presentation
      set s to slide 1 of p
      set t to table object of shape 1 of s
      ACTION
      delay 1
      save p in outFile as save as Open XML presentation
      close p saving no
    end tell
  end timeout
end run
"""


def named(shape_id: int, name: str, row: int = 0, at: tuple[int, int] = (0, 0)) -> str:
    """A stamped ``p:cNvPr``, tied to the first cell of ``row`` where one is given."""
    bond = (f'<a:ext uri="{BOND}"><uvc:onCell xmlns:uvc="{BOND}" icon="{shape_id}" table="2" row="{10000 + row}" '
            f'column="10001" anchor="center" x="{at[0] * PT}" y="{at[1] * PT}" tableX="{100 * PT}" tableY="{100 * PT}"/>'
            '</a:ext>')
    return (f'<p:cNvPr id="{shape_id}" name="{name}"><a:extLst>{STAMP.format(shape_id)}{bond if row else ""}</a:extLst>'
            '</p:cNvPr>')


def table(rows: tuple, columns: tuple) -> str:
    grid = "".join(f'<a:gridCol w="{w * PT}">{_ext(COLUMN, "colId", c) if c else ""}</a:gridCol>'
                   for w, c in zip((60, 300), columns))
    cell = ('<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1400"/><a:t>{}</a:t></a:r></a:p>'
            '</a:txBody><a:tcPr/></a:tc>')
    body = "".join(f'<a:tr h="{40 * PT}">{cell.format("")}{cell.format(f"Row {n}")}{_ext(ROW, "rowId", r) if r else ""}</a:tr>'
                   for n, r in enumerate(rows, 1))
    return (f'<p:graphicFrame><p:nvGraphicFramePr>{named(2, "Table")}<p:cNvGraphicFramePr><a:graphicFrameLocks noGrp="1"/>'
            f'</p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="{100 * PT}" y="{100 * PT}"/>'
            f'<a:ext cx="{360 * PT}" cy="{120 * PT}"/></p:xfrm><a:graphic><a:graphicData uri="{TABLE_URI}"><a:tbl>'
            f'<a:tblPr bandRow="1"><a:tableStyleId>{MEDIUM_2}</a:tableStyleId></a:tblPr><a:tblGrid>{grid}</a:tblGrid>{body}'
            '</a:tbl></a:graphicData></a:graphic></p:graphicFrame>')


def picture(own: str, x: int, y: int) -> str:
    return (f'<p:pic><p:nvPicPr>{own}<p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rIdPng"/><a:stretch>'
            f'<a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="{x * PT}" y="{y * PT}"/><a:ext cx="{12 * PT}" '
            f'cy="{12 * PT}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>')


def slide(rows: tuple, columns: tuple) -> str:
    box = f'<a:off x="{121 * PT}" y="{191 * PT}"/><a:ext cx="{18 * PT}" cy="{18 * PT}"/>'
    inner = box.replace("a:off", "a:chOff").replace("a:ext", "a:chExt")
    tile = (f'<p:sp><p:nvSpPr>{named(5, "Tile")}<p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>{box}</a:xfrm><a:prstGeom '
            'prst="roundRect"><a:avLst/></a:prstGeom><a:solidFill><a:schemeClr val="accent1"/></a:solidFill></p:spPr></p:sp>')
    group = (f'<p:grpSp><p:nvGrpSpPr>{named(4, "Mark", 3, (121, 191))}<p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>'
             f'<a:xfrm>{box}{inner}</a:xfrm></p:grpSpPr>{tile}{picture(named(6, "In tile"), 124, 194)}</p:grpSp>')
    icon = picture(named(3, "Icon", 2, (124, 154)), 124, 154)
    return EMPTY_SLIDE.replace("<p:grpSpPr/>", f"<p:grpSpPr/>{table(rows, columns)}{icon}{group}")


def deck(rows: tuple = (10001, 10002, 10003), columns: tuple = (10001, 10002)) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item)
            if item.filename == "ppt/slides/slide1.xml":
                data = slide(rows, columns).encode()
            elif item.filename == "ppt/slides/_rels/slide1.xml.rels":
                data = data.replace(b"</Relationships>", IMAGE.encode())
            elif item.filename == "[Content_Types].xml" and b'Extension="png"' not in data:
                data = data.replace(b"<Override", b'<Default Extension="png" ContentType="image/png"/><Override', 1)
            dst.writestr(item, data)
        # (a fixed date: the oracle keeps its answers by the deck's bytes)
        dst.writestr(zipfile.ZipInfo("ppt/media/probe.png", (1980, 1, 1, 0, 0, 0)), png())
    return out.getvalue()


def shape(body: str) -> dict:
    """The table, the picture or the group that begins ``body``."""
    head = re.search(r"<p:cNvPr\b.*?</p:cNvPr>", body, re.S).group(0)
    bond = re.search(r"<\w+:onCell\b([^>]*)/>", head)
    place = re.search(r'<a:off x="(-?\d+)" y="(-?\d+)"/><a:ext cx="(\d+)" cy="(\d+)"/>', body)
    out = {"name": re.search(r'\bname="([^"]*)"', head).group(1), "id": int(re.search(r'\bid="(\d+)"', head).group(1)),
           "stamp": re.search(r'<\w+:id\b[^>]*\bval="([^"]*)"', head).group(1), "creation_id": "creationId" in head,
           "box": [round(int(v) / PT, 1) for v in place.groups()],
           "bond": dict(re.findall(r'\b(\w+)="([^"]*)"', re.sub(r'xmlns(:\w+)?="[^"]*"', "", bond.group(1)))) if bond else None}
    if body.startswith("<p:graphicFrame"):
        whole = body[: body.find("</p:graphicFrame>")]
        for name, element, tag in (("rows", "a:tr", "rowId"), ("columns", "a:gridCol", "colId")):
            held = re.findall(rf"<{element}\b(?:[^>]*/>|.*?</{element}>)", whole, re.S)
            ids = [re.search(rf'<a16:{tag}\b[^>]*\bval="(\d+)"', h) for h in held]
            out[name] = [int(i.group(1)) if i else None for i in ids]
    return out


def read(data: bytes) -> dict:
    """Each slide with shapes of ours: those, in order."""
    out = {}
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        for part in sorted(n for n in z.namelist() if re.fullmatch(r"ppt/slides/slide\d+\.xml", n)):
            xml = z.read(part).decode()
            ours = re.finditer(r'<p:(?:graphicFrame|pic|grpSp)>(?=<p:nv\w+><p:cNvPr [^>]*name="(?:Table|Icon|Mark)")', xml)
            if shapes := [shape(xml[m.start():]) for m in ours]:
                out[part.rsplit("/", 1)[1]] = shapes
    return out


def main() -> int:
    only = sys.argv[1:]
    cases = {name: (deck(), action) for name, action in ACTIONS.items()}
    cases["unnumbered"] = (deck((None,) * 3, (None,) * 2), "")
    cases["repeated"] = (deck((10001, 10002, 10002), (10001, 10001)), "")
    result = {"probe": "cell-icons", "date": date.today().isoformat(), "locale": "en_US",
              "powerpoint": plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString"),
              "given": read(deck()), "cases": {}}
    with oracle.session() as session:
        session.launch("en_US", "en-US")
        for name, (given, action) in cases.items():
            if only and name not in only:
                continue
            done = session.run_script(SCRIPT.replace("ACTION", action), given, name="cell-icons",
                                      tag=name.replace(" ", "-"), args=["en_US"])
            entry = read(done.path.read_bytes()) if done else {"outcome": done.outcome, "detail": done.detail}
            if not done and not oracle.running():
                session.launch("en_US", "en-US")
            result["cases"][name] = entry
            print(name, json.dumps(entry), flush=True)
    if not only:
        text = json.dumps(result, indent=1)
        # (a list of numbers, and a bond, on one line)
        text = re.sub(r"[\[{]\n[^\[\]{}]*[\]}]", lambda m: re.sub(r"\n\s*", " ", m.group(0)), text)
        (HERE.parent / "observations" / "cell-icons.json").write_text(text + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
