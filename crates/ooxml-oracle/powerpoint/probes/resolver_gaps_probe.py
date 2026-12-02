#!/usr/bin/env python3
"""Where pptx-agent 0.1.27 and the slide resolver (pptx2svg 0.3.10's rules) disagree on a drawn
colour or fill, what PowerPoint draws (Phase 4 T1, lane ph4-t1; the `compact` read).

Made-up decks from the frozen ``sample.pptx`` (``frozen/pptx2svg/decks/vrt``), each on its slide
1 (layout 2):

- ``orphan``: a slide ``<p:ph type="subTitle" idx="4294967295"/>`` no layout placeholder has the
  idx of, its run stating no colour; the master's body placeholder's list style states FF0000 at
  level 1, the master's ``bodyStyle`` tx1 (black). A plain body placeholder (idx 1) beside it.
- ``picture-text``: layout 2's title placeholder's list style states ``a:blipFill`` (a red and
  green checkered picture) at level 1; the slide's title's run states no fill.
- ``fills``: the theme's fill styles of BetterOffice's ``style-matrix-deck`` fixture (1: a pct5
  pattern ABCDEF on FFFFFF, 2: a gradient, 3: ``phClr lumMod 50% lumOff 10%``; background 1001
  ``phClr lumMod 25% lumOff 20%``, 1002 556677), and its shapes: ``fillRef`` 3 and 1001 with an
  ``808080 lumMod 50% lumOff 10%`` reference colour, ``fillRef`` 1000 and 1002 (accent1), an own
  ``a:pattFill prst="pct5"`` with no colours over ``fillRef`` 3, a placeholder idx 52 whose
  layout placeholder has ``fillRef`` 3, a placeholder idx 2 with no style over a layout
  placeholder of ``fillRef`` 1 (accent6), a placeholder idx 4 with ``fillRef`` 0.

PowerPoint opens each deck (``oracle.py``, its lock, the deck staged in ~): its object model gives
each shape's fill (visible, type, fore and back colour, pattern) and its first run's font colour
and text fill type (``DUMP``); the window is captured on screen at 100 % (``SHOW``).

    python crates/ooxml-oracle/powerpoint/probes/resolver_gaps_probe.py

writes crates/ooxml-oracle/powerpoint/observations/resolver-gaps-<deck>.json, and the captures
to the oracle's folder (their names in the JSON).
"""

from __future__ import annotations

import io
import json
import re
import struct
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
EMU = 12700
NS = ('xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"')

#: Each shape of slide 1: name, fill (visible, type, fore, back, pattern), first run's font colour
#: and its text fill's type -- tab separated, "?" where PowerPoint answers nothing.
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
        set line_ to (name of sh)
        try
          set f to fill format of sh
          set line_ to line_ & tab & (visible of f as text) & tab & (fill format type of f as text)
          try
            set c to fore color of f
            set line_ to line_ & tab & ((item 1 of c) as text) & "," & ((item 2 of c) as text) & "," & ((item 3 of c) as text)
          on error
            set line_ to line_ & tab & "?"
          end try
          try
            set c to back color of f
            set line_ to line_ & tab & ((item 1 of c) as text) & "," & ((item 2 of c) as text) & "," & ((item 3 of c) as text)
          on error
            set line_ to line_ & tab & "?"
          end try
          try
            set line_ to line_ & tab & (pattern of f as text)
          on error
            set line_ to line_ & tab & "?"
          end try
        on error
          set line_ to line_ & tab & "?" & tab & "?" & tab & "?" & tab & "?" & tab & "?"
        end try
        try
          set ft to font of text range of text frame of sh
          set c to font color of ft
          set line_ to line_ & tab & ((item 1 of c) as text) & "," & ((item 2 of c) as text) & "," & ((item 3 of c) as text)
          try
            set line_ to line_ & tab & (fill format type of (fill format of ft) as text)
          on error
            set line_ to line_ & tab & "?"
          end try
        on error
          set line_ to line_ & tab & "?" & tab & "?"
        end try
        set report to report & line_ & linefeed
      end repeat
      close opened saving no
    end tell
  end timeout
  do shell script "printf %s " & quoted form of report & " > " & quoted form of outputPath
