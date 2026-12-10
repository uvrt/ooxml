#!/usr/bin/env python3
"""What PowerPoint does with the shape ids a co-authoring refresh meets (phase 4 CF-D2, lane ph4-cf):

- M1: whether it keeps pptx-agent's stamp (``p:cNvPr/a:extLst/a:ext[@uri]/pa:id/@val``) on a
  shape it saves untouched, on one whose text it edits, on one it moves, and on the copy of a
  stamped shape it duplicates;
- M2: where two shapes of one slide share a ``cNvPr@id`` (one stamped, one with only an
  ``a16:creationId``, two with neither), which one it renumbers, if any, on a save, and with an
  edit.

A made-up deck from the frozen ``sample.pptx`` (``frozen/pptx2svg/decks/vrt``): its slide 1
replaced by seven text boxes. PowerPoint opens it through the oracle's Session (its lock, the
deck staged in ~), runs ``EDIT`` (nothing, or the edits), saves it, and the saved slide's shapes
are read back: name, ``cNvPr@id``, the stamp's value, the ``a16:creationId``.

With ``--merged <dir>``, each deck in ``<dir>`` (merged by shape in a session: the session's
ignored test ``foreign::merged_decks_for_the_probe`` writes them) is opened and saved too: that
it opens without a repair (``done``; a repair prompt is ``rejected``) and the ids its slide 1
holds before and after PowerPoint's save.

    OOXML_MERGED_DECKS=<dir> cargo test -p ooxml-session-slides --test integration -- --ignored merged_decks
    python crates/ooxml-oracle/powerpoint/probes/shape_ids_probe.py --merged <dir>

writes crates/ooxml-oracle/powerpoint/observations/shape-ids.json.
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
import oracle  # noqa: E402

SAMPLE = HERE.parents[1] / "frozen/pptx2svg/decks/vrt/sample.pptx"
OBSERVATIONS = HERE.parent / "observations"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")
NS = ('xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"')
STAMP_URI = "{4D9F3A21-7C6B-4E52-9E1A-PPTXAGENTID01}"
STAMP_NS = "https://github.com/uvrt/pptx-agent/2026/ids"
CREATION_URI = "{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}"
A16 = "http://schemas.microsoft.com/office/drawing/2014/main"

#: name, cNvPr id, stamp value or None, creationId or None
SHAPES = [
    ("Stamped A", 2, "2", None),
    ("Stamped B", 3, "3", "{11111111-1111-4111-8111-111111111111}"),
    ("Plain C", 4, None, None),
    ("Dup stamped", 5, "5", None),
    ("Dup created", 5, None, "{22222222-2222-4222-8222-222222222222}"),
    ("Dup plain 1", 6, None, None),
    ("Dup plain 2", 6, None, None),
]

#: Opens the deck, runs the edits named in argument 3 on slide 1, saves it as argument 2.
EDIT = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set edits to item 3 of argv
  set inFile to POSIX file inputPath
  set outFile to POSIX file outputPath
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
      if edits is "edit" then
        repeat with i from 1 to count of shapes of s
          set sh to shape i of s
          set n to name of sh
          if n is "Stamped A" then set content of text range of text frame of sh to "Edited A"
          if n is "Stamped B" then set left position of sh to 400
          if n is "Dup created" then set content of text range of text frame of sh to "Edited dup"
          if n is "Dup plain 2" then set content of text range of text frame of sh to "Edited plain 2"
        end repeat
      end if
      if edits is "duplicate" then
        duplicate shape 1 of s
      end if
      save opened in outFile as save as Open XML presentation
      repeat with i from (count of presentations) to 1 by -1
        set candidate to presentation i
        if (full name of candidate as text) is in {inputPath, outputPath} then close candidate saving no
      end repeat
    end tell
  end timeout
end run
'''


def shape(name: str, shape_id: int, stamp: str | None, creation: str | None, at: int) -> str:
    exts = ""
    if creation:
        exts += f'<a:ext uri="{CREATION_URI}"><a16:creationId xmlns:a16="{A16}" id="{creation}"/></a:ext>'
    if stamp:
        exts += f'<a:ext uri="{STAMP_URI}"><pa:id xmlns:pa="{STAMP_NS}" val="{stamp}"/></a:ext>'
    ext_list = f"<a:extLst>{exts}</a:extLst>" if exts else ""
    y = 400000 + at * 700000
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{shape_id}" name="{name}">{ext_list}</p:cNvPr><p:cNvSpPr txBox="1"/>'
            f'<p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="500000" y="{y}"/><a:ext cx="3000000" cy="500000"/>'
            '</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>'
            f'<a:p><a:r><a:rPr lang="en-US"/><a:t>{name}</a:t></a:r></a:p></p:txBody></p:sp>')


def deck() -> bytes:
    shapes = "".join(shape(*s, at) for at, s in enumerate(SHAPES))
    slide = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld><p:spTree>"
             '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>'
             f'{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>')
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = slide.encode() if item.filename == "ppt/slides/slide1.xml" else src.read(item)
            dst.writestr(item, data)
    return out.getvalue()


def shapes_of(data: bytes) -> list[dict]:
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        xml = z.read("ppt/slides/slide1.xml").decode()
    out = []
    for c in re.finditer(r"<p:cNvPr\b([^>]*?)(/>|>(.*?)</p:cNvPr>)", xml, re.S):
        attrs, inner = c.group(1), c.group(3) or ""
        name = re.search(r'name="([^"]*)"', attrs).group(1)
        if not name:
            continue
        stamp = re.search(r'<\w+:id\b[^>]*\bval="([^"]*)"', inner)
        creation = re.search(r'creationId\b[^>]*\bid="([^"]*)"', inner)
        out.append({"name": name, "id": int(re.search(r'\bid="(\d+)"', attrs).group(1)),
                    "stamp": stamp.group(1) if stamp else None,
                    "creation_id": creation.group(1) if creation else None})
    return out


def main() -> int:
    merged_dir = None
    if len(sys.argv) == 3 and sys.argv[1] == "--merged":
        merged_dir = Path(sys.argv[2])
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    data = deck()
    result = {"probe": "shape-ids", "date": date.today().isoformat(), "powerpoint": version,
              "lane": "ph4-cf (CF-D2)", "given": shapes_of(data), "runs": {}}
    with oracle.session() as session:
        for edits in ("save", "edit", "duplicate"):
            done = session.run_script(EDIT, data, name="shape-ids", tag=edits, args=[edits])
            if not done:
                result["runs"][edits] = {"outcome": done.outcome, "detail": done.detail}
                continue
            result["runs"][edits] = {"outcome": "done", "shapes": shapes_of(done.path.read_bytes())}
        if merged_dir is not None:
            result["merged"] = {}
            for path in sorted(merged_dir.glob("*.pptx")):
                merged = path.read_bytes()
                done = session.run_script(EDIT, merged, name="shape-ids", tag=f"merged-{path.stem}", args=["save"])
                entry = {"outcome": done.outcome, "given": shapes_of(merged)}
                if done:
                    entry["saved"] = shapes_of(done.path.read_bytes())
                else:
                    entry["detail"] = done.detail
                result["merged"][path.stem] = entry
    OBSERVATIONS.mkdir(exist_ok=True)
    (OBSERVATIONS / "shape-ids.json").write_text(json.dumps(result, indent=1) + "\n")
    print(json.dumps(result, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
