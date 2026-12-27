#!/usr/bin/env python3
"""What a connector on a group does when the group moves (round 80, decision
arguments-as-meant-2026-12-26).

One slide: a group of two rectangles and a third beside it, a straight connector from the group
to the third, its start naming (``a:stCxn@id``) once a member of the group and once the group
itself. PowerPoint moves the group through its object model and saves; the connector's frame and
glue before and after are written to observations/connector-group.json. Through ``oracle.py`` and
its lock, under en_US.

    python3 crates/ooxml-oracle/powerpoint/probes/connector_group_probe.py
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
from freeform_probe import INSERT, PLAN  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

SLIDE = "ppt/slides/slide1.xml"
MEMBER, GROUP = 111, 110
MOVE = """
      set s to slide 1 of opened
      repeat with i from 1 to count of shapes of s
        if name of shape i of s is "grp" then
          set top of shape i of s to 320
          set left position of shape i of s to 60
        end if
      end repeat
"""


def emu(points: float) -> int:
    return round(points * 12700)


def rect(number: int, x: float, y: float) -> str:
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{number}" name="r{number}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>'
            f'<a:xfrm><a:off x="{emu(x)}" y="{emu(y)}"/><a:ext cx="{emu(100)}" cy="{emu(40)}"/></a:xfrm>'
            '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:sp>')


def deck(glued_to: int) -> bytes:
    at = f'x="{emu(40)}" y="{emu(200)}"'
    size = f'cx="{emu(100)}" cy="{emu(100)}"'
    shapes = (f'<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{GROUP}" name="grp"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'
              f'<p:grpSpPr><a:xfrm><a:off {at}/><a:ext {size}/><a:chOff {at}/><a:chExt {size}/></a:xfrm></p:grpSpPr>'
              f'{rect(MEMBER, 40, 200)}{rect(112, 40, 260)}</p:grpSp>{rect(113, 400, 230)}'
              '<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="114" name="join"/><p:cNvCxnSpPr>'
              f'<a:stCxn id="{glued_to}" idx="3"/><a:endCxn id="113" idx="1"/></p:cNvCxnSpPr><p:nvPr/></p:nvCxnSpPr>'
              f'<p:spPr><a:xfrm><a:off x="{emu(140)}" y="{emu(220)}"/><a:ext cx="{emu(260)}" cy="{emu(30)}"/></a:xfrm>'
              '<a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom></p:spPr></p:cxnSp>')
    out = io.BytesIO()
    with zipfile.ZipFile(PLAN) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for name in source.namelist():
            data = source.read(name)
            if name == SLIDE:
                data = data.decode().replace("</p:spTree>", shapes + "</p:spTree>").encode()
            target.writestr(name, data)
    return out.getvalue()


def line(data: bytes) -> dict[str, object]:
    """The connector as the file has it, points."""
    with zipfile.ZipFile(io.BytesIO(data)) as package:
        slide = package.read(SLIDE).decode()
    found = next(m for m in re.findall(r"<p:cxnSp>.*?</p:cxnSp>", slide, re.S) if 'name="join"' in m)
    x, y = re.search(r'<a:off x="(-?\d+)" y="(-?\d+)"', found).groups()
    cx, cy = re.search(r'<a:ext cx="(\d+)" cy="(\d+)"', found).groups()
    return {"start": int(re.search(r'<a:stCxn id="(\d+)"', found)[1]), "flip_v": 'flipV="1"' in found,
            "box": " ".join(f"{int(v) / 12700:g}" for v in (x, y, cx, cy))}


def main() -> int:
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    cases = {}
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        for name, glued_to in (("member", MEMBER), ("group", GROUP)):
            data = deck(glued_to)
            done = ppt.run_script(INSERT % MOVE, data, name=f"connector-{name}", tag="saved")
            cases[name] = {"before": line(data),
                           "after": line(done.path.read_bytes()) if done else f"{done.outcome}: {done.detail}"}
    record = {
        "_about": "connector-group: a straight connector whose start names a member (id 111) of a group or the group "
                  "itself (id 110), before and after PowerPoint moved the group from (40, 200) to (60, 320) points. "
                  "'after' is the saved file's: glued to a member the line follows, naming the group it stays. "
                  "Regenerate with crates/ooxml-oracle/powerpoint/probes/connector_group_probe.py.",
        "decision": "arguments-as-meant-2026-12-26",
        "powerpoint": version,
        "date": date.today().isoformat(),
        "cases": cases,
    }
    (OBSERVATIONS / "connector-group.json").write_text(json.dumps(record, indent=1) + "\n")
    print(json.dumps(cases))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
