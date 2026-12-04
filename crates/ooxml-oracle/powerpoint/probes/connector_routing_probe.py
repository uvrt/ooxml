#!/usr/bin/env python3
"""How PowerPoint routes a connector glued to two shapes' sites (Phase 4 T3d, the deck tools'
connectors; lane ph4-t2): the frame -- offset, extent, rotation, flips -- the preset and the
adjustments it writes for a straight, an elbow and a curved connector between two shapes.

A made-up deck from test_touched's ``plan.pptx`` (``frozen/pptx-agent/streams/inputs``), one
slide a case: the two shapes (``a`` first, ``b`` second) and three unglued connectors
(``straightConnector1``, ``bentConnector3``, ``curvedConnector3``) named
``c|<case>|<start site>|<end site>|<kind>``. PowerPoint opens it (``oracle.py``, its lock, the
deck staged in ~), glues each connector's start to ``a``'s site and its end to ``b``'s with
``begin connect`` and ``end connect`` (sites counted from 1 there, from 0 here and in
``stCxn@idx``), and saves the deck; each connector's ``a:xfrm``, preset and adjustments are
read from the saved slides.

The cases: a rectangle at (300, 200) pt, 120 x 80, with a rectangle 100 x 60 around it -- right
and left, above and below, level, overlapping, far -- every pair of their four sites; an ellipse
in two places, every pair with the rectangle's four and its eight; and other presets
(triangle, hexagon, chevron, diamond, roundRect) at made-up places and sites, then with made-up
rotations and flips (``start_turn``, ``end_turn``).

    python crates/ooxml-oracle/powerpoint/probes/connector_routing_probe.py

writes crates/ooxml-oracle/powerpoint/observations/connector-routing.json, which
ooxml-drawingml's connector tests hold the router to.
"""

from __future__ import annotations

import io
import json
import random
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import oracle  # noqa: E402

PLAN = HERE.parents[1] / "frozen/pptx-agent/streams/inputs/aa8aa647de22876e9fe30eb3a01e1f8aec11d3d0c8fd84ee63904fed85b1fa04.pptx"
OBSERVATIONS = HERE.parent / "observations"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")
EMU = 12700  # per point
KINDS = {"straight": "straightConnector1", "elbow": "bentConnector3", "curved": "curvedConnector3"}
#: How many sites each preset the cases use has (pptx-agent's table: ECMA-376's cxnLst).
SITES = {"rect": 4, "ellipse": 8, "triangle": 6, "hexagon": 6, "chevron": 4, "diamond": 4, "roundRect": 4}

GLUE = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set inFile to POSIX file inputPath
  set outFile to POSIX file outputPath
  with timeout of 900 seconds
    tell application "Microsoft PowerPoint"
      activate
      open inFile
      set opened to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set opened to presentation i
      end repeat
      if opened is missing value then error "no presentation matched " & inputPath
      repeat with k from 1 to count of slides of opened
        set s to slide k of opened
        repeat with i from 1 to count of shapes of s
          set c to shape i of s
          if (name of c) starts with "c|" then
            set label to (name of c) as text
            set AppleScript's text item delimiters to "|"
            set bits to every text item of label
            set AppleScript's text item delimiters to ""
            set startSite to ((item 3 of bits) as integer) + 1
            set endSite to ((item 4 of bits) as integer) + 1
            begin connect (connector format of c) connected shape (shape 1 of s) connection site startSite
            end connect (connector format of c) connected shape (shape 2 of s) connection site endSite
          end if
        end repeat
      end repeat
      save opened in outFile as save as Open XML presentation
      close opened saving no
    end tell
  end timeout