end run
'''

COLUMNS = ("name", "fill_visible", "fill_type", "fill_fore", "fill_back", "pattern", "font_color", "text_fill_type")

#: Opens the deck in normal view at 100 %; answers the window's bounds in points.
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
      set zoom of view of w to 100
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


def xfrm(x, y, w, h) -> str:
    return f'<a:xfrm><a:off x="{x * EMU}" y="{y * EMU}"/><a:ext cx="{w * EMU}" cy="{h * EMU}"/></a:xfrm>'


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


def text_body(text: str, list_style: str = "<a:lstStyle/>") -> str:
    return (f'<p:txBody><a:bodyPr/>{list_style}<a:p><a:r><a:rPr lang="en-US" sz="2800"/><a:t>{text}</a:t></a:r>'
            '</a:p></p:txBody>')


def sp(shape_id: int, name: str, nv_pr: str = "", sp_pr: str = "", style: str = "", text: str | None = None,
       list_style: str = "<a:lstStyle/>") -> str:
    body = text_body(text, list_style) if text is not None else ""
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvSpPr/><p:nvPr>{nv_pr}</p:nvPr></p:nvSpPr>'
            f'<p:spPr>{sp_pr}</p:spPr>{style}{body}</p:sp>')


def style(fill_ref: str) -> str:
    return ('<p:style><a:lnRef idx="0"><a:schemeClr val="accent1"/></a:lnRef>'
            f'{fill_ref}<a:effectRef idx="0"><a:schemeClr val="accent1"/></a:effectRef>'
            '<a:fontRef idx="minor"><a:schemeClr val="lt1"/></a:fontRef></p:style>')


RECT = '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>'
SLIDE1_RELS = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
               '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
               '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" '
               'Target="../slideLayouts/slideLayout2.xml"/></Relationships>')
LAYOUT2_RELS = ("<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n"
                '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
                '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" '
                'Target="../slideMasters/slideMaster1.xml"/>'
                '<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" '
                'Target="../media/probe-checker.png"/></Relationships>')


def checker_png(size: int = 16) -> bytes:
    """A size x size PNG of red and green 4-pixel squares."""
    rows = b"".join(b"\0" + b"".join((b"\xff\0\0" if (x // 4 + y // 4) % 2 else b"\0\xc0\0") for x in range(size))
                    for y in range(size))

    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def deck(replace: dict[str, bytes | str], edits: dict[str, tuple[str, str]] | None = None,
         add: dict[str, bytes] | None = None) -> bytes:
    """sample.pptx with parts replaced, edited (a regular expression and its replacement, once)
    and added (with a png default content type)."""
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if item.filename in replace:
                value = replace[item.filename]
                data = value.encode() if isinstance(value, str) else value
            if edits and item.filename in edits:
                pattern, new = edits[item.filename]
                text, count = re.subn(pattern, new, data.decode(), count=1, flags=re.S)
                if count != 1:
                    raise SystemExit(f"{item.filename}: {pattern!r} not found")
                data = text.encode()
            if item.filename == "[Content_Types].xml" and add and b'Extension="png"' not in data:
                data = data.replace(b"<Default ", b'<Default Extension="png" ContentType="image/png"/><Default ', 1)
            dst.writestr(item, data)
        for name, data in (add or {}).items():
            dst.writestr(name, data)
    return out.getvalue()


BASE_RELS = {"ppt/slides/_rels/slide1.xml.rels": SLIDE1_RELS}

#: (1) the orphan subtitle, a body placeholder beside it; the master body placeholder's list
#: style red at level 1.
ORPHAN = deck(
    {**BASE_RELS,
     "ppt/slideLayouts/slideLayout2.xml": layout(
         sp(2, "L title", '<p:ph type="title"/>', xfrm(36, 20, 648, 60), text="Title")
         + sp(3, "L body", '<p:ph idx="1"/>', xfrm(36, 300, 648, 200), text="Body")),
     "ppt/slides/slide1.xml": slide(
         sp(2, "orphan subTitle", '<p:ph type="subTitle" idx="4294967295"/>', xfrm(36, 100, 648, 120) + RECT,
            text="Orphan subtitle text")
         + sp(3, "body idx 1", '<p:ph idx="1"/>', text="Body placeholder text"))},
    edits={"ppt/slideMasters/slideMaster1.xml": (
        r'(<p:ph type="body" idx="1"/>.*?)<a:lstStyle/>',
        r'\1<a:lstStyle><a:lvl1pPr><a:defRPr><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></a:defRPr>'
        r'</a:lvl1pPr></a:lstStyle>')})

#: (2) a layout title whose level 1 run defaults are picture filled.
PICTURE_TEXT = deck(
    {**BASE_RELS,
     "ppt/slideLayouts/_rels/slideLayout2.xml.rels": LAYOUT2_RELS,
     "ppt/slideLayouts/slideLayout2.xml": layout(
         sp(2, "L title", '<p:ph type="title"/>', xfrm(36, 40, 648, 160),
            text="Title", list_style='<a:lstStyle><a:lvl1pPr><a:defRPr sz="9600" b="1"><a:blipFill>'
                                     '<a:blip r:embed="rId9"/><a:tile tx="0" ty="0" sx="400000" sy="400000"/>'
                                     '</a:blipFill></a:defRPr></a:lvl1pPr></a:lstStyle>')),
     "ppt/slides/slide1.xml": slide(sp(2, "title", '<p:ph type="title"/>', text="PICTURE"))},
    add={"ppt/media/probe-checker.png": checker_png()})

FILL_STYLES = (
    '<a:fillStyleLst><a:pattFill prst="pct5"><a:fgClr><a:srgbClr val="ABCDEF"/></a:fgClr><a:bgClr>'
    '<a:srgbClr val="FFFFFF"/></a:bgClr></a:pattFill><a:gradFill><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr">'
    '<a:lumMod val="50000"/><a:lumOff val="10000"/></a:schemeClr></a:gs><a:gs pos="50000"><a:srgbClr val="123456"/>'
    '</a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:lumMod val="25000"/><a:lumOff val="20000"/></a:schemeClr>'
    '</a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill><a:solidFill><a:schemeClr val="phClr">'
    '<a:lumMod val="50000"/><a:lumOff val="10000"/></a:schemeClr></a:solidFill></a:fillStyleLst>')
BG_FILL_STYLES = (
    '<a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"><a:lumMod val="25000"/><a:lumOff val="20000"/>'
    '</a:schemeClr></a:solidFill><a:solidFill><a:srgbClr val="556677"/></a:solidFill><a:solidFill>'
    '<a:srgbClr val="778899"/></a:solidFill></a:bgFillStyleLst>')
GREY = '<a:srgbClr val="808080"><a:lumMod val="50000"/><a:lumOff val="10000"/></a:srgbClr>'
ACCENT1 = '<a:schemeClr val="accent1"/>'


def fill_ref(idx: int, colour: str = ACCENT1) -> str:
    return f'<a:fillRef idx="{idx}">{colour}</a:fillRef>'


def box(k: int) -> str:
    """The k-th of 4 x 3 boxes of 120 pt, 40 pt apart."""
    return xfrm(40 + (k % 4) * 170, 40 + (k // 4) * 170, 120, 120) + RECT


#: (3) BetterOffice's style-matrix cases.
FILLS = deck(
    {**BASE_RELS,
     "ppt/slideLayouts/slideLayout2.xml": layout(
         sp(2, "L styled idx 2", '<p:ph idx="2"/>', box(5), style(fill_ref(1, '<a:schemeClr val="accent6"/>')),
            text="L2")
         + sp(3, "L plain idx 4", '<p:ph idx="4"/>', box(6), text="L4")
         + sp(4, "L idx 52", '<p:ph idx="52"/>', box(7), style(fill_ref(3)), text="L52")),
     "ppt/slides/slide1.xml": slide(
         sp(2, "fillRef 3 grey", "", box(0), style(fill_ref(3, GREY)))
         + sp(3, "fillRef 1001 grey", "", box(1), style(fill_ref(1001, GREY)))
         + sp(4, "fillRef 1000", "", box(2), style(fill_ref(1000)))
         + sp(5, "fillRef 1002", "", box(3), style(fill_ref(1002)))
         + sp(6, "pattFill no colours", "", box(4) + '<a:pattFill prst="pct5"/>', style(fill_ref(3)))
         + sp(7, "ph idx 2 no style", '<p:ph idx="2"/>', text="S2")
         + sp(8, "ph idx 4 fillRef 0", '<p:ph idx="4"/>', "", style(fill_ref(0)), text="S4")
         + sp(9, "ph idx 52 fillRef 3", '<p:ph idx="52"/>', box(7), style(fill_ref(3)), text="S52"))},
    edits={"ppt/theme/theme1.xml": (r"<a:fillStyleLst>.*?</a:fillStyleLst>", FILL_STYLES)})


def with_bg_styles(data: bytes) -> bytes:
    """``data`` with the theme's background fill styles replaced."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            part = src.read(item.filename)
            if item.filename == "ppt/theme/theme1.xml":
                text, count = re.subn(r"<a:bgFillStyleLst>.*?</a:bgFillStyleLst>", BG_FILL_STYLES, part.decode(),
                                      count=1, flags=re.S)
                if count != 1:
                    raise SystemExit("theme1.xml: no bgFillStyleLst")
                part = text.encode()
            dst.writestr(item, part)
    return out.getvalue()


DECKS = {
    "orphan": ("(1) the orphan subTitle (idx 4294967295) and a body placeholder; the master body placeholder's "
               "level 1 red, its bodyStyle tx1", ORPHAN),
    "picture-text": ("(2) a layout title whose level 1 defRPr has a blipFill (red/green checker); the slide's "
                     "title states no fill", PICTURE_TEXT),
    "fills": ("(3) style-matrix-deck's fill references, pattern and placeholders (see the module notes)",
              with_bg_styles(FILLS)),
}


def main() -> int:
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    OBSERVATIONS.mkdir(exist_ok=True)
    only = sys.argv[1:]
    with oracle.session() as ppt:
        for name, (staged, data) in DECKS.items():
            if only and name not in only:
                continue
            done = ppt.run_script(DUMP, data, name=f"resolver-gaps-{name}", tag="shapes", suffix=".txt")
            answered = ([dict(zip(COLUMNS, row.split("\t"))) for row in done.path.read_text().splitlines() if row]
                        if done else f"{done.outcome}: {done.detail}")
            shot = ppt.capture_window(SHOW, data, name=f"resolver-gaps-{name}")
            record = {"_about": f"{name}: {staged}. 'answered': each slide 1 shape's fill (visible, type, fore and "
                                "back colour as 0-255 RGB, pattern) and its first run's font colour and text fill "
                                "type, as PowerPoint's object model gives them; 'screen': the name, in the oracle's folder, of the window captured at 100 % "
                                "in normal view. Regenerate with "
                                "crates/ooxml-oracle/powerpoint/probes/resolver_gaps_probe.py.",
                      "powerpoint": version, "date": date.today().isoformat(), "answered": answered,
                      "screen": shot.path.name if shot else f"{shot.outcome}: {shot.detail}"}
            (OBSERVATIONS / f"resolver-gaps-{name}.json").write_text(
                json.dumps(record, indent=1, ensure_ascii=False) + "\n")
            print(name, json.dumps(answered, ensure_ascii=False), record["screen"])
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
