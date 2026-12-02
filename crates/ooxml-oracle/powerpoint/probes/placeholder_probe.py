#!/usr/bin/env python3
"""Where PowerPoint puts a slide placeholder whose layout match is ambiguous or missing, which
master placeholder a frameless layout placeholder takes its frame from, and how wide it draws a
line that states no width (Phase 4 R1, the slide inheritance resolver; lane ph4-r1).

Made-up decks from the frozen ``sample.pptx`` (``frozen/pptx2svg/decks/vrt``): its layout 2
replaced by placeholders at known frames, its slide 1 by placeholders with no frame of their own.
PowerPoint opens each (``oracle.py``, its lock, the deck staged in ~) and its object model gives
each slide placeholder's left, top, width and height in points (``DUMP``).  The line deck is
exported to PDF, whose stroke widths are read from the page's content stream.

Probes:

- ``ambiguous-idx`` and ``ambiguous-idx-swapped``: two layout placeholders share idx 1, one
  ``<p:ph idx="1"/>`` at (72, 144), one ``<p:ph type="body" idx="1"/>`` at (360, 144), in either
  order; the slide's ``type="body" idx="1"`` and ``idx="1"`` placeholders.
- ``missing-idx``: the slide's ``type="title" idx="7"`` and ``type="body" idx="9"``, on a layout
  with a title (no idx) and a content placeholder of idx 1.
- ``master-kind``: frameless layout placeholders ``sldImg`` and ``hdr`` (types a slide master has
  no placeholder of) -- and ``master-kind-content``: ``pic``, ``clipArt``, ``chart`` and ``dt``.
- ``line-default-width``: three horizontal lines, one with no ``w``, one ``w="9525"``, one
  ``w="12700"``.

    python crates/ooxml-oracle/powerpoint/probes/placeholder_probe.py

writes crates/ooxml-oracle/powerpoint/observations/<probe>.json.

    python crates/ooxml-oracle/powerpoint/probes/placeholder_probe.py --capture CAPTURE_TOOL

adds the on-screen check to line-default-width.json: triples of the three lines down the whole
slide at 400 % zoom, the document window captured by CAPTURE_TOOL (the ScreenCaptureKit window
capture: ``capture <prefix> <label> <width> <height>``, the size in points, scaled by the
display's pointPixelScale), each line's ink rows counted in the slide pane. ``caffeinate -d -i -u``
runs for the whole capture: with the display asleep ScreenCaptureKit lists no displays (a locked
screen is fine). Needs Pillow.
"""

from __future__ import annotations

import io
import json
import re
import sys
import zipfile
import zlib
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import oracle  # noqa: E402

SAMPLE = HERE.parents[1] / "frozen/pptx2svg/decks/vrt/sample.pptx"
OBSERVATIONS = HERE.parent / "observations"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")
EMU = 12700  # per point
NS = ('xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"')

#: Each shape of slide 1: name, left, top, width, height (points, as the object model gives them).
DUMP = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set report to ""
  set inFile to POSIX file inputPath
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      activate
      open inFile
      set opened to missing value
      repeat with i from 1 to count of presentations
        if (full name of presentation i as text) is inputPath then set opened to presentation i
      end repeat
      if opened is missing value then error "no presentation matched " & inputPath
      set s to slide 1 of opened
      repeat with i from 1 to count of shapes of s
        set sh to shape i of s
        set report to report & (name of sh) & tab & (left position of sh) & tab & (top of sh) & tab & (width of sh) & tab & (height of sh) & linefeed
      end repeat
      close opened saving no
    end tell
  end timeout
  do shell script "printf %s " & quoted form of report & " > " & quoted form of outputPath
