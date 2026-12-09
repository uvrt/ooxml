#!/usr/bin/env python3
"""How PowerPoint draws a 3-D bevel seen from the front (``a:sp3d`` ``bevelT``/``bevelB``
under an ``orthographicFront`` camera): its shading by light rig and material, its edge width
and each preset profile (decision ``bevel-front-2026-12-08``).

Made-up decks: sample.pptx with slide 1 replaced, the slide 4 by 3 inches on white, one shape
on it, captured on screen at 200 % (4 device pixels a point). Cases:

- ``dome-*``: a 144 pt circle whose ``circle`` bevel is as wide and as high as its radius, a
  hemisphere: every normal the front can see, for each light rig, material and fill;
- ``profile-*``: a 180 by 126 pt rectangle, grey, with each preset bevel 12 pt wide and high;
- ``size-*``: the same rectangle with the corpus's bevel sizes;
- ``case-*``: the corpus's combinations: an ellipse with ``bevelT`` and ``bevelB`` (SmartArt's
  3-D quick styles), a ``bevelB`` alone, a rectangle with a 7 pt white outline (the picture
  frames' style), a contour, and a bevel with no ``scene3d``.

    python3 bevel_probe.py make DIR      # the decks
    python3 bevel_probe.py measure DIR   # PowerPoint, under its lock: the captures
"""

from __future__ import annotations

import hashlib
import io
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
from placeholder_probe import APP, NS, OBSERVATIONS, SAMPLE, SLIDE1_RELS, tree  # noqa: E402

OBSERVATION = "bevel-front-2026-12-08"
EMU = 12700
#: The slide, points: 4 by 3 inches.
SLIDE = (288, 216)
PRESETS = ("circle", "relaxedInset", "cross", "coolSlant", "angle", "softRound", "convex", "slope", "divot",
           "riblet", "hardEdge", "artDeco")
#: Shown at 200 %: the slide is 4 device pixels a point.
SHOW = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set inFile to POSIX file inputPath
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      activate
      open inFile
      set opened to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set opened to presentation i
      end repeat
      set w to document window 1 of opened
      set view type of w to normal view
      set left position of w to 40
      set top of w to 60
      set width of w to 1100
      set height of w to 760
      set zoom of view of w to 200
      go to slide (view of w) number 1
    end tell
  end timeout
  delay 5
  tell application "Microsoft PowerPoint"
    set w to document window 1 of opened
    set report to "" & ((left position of w) as integer) & "|" & ((top of w) as integer) & "|" & ((width of w) as integer) & "|" & ((height of w) as integer)
  end tell
  do shell script "printf %s " & quoted form of report & " > " & quoted form of outputPath