end run
'''


def cases() -> list[dict]:
    """Each case: its two shapes (preset, x, y, cx, cy in EMU) and the sites glued to."""
    start = ("rect", 300, 200, 120, 80)
    ends = [(520, 320), (520, 60), (100, 360), (100, 40), (520, 210), (330, 380), (330, 40), (60, 230),
            (560, 170), (650, 450), (390, 250)]
    out = []
    for x, y in ends:
        for s in range(4):
            for e in range(4):
                out.append((start, ("rect", x, y, 100, 60), s, e))
    for x, y in ((560, 330), (140, 60)):
        for s in range(4):
            for e in range(8):
                out.append((start, ("ellipse", x, y, 90, 90), s, e))
    chance = random.Random(20261204)
    others = ["triangle", "hexagon", "chevron", "diamond", "roundRect", "ellipse"]
    for _ in range(40):
        a = (chance.choice(others), chance.randrange(40, 400, 10), chance.randrange(40, 300, 10),
             chance.randrange(60, 160, 10), chance.randrange(40, 120, 10))
        b = (chance.choice(others), chance.randrange(300, 800, 10), chance.randrange(40, 440, 10),
             chance.randrange(60, 160, 10), chance.randrange(40, 120, 10))
        out.append((a, b, chance.randrange(SITES[a[0]]), chance.randrange(SITES[b[0]])))
    emu = lambda shape: (shape[0], *[v * EMU for v in shape[1:]])  # noqa: E731
    plain = [{"start": emu(a), "end": emu(b), "start_site": s, "end_site": e} for a, b, s, e in out]
    turned = []
    for _ in range(60):
        a = (chance.choice(others + ["rect"]), chance.randrange(40, 400, 10), chance.randrange(40, 300, 10),
             chance.randrange(60, 160, 10), chance.randrange(40, 120, 10))
        b = (chance.choice(others + ["rect"]), chance.randrange(300, 800, 10), chance.randrange(40, 440, 10),
             chance.randrange(60, 160, 10), chance.randrange(40, 120, 10))
        turn = lambda: {"rot": chance.choice([0, 30, 45, 90, 135, 200, 270]) * 60000,  # noqa: E731
                        "flip_h": chance.random() < 0.3, "flip_v": chance.random() < 0.3}
        turned.append({"start": emu(a), "end": emu(b), "start_site": chance.randrange(SITES[a[0]]),
                       "end_site": chance.randrange(SITES[b[0]]), "start_turn": turn(), "end_turn": turn()})
    return plain + turned


def shape(shape_id: int, name: str, preset: str, x: int, y: int, cx: int, cy: int, turn: dict | None = None) -> str:
    turn = turn or {}
    attributes = (f' rot="{turn["rot"]}"' if turn.get("rot") else "") + (' flipH="1"' if turn.get("flip_h") else "") \
        + (' flipV="1"' if turn.get("flip_v") else "")
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr><a:xfrm{attributes}><a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>'
            f'<a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom></p:spPr></p:sp>')


def connector(shape_id: int, name: str, preset: str) -> str:
    return (f'<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr>'
            f'<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="12700" cy="12700"/></a:xfrm>'
            f'<a:prstGeom prst="{preset}"><a:avLst/></a:prstGeom><a:ln w="12700"><a:solidFill>'
            f'<a:srgbClr val="000000"/></a:solidFill></a:ln></p:spPr></p:cxnSp>')


def deck(all_cases: list[dict]) -> bytes:
    """plan.pptx with one slide a case after its own three (on slide 1's layout)."""
    source = zipfile.ZipFile(PLAN)
    parts = {name: source.read(name) for name in source.namelist()}
    template = parts["ppt/slides/slide1.xml"].decode()
    head, tail = template.split("<p:spTree>")[0], template.split("</p:spTree>")[1]
    group = ('<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'
             '<p:grpSpPr/>')
    types = parts["[Content_Types].xml"].decode()
    rels = parts["ppt/_rels/presentation.xml.rels"].decode()
    presentation = parts["ppt/presentation.xml"].decode()
    entries, overrides, links = [], [], []
    for k, case in enumerate(all_cases):
        body = shape(2, "a", *case["start"], case.get("start_turn")) + shape(3, "b", *case["end"], case.get("end_turn"))
        for n, (kind, preset) in enumerate(KINDS.items()):
            body += connector(4 + n, f"c|{k}|{case['start_site']}|{case['end_site']}|{kind}", preset)
        name = f"slide{100 + k}.xml"
        parts[f"ppt/slides/{name}"] = (head + group + body + "</p:spTree>" + tail).encode()
        parts[f"ppt/slides/_rels/{name}.rels"] = parts["ppt/slides/_rels/slide1.xml.rels"]
        overrides.append(f'<Override PartName="/ppt/slides/{name}" '
                         'ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>')
        links.append(f'<Relationship Id="rIdProbe{k}" '
                     'Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" '
                     f'Target="slides/{name}"/>')
        entries.append(f'<p:sldId id="{2000 + k}" r:id="rIdProbe{k}"/>')
    parts["[Content_Types].xml"] = types.replace("</Types>", "".join(overrides) + "</Types>").encode()
    parts["ppt/_rels/presentation.xml.rels"] = rels.replace("</Relationships>", "".join(links) + "</Relationships>").encode()
    parts["ppt/presentation.xml"] = presentation.replace("</p:sldIdLst>", "".join(entries) + "</p:sldIdLst>").encode()
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as target:
        for name, data in parts.items():
            target.writestr(name, data)
    return out.getvalue()


def frames(saved: bytes) -> dict[tuple[int, str], dict]:
    """Each probe connector of the saved deck, by case and kind: its frame as written."""
    found = {}
    with zipfile.ZipFile(io.BytesIO(saved)) as z:
        for name in z.namelist():
            if not re.fullmatch(r"ppt/slides/slide\d+\.xml", name):
                continue
            text = z.read(name).decode()
            for cxn in re.findall(r"<p:cxnSp>.*?</p:cxnSp>", text, re.S):
                label = re.search(r'name="c\|(\d+)\|\d+\|\d+\|(\w+)"', cxn)
                if label is None:
                    continue
                xfrm = re.search(r"<a:xfrm([^>]*)>\s*<a:off x=\"(-?\d+)\" y=\"(-?\d+)\"/>\s*"
                                 r"<a:ext cx=\"(\d+)\" cy=\"(\d+)\"/>", cxn)
                attrs = xfrm.group(1)
                flag = lambda n: re.search(rf'{n}="(1|true)"', attrs) is not None  # noqa: E731
                rot = re.search(r'rot="(-?\d+)"', attrs)
                found[(int(label.group(1)), label.group(2))] = {
                    "preset": re.search(r'prst="(\w+)"', cxn).group(1),
                    "x": int(xfrm.group(2)), "y": int(xfrm.group(3)),
                    "cx": int(xfrm.group(4)), "cy": int(xfrm.group(5)),
                    "rot": int(rot.group(1)) if rot else 0, "flip_h": flag("flipH"), "flip_v": flag("flipV"),
                    "adjustments": [int(v) for v in re.findall(r'<a:gd name="adj\d" fmla="val (-?\d+)"/>', cxn)],
                    "glued": "<a:stCxn" in cxn and "<a:endCxn" in cxn,
                }
    return found


def main() -> int:
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    OBSERVATIONS.mkdir(exist_ok=True)
    all_cases = cases()
    with oracle.session() as ppt:
        done = ppt.run_script(GLUE, deck(all_cases), name="connector-routing", tag="glued", timeout=900)
    if not done:
        print(f"{done.outcome}: {done.detail}", file=sys.stderr)
        return 1
    written = frames(done.path.read_bytes())
    for k, case in enumerate(all_cases):
        case["powerpoint"] = {kind: written.get((k, kind)) for kind in KINDS}
    record = {"_about": "connector-routing: two shapes (preset, x, y, cx, cy in EMU) and three connectors glued "
                        "by PowerPoint's 'begin connect'/'end connect' from the start shape's site to the end "
                        "shape's (counted from 0, as stCxn@idx counts), the deck then saved; 'powerpoint': each "
                        "kind's frame as PowerPoint wrote it (preset, a:off, a:ext, rot, flips, adjustments in "
                        "order, and whether both ends stayed glued). Regenerate with "
                        "crates/ooxml-oracle/powerpoint/probes/connector_routing_probe.py.",
              "powerpoint": version, "date": date.today().isoformat(), "cases": all_cases}
    (OBSERVATIONS / "connector-routing.json").write_text(json.dumps(record, indent=0) + "\n")
    missing = sum(1 for case in all_cases for frame in case["powerpoint"].values() if frame is None)
    print(len(all_cases), "cases;", missing, "connectors not read back")
    return 0


if __name__ == "__main__":
    sys.exit(main())