end run
'''


def xfrm(x, y, w, h) -> str:
    return f'<a:xfrm><a:off x="{x * EMU}" y="{y * EMU}"/><a:ext cx="{w * EMU}" cy="{h * EMU}"/></a:xfrm>'


def ph_shape(shape_id: int, name: str, ph: str, sp_pr: str = "", text: str | None = None) -> str:
    body = (f'<a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p>' if text
            else '<a:p><a:endParaRPr lang="en-US"/></a:p>')
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr>'
            f'<p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{sp_pr}</p:spPr>'
            f'<p:txBody><a:bodyPr/><a:lstStyle/>{body}</p:txBody></p:sp>')


def tree(shapes: str) -> str:
    return ('<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr>'
            '<p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/>'
            f'<a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>{shapes}</p:spTree>')


def layout(shapes: str) -> str:
    return (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sldLayout {NS} type=\"obj\" preserve=\"1\">"
            f'<p:cSld name="Probe">{tree(shapes)}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>')


def slide(shapes: str) -> str:
    return (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld>{tree(shapes)}</p:cSld>"
            '<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')


SLIDE1_RELS = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
               '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
               '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" '
               'Target="../slideLayouts/slideLayout2.xml"/></Relationships>')


def deck(layout_xml: str, slide_xml: str) -> bytes:
    """sample.pptx with its layout 2 and its slide 1 (now on layout 2) replaced."""
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            data = {"ppt/slideLayouts/slideLayout2.xml": layout_xml.encode(),
                    "ppt/slides/slide1.xml": slide_xml.encode(),
                    "ppt/slides/_rels/slide1.xml.rels": SLIDE1_RELS.encode()}.get(item.filename, data)
            dst.writestr(item, data)
    return out.getvalue()


T = xfrm(72, 36, 576, 72)
B1 = xfrm(72, 144, 216, 216)
B2 = xfrm(360, 144, 216, 216)
TITLE = ph_shape(2, "L title", '<p:ph type="title"/>', T)

#: name -> (what is staged, the deck)
FRAMES = {
    "ambiguous-idx": (
        "layout: title at (72,36); <p:ph idx=\"1\"/> at (72,144); <p:ph type=\"body\" idx=\"1\"/> at (360,144). "
        "slide: S1 <p:ph type=\"body\" idx=\"1\"/>, S2 <p:ph idx=\"1\"/>, S3 <p:ph type=\"title\"/>, none with a frame",
        deck(layout(TITLE + ph_shape(3, "L obj 1", '<p:ph idx="1"/>', B1)
                    + ph_shape(4, "L body 1", '<p:ph type="body" idx="1"/>', B2)),
             slide(ph_shape(2, "S1 body idx1", '<p:ph type="body" idx="1"/>', text="S1")
                   + ph_shape(3, "S2 obj idx1", '<p:ph idx="1"/>', text="S2")
                   + ph_shape(4, "S3 title", '<p:ph type="title"/>', text="S3")))),
    "ambiguous-idx-swapped": (
        "as ambiguous-idx with the two idx-1 layout placeholders the other way round: "
        "<p:ph type=\"body\" idx=\"1\"/> at (360,144) first, <p:ph idx=\"1\"/> at (72,144) second",
        deck(layout(TITLE + ph_shape(4, "L body 1", '<p:ph type="body" idx="1"/>', B2)
                    + ph_shape(3, "L obj 1", '<p:ph idx="1"/>', B1)),
             slide(ph_shape(2, "S1 body idx1", '<p:ph type="body" idx="1"/>', text="S1")
                   + ph_shape(3, "S2 obj idx1", '<p:ph idx="1"/>', text="S2")))),
    "missing-idx": (
        "layout: title (no idx) at (72,36); <p:ph idx=\"1\"/> at (72,144). slide: S1 <p:ph type=\"title\" idx=\"7\"/>, "
        "S2 <p:ph type=\"body\" idx=\"9\"/>, S3 <p:ph idx=\"1\"/>, none with a frame",
        deck(layout(TITLE + ph_shape(3, "L obj 1", '<p:ph idx="1"/>', B1)),
             slide(ph_shape(2, "S1 title idx7", '<p:ph type="title" idx="7"/>', text="S1")
                   + ph_shape(3, "S2 body idx9", '<p:ph type="body" idx="9"/>', text="S2")
                   + ph_shape(4, "S3 obj idx1", '<p:ph idx="1"/>', text="S3")))),
    "master-kind": (
        "layout: frameless <p:ph type=\"sldImg\" idx=\"14\"/>, <p:ph type=\"hdr\" idx=\"15\"/>, pic 16, clipArt 17; "
        "the slide's placeholders of each, frameless",
        deck(layout(TITLE + ph_shape(3, "L sldImg 14", '<p:ph type="sldImg" idx="14"/>')
                    + ph_shape(4, "L hdr 15", '<p:ph type="hdr" idx="15"/>')
                    + ph_shape(5, "L pic 16", '<p:ph type="pic" idx="16"/>')
                    + ph_shape(6, "L clipArt 17", '<p:ph type="clipArt" idx="17"/>')),
             slide(ph_shape(2, "S1 sldImg", '<p:ph type="sldImg" idx="14"/>', text="S1")
                   + ph_shape(3, "S2 hdr", '<p:ph type="hdr" idx="15"/>', text="S2")
                   + ph_shape(4, "S3 pic", '<p:ph type="pic" idx="16"/>', text="S3")
                   + ph_shape(5, "S4 clipArt", '<p:ph type="clipArt" idx="17"/>', text="S4")))),
    "master-kind-content": (
        "layout: frameless pic 16, clipArt 17, chart 18, dt 19; the slide's placeholders of each, frameless. "
        "The master: body at (36,126,648,356.4), dt at (36,500.5,168,28.75)",
        deck(layout(TITLE + ph_shape(5, "L pic 16", '<p:ph type="pic" idx="16"/>')
                    + ph_shape(6, "L clipArt 17", '<p:ph type="clipArt" idx="17"/>')
                    + ph_shape(7, "L chart 18", '<p:ph type="chart" idx="18"/>')
                    + ph_shape(8, "L dt 19", '<p:ph type="dt" idx="19"/>')),
             slide(ph_shape(4, "S3 pic", '<p:ph type="pic" idx="16"/>', text="S3")
                   + ph_shape(5, "S4 clipArt", '<p:ph type="clipArt" idx="17"/>', text="S4")
                   + ph_shape(6, "S5 chart", '<p:ph type="chart" idx="18"/>', text="S5")
                   + ph_shape(7, "S6 dt", '<p:ph type="dt" idx="19"/>', text="S6")))),
}


def line(shape_id: int, name: str, y: float, w: str, x: float = 160, length: float = 400) -> str:
    return (f'<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr>'
            f'<p:spPr>{xfrm(x, y, length, 0)}<a:prstGeom prst="line"><a:avLst/></a:prstGeom>'
            f'<a:ln{w}><a:solidFill><a:srgbClr val="000000"/></a:solidFill></a:ln></p:spPr></p:cxnSp>')


LINES = deck(layout(""), slide(line(2, "no w", 262, "") + line(3, "w 9525", 270, ' w="9525"')
                               + line(4, "w 12700", 278, ' w="12700"')))


#: The line triples for the screen: no w, w 9525, w 12700 at y, y + 8, y + 16, every 24 points,
#: full width, so the 400 % view shows several wherever it lands.
SCREEN_LINES = deck(layout(""), slide("".join(
    line(10 + 3 * k, "no w", 6 + 24 * k, "", 0, 720) + line(11 + 3 * k, "w 9525", 14 + 24 * k, ' w="9525"', 0, 720)
    + line(12 + 3 * k, "w 12700", 22 + 24 * k, ' w="12700"', 0, 720) for k in range(22))))

#: Opens the deck in normal view at a fixed window and zoom; answers the window's bounds in points.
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
      set zoom of view of w to 400
      go to slide (view of w) number 1
    end tell
  end timeout
  delay 4
  tell application "Microsoft PowerPoint"
    set w to document window 1 of opened
    set report to "" & ((left position of w) as integer) & "|" & ((top of w) as integer) & "|" & ((width of w) as integer) & "|" & ((height of w) as integer)
  end tell
  do shell script "printf %s " & quoted form of report & " > " & quoted form of outputPath
end run
'''