end run
'''


def scene(rig: str = "threePt", rev: int | None = None, camera: str = "orthographicFront") -> str:
    light = (f'<a:lightRig rig="{rig}" dir="t"><a:rot lat="0" lon="0" rev="{rev}"/></a:lightRig>' if rev is not None
             else f'<a:lightRig rig="{rig}" dir="t"/>')
    return f'<a:scene3d><a:camera prst="{camera}"/>{light}</a:scene3d>'


def sp3d(top: str | None = None, bottom: str | None = None, material: str | None = None, extra: str = "",
         contour: str = "") -> str:
    mat = f' prstMaterial="{material}"' if material else ""
    return f"<a:sp3d{extra}{mat}>{top or ''}{bottom or ''}{contour}</a:sp3d>"


def bevel(side: str, w: float, h: float, prst: str | None = None) -> str:
    p = f' prst="{prst}"' if prst else ""
    return f'<a:bevel{side} w="{round(w * EMU)}" h="{round(h * EMU)}"{p}/>'


def shape(geometry: str, x: float, y: float, w: float, h: float, fill: str, three_d: str, line: str = "<a:ln><a:noFill/></a:ln>",
          effects: str = "") -> str:
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="2" name="Probe"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>'
            f'<a:xfrm><a:off x="{round(x * EMU)}" y="{round(y * EMU)}"/><a:ext cx="{round(w * EMU)}" cy="{round(h * EMU)}"/></a:xfrm>'
            f'<a:prstGeom prst="{geometry}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{fill}"/></a:solidFill>'
            f'{line}{effects}{three_d}</p:spPr></p:sp>')


def slide(shapes: str) -> str:
    return (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld><p:bg><p:bgPr>"
            '<a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>'
            f"{tree(shapes)}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>")


def deck(slide_xml: str) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            if item.filename.startswith("docProps/thumbnail"):
                continue
            data = src.read(item.filename)
            data = {"ppt/slides/slide1.xml": slide_xml.encode(),
                    "ppt/slides/_rels/slide1.xml.rels": SLIDE1_RELS.encode()}.get(item.filename, data)
            if item.filename == "ppt/presentation.xml":
                data = re.sub(rb'<p:sldSz [^>]*/>', f'<p:sldSz cx="{SLIDE[0] * EMU}" cy="{SLIDE[1] * EMU}"/>'.encode(), data)
            dst.writestr(zipfile.ZipInfo(item.filename, (1980, 1, 1, 0, 0, 0)), data, zipfile.ZIP_DEFLATED)
    return out.getvalue()


def dome(fill: str = "808080", rig: str = "threePt", rev: int | None = None, material: str | None = None,
         scened: bool = True) -> str:
    three = (scene(rig, rev) if scened else "") + sp3d(bevel("T", 72, 72), material=material)
    return slide(shape("ellipse", 72, 36, 144, 144, fill, three))


def rect(three: str, fill: str = "808080", line: str = "<a:ln><a:noFill/></a:ln>", geometry: str = "rect") -> str:
    return slide(shape(geometry, 54, 45, 180, 126, fill, three, line))


def cases() -> list[tuple[str, str]]:
    out = [
        ("dome-threePt", dome()),
        ("dome-threePt-plastic", dome(material="plastic")),
        ("dome-threePt-matte", dome(material="matte")),
        ("dome-threePt-rev1200000", dome(rev=1200000)),
        ("dome-balanced-plastic", dome(rig="balanced", material="plastic")),
        ("dome-twoPt-rev7200000", dome(rig="twoPt", rev=7200000)),
        ("dome-contrasting-rev3000000", dome(rig="contrasting", rev=3000000)),
        ("dome-blue", dome(fill="4472C4")),
        ("dome-white", dome(fill="FFFFFF")),
        ("dome-red-plastic", dome(fill="C00000", material="plastic")),
        ("dome-no-scene", dome(scened=False)),
    ]
    out += [(f"profile-{p}", rect(scene() + sp3d(bevel("T", 12, 12, p)))) for p in PRESETS]
    out += [(f"size-{w}x{h}", rect(scene() + sp3d(bevel("T", w, h))))
            for w, h in ((2, 1.5), (4, 4), (5, 2), (7.5, 2.5), (12, 4), (4, 12), (0.1, 0.1))]
    ellipse_3d = sp3d(bevel("T", 4, 4), bevel("B", 4, 4), material="plastic")
    out += [
        ("case-smartart", slide(shape("ellipse", 54, 18, 180, 180, "8064A2", ellipse_3d,
                                      effects='<a:effectLst><a:outerShdw blurRad="40000" dist="23000" dir="5400000" '
                                              'rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="35000"/></a:srgbClr>'
                                              '</a:outerShdw></a:effectLst>'))),
        ("case-bottom-only", rect(scene() + sp3d(bottom=bevel("B", 6, 6)))),
        ("case-frame", rect(scene("twoPt", 7200000) + sp3d(bevel("T", 2, 1.5), contour='<a:contourClr><a:srgbClr val="FFFFFF"/></a:contourClr>'),
                            fill="5B9BD5", line='<a:ln w="88900" cap="sq"><a:solidFill><a:srgbClr val="FFFFFF"/></a:solidFill><a:miter lim="800000"/></a:ln>')),
        ("case-contour", rect(scene("contrasting", 3000000) + sp3d(bevel("T", 7.5, 2.5), extra=' contourW="7620"',
                                                                  contour='<a:contourClr><a:srgbClr val="333333"/></a:contourClr>'),
                              fill="4472C4")),
        ("case-roundrect", rect(scene("threePt", 1200000) + sp3d(bevel("T", 5, 2)), fill="4472C4", geometry="roundRect")),
        ("case-no-scene", rect(sp3d(bevel("T", 6, 6)))),
    ]
    return out


def make(folder: Path) -> int:
    folder.mkdir(parents=True, exist_ok=True)
    for name, xml in cases():
        (folder / f"{name}.pptx").write_bytes(deck(xml))
    return 0


def measure(folder: Path) -> int:
    import oracle

    make(folder)
    rows = []
    with oracle.session() as ppt:
        ppt.launch()
        for name, _ in cases():
            data = (folder / f"{name}.pptx").read_bytes()
            shot = ppt.capture_window(SHOW, data, name=f"bevel-{name}")
            rows.append({"case": name, "deck_sha256": hashlib.sha256(data).hexdigest(),
                         "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}"})
            print(rows[-1], flush=True)
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/bevel_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": rows}
    import json
    (OBSERVATIONS / "bevel-front.json").write_text(json.dumps(out, indent=1) + "\n")
    return 0 if all(r["capture"].endswith(".png") for r in rows) else 1


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("make", "measure"):
        raise SystemExit(__doc__)
    raise SystemExit({"make": make, "measure": measure}[sys.argv[1]](Path(sys.argv[2])))