def ink_rows(png: Path) -> list[dict]:
    """Each run of rows with dark ink in the slide pane's middle columns: its first row and its
    summed darkness per column, in device pixels of full ink -- a line's drawn width. The pane is
    where the window bounds ``SHOW`` sets put it, at pointPixelScale 2."""
    from PIL import Image

    image = Image.open(png).convert("L")
    pixels = image.load()
    columns = range(1300, 1400)
    runs, start, ink = [], None, 0.0
    for y in range(285, 1380):
        dark = sum(255 - pixels[x, y] for x in columns) / (255 * len(columns))
        if dark > 0.02:
            start = y if start is None else start
            ink += dark
        elif start is not None:
            runs.append({"row": start, "pixels": round(ink, 3)})
            start, ink = None, 0.0
    return runs


def capture(tool: Path, version: str | bool) -> None:
    """The on-screen check, added to line-default-width.json."""
    import subprocess
    import tempfile

    shots = Path(tempfile.mkdtemp(prefix="line-capture-"))
    awake = subprocess.Popen(["caffeinate", "-d", "-i", "-u"])
    try:
        with oracle.session() as ppt:
            # the capture folder as an extra argument: the oracle keeps answers by content, and the
            # window must really be open for this capture
            done = ppt.run_script(SHOW, SCREEN_LINES, name="line-capture", tag="bounds", suffix=".txt",
                                  args=[str(shots)], timeout=200)
            if not done:
                raise SystemExit(f"{done.outcome}: {done.detail}")
            width, height = done.path.read_text().strip().split("|")[2:4]
            shot = subprocess.run([str(tool), str(shots / "lines"), "lines", width, height],
                                  capture_output=True, text=True, timeout=90, check=True)
    finally:
        awake.kill()
    # the document window is the capture with ink in its slide pane
    found = [rows for png in sorted(shots.glob("lines-*-sck.png")) if (rows := ink_rows(png))]
    if len(found) != 1:
        raise SystemExit(f"expected one document window with ink, found {len(found)} in {shots}:\n"
                         f"{shot.stdout[-2000:]}{shot.stderr[-500:]}")
    rows = found[0]
    # the rows are 8 pt apart, so the 'no w' line of a triple is two above its w 12700 line (the widest)
    widest = max(row["pixels"] for row in rows)
    triples = [(rows[i - 2]["pixels"], rows[i - 1]["pixels"], row["pixels"])
               for i, row in enumerate(rows) if i >= 2 and row["pixels"] == widest]
    path = OBSERVATIONS / "line-default-width.json"
    record = json.loads(path.read_text())
    record["screen"] = {
        "_about": "On screen (2026-12-02 request of main): the triples (no w, w 9525, w 12700 every 24 pt) at 400 % "
                  "zoom, normal view, the window 1100 x 760 pt captured by ScreenCaptureKit at pointPixelScale 2 "
                  "(8 device pixels a point); 'rows': each line's first row and its ink in device pixels, top "
                  "to bottom, in the middle of the slide pane. A 0.75 pt line is 6 pixels, a 1 pt line 8.",
        "powerpoint": version, "date": date.today().isoformat(),
        "triples_no_w_9525_12700": triples, "rows": rows}
    path.write_text(json.dumps(record, indent=1) + "\n")
    print("line-default-width screen", triples)


def strokes(pdf: bytes, height: float = 540.0) -> list[dict]:
    """Each stroked path of the PDF's page: its line width (the content stream's ``w``, in the
    units its ``cm`` sets: EMU here) and its y from the top, in points."""
    found = []
    for match in re.finditer(rb"stream\r?\n(.*?)\r?\nendstream", pdf, re.S):
        try:
            text = zlib.decompress(match.group(1)).decode("latin-1")
        except zlib.error:
            continue
        width = None
        for token in re.finditer(r"(-?[\d.]+)\s+w\b|(-?[\d.]+)\s+(-?[\d.]+)\s+cm\s+0\s+0\s+m\s+\S+\s+\S+\s+l\s+S", text):
            if token.group(1) is not None:
                width = float(token.group(1))
            else:
                found.append({"width": width, "y_from_top": round(height - float(token.group(3)), 3)})
    return found


def main() -> int:
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    OBSERVATIONS.mkdir(exist_ok=True)
    if "--capture" in sys.argv:
        capture(Path(sys.argv[sys.argv.index("--capture") + 1]), version)
        return 0
    with oracle.session() as ppt:
        for name, (staged, data) in FRAMES.items():
            done = ppt.run_script(DUMP, data, name=f"placeholder-{name}", tag="shapes", suffix=".txt")
            answered = ([dict(zip(("name", "left", "top", "width", "height"), row.split("\t")))
                         for row in done.path.read_text().splitlines() if row]
                        if done else f"{done.outcome}: {done.detail}")
            record = {"_about": f"{name}: {staged}. 'answered': each slide placeholder's frame in points as "
                                "PowerPoint's object model gives it (its decimal comma kept), or why PowerPoint "
                                "gave none. Regenerate with crates/ooxml-oracle/powerpoint/probes/placeholder_probe.py.",
                      "powerpoint": version, "date": date.today().isoformat(), "answered": answered}
            (OBSERVATIONS / f"placeholder-{name}.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
            print(name, json.dumps(answered, ensure_ascii=False))
        done = ppt.export_pdf(LINES, name="line-default-width")
    answered = strokes(done.path.read_bytes()) if done else f"{done.outcome}: {done.detail}"
    record = {"_about": "line-default-width: three horizontal black lines 400 pt long, at y 262 (no w), 270 "
                        "(w=9525) and 278 (w=12700) points from the top; 'answered': PowerPoint's PDF export's "
                        "stroke width of each (EMU: the page's cm scales by 1/12700) by its y. The object model "
                        "agrees (line weight 0.75 for no w, 1.0 for w=12700); 'screen', the on-screen check, is "
                        "added by --capture. Regenerate with crates/ooxml-oracle/powerpoint/probes/placeholder_probe.py.",
              "powerpoint": version, "date": date.today().isoformat(), "answered": answered}
    (OBSERVATIONS / "line-default-width.json").write_text(json.dumps(record, indent=1) + "\n")
    print("line-default-width", answered)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
