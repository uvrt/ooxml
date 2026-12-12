#!/usr/bin/env python3
"""What PowerPoint does with picture fills, media pictures and OLE frames (round 63, lane r63-pptx):

- F1: a shape given a picture fill through the object model (``user picture`` of its fill format,
  the HFS path of a picture staged in ~): whether PowerPoint 16.106 writes one (it wrote none:
  the shape kept its solid fill, with no error);
- F2: a stretched and a tiled picture fill as the tools write them (``dpi="0" rotWithShape="1"``,
  ``a:srcRect``, ``a:stretch/a:fillRect`` or ``a:tile``) saved untouched: that PowerPoint keeps
  them as written;
- M1: a deck with a video picture (its ``a:videoFile`` link, its ``p14:media`` embed, its
  ``p:timing`` media node) opened and saved untouched: that it opens, and what it writes;
- M2: the video picture deleted in PowerPoint and the deck saved: which parts and timing nodes
  remain;
- M3: a deck whose ``p:timing`` still targets the deleted picture's ``spid`` (the media part
  gone with it): whether it opens without a repair prompt (``rejected`` is a repair prompt);
- O1: an OLE frame (an embedded workbook) saved untouched: how PowerPoint writes it.

A made-up deck from the frozen ``sample.pptx`` (``frozen/pptx2svg/decks/vrt``): its slide 1 replaced
by the shapes asked; a made-up one-second test-pattern video (ffmpeg's ``testsrc``), a made-up 8x4
PNG, a made-up workbook. PowerPoint opens each through the oracle's Session (its lock, the deck
staged in ~).

    python crates/ooxml-oracle/powerpoint/probes/media_fill_probe.py

writes crates/ooxml-oracle/powerpoint/observations/media-fill.json.
"""

from __future__ import annotations

import io
import json
import plistlib
import re
import struct
import subprocess
import sys
import tempfile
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
NS = ('xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
      'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"')
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
#: The picture PowerPoint is handed for a fill: staged in ~ beside the deck (the oracle's prefix).
FILL_PICTURE = oracle.STAGING / f"{oracle.PREFIX}media-fill-picture.png"

#: Opens the deck, runs the step named in argument 3 on slide 1, saves it as argument 2.
EDIT = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set step to item 3 of argv
  set picturePath to item 4 of argv
  set hfsPicture to (POSIX file picturePath) as text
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
      repeat with i from (count of shapes of s) to 1 by -1
        set sh to shape i of s
        set n to name of sh
        if step is "fill" and n is "Fill target" then user picture (fill format of sh) picture file hfsPicture
        if step is "delete-video" and n is "Clip" then delete sh
      end repeat
      save opened in outFile as save as Open XML presentation
      repeat with i from (count of presentations) to 1 by -1
        set candidate to presentation i
        if (full name of candidate as text) is in {inputPath, outputPath} then close candidate saving no
      end repeat
    end tell
  end timeout
end run
'''


def png(width: int, height: int, rgb: tuple[int, int, int]) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\x00" + bytes(rgb) * width for _ in range(height))
    header = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")


def video() -> bytes:
    with tempfile.TemporaryDirectory() as folder:
        out = Path(folder) / "clip.mp4"
        subprocess.run(["ffmpeg", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc=duration=1:size=160x90:rate=10",
                        "-pix_fmt", "yuv420p", "-c:v", "libx264", str(out)], check=True)
        return out.read_bytes()


def workbook() -> bytes:
    """A made-up one-cell workbook."""
    parts = {
        "[Content_Types].xml": '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>',
        "_rels/.rels": f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="{R}"><sheets><sheet name="Sheet1" sheetId="1" r:id="rId1"/></sheets></workbook>',
        "xl/_rels/workbook.xml.rels": f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{R}/worksheet" Target="worksheets/sheet1.xml"/></Relationships>',
        "xl/worksheets/sheet1.xml": '<?xml version="1.0" encoding="UTF-8" standalone="yes"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><v>42</v></c></row></sheetData></worksheet>',
    }
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name, text in parts.items():
            z.writestr(name, text)
    return out.getvalue()


def frame(x: int, y: int) -> str:
    return f'<a:off x="{x}" y="{y}"/><a:ext cx="2400000" cy="1350000"/>'


def rect(shape_id: int, name: str, x: int, y: int, fill: str) -> str:
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{shape_id}" name="{name}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr><a:xfrm>{frame(x, y)}</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{fill}</p:spPr>'
            '</p:sp>')


CLIP = ('<p:pic><p:nvPicPr><p:cNvPr id="4" name="Clip"><a:hlinkClick r:id="" action="ppaction://media"/></p:cNvPr>'
        '<p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr><a:videoFile r:link="rId11"/><p:extLst>'
        '<p:ext uri="{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}"><p14:media '
        'xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" r:embed="rId12"/></p:ext></p:extLst>'
        '</p:nvPr></p:nvPicPr><p:blipFill><a:blip r:embed="rId13"/><a:stretch><a:fillRect/></a:stretch></p:blipFill>'
        f'<p:spPr><a:xfrm>{frame(500000, 3200000)}</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>'
        '</p:pic>')

OLE = ('<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="5" name="Sheet object"/><p:cNvGraphicFramePr>'
       '<a:graphicFrameLocks noChangeAspect="1"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>'
       f'<p:xfrm>{frame(3500000, 3200000)}</p:xfrm><a:graphic>'
       '<a:graphicData uri="http://schemas.openxmlformats.org/presentationml/2006/ole">'
       '<p:oleObj name="Worksheet" r:id="rId14" imgW="2400000" imgH="1350000" progId="Excel.Sheet.12"><p:embed/>'
       '<p:pic><p:nvPicPr><p:cNvPr id="0" name=""/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill>'
       '<a:blip r:embed="rId15"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm>'
       f'{frame(3500000, 3200000)}</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>'
       '</p:oleObj></a:graphicData></a:graphic></p:graphicFrame>')

TIMING = ('<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst>'
          '<p:video><p:cMediaNode vol="80000"><p:cTn id="2" fill="hold" display="0"><p:stCondLst>'
          '<p:cond delay="indefinite"/></p:stCondLst></p:cTn><p:tgtEl><p:spTgt spid="4"/></p:tgtEl></p:cMediaNode>'
          '</p:video></p:childTnLst></p:cTn></p:par></p:tnLst></p:timing>')

STRETCH = ('<a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId13"/><a:srcRect/>'
           '<a:stretch><a:fillRect/></a:stretch></a:blipFill>')

TILE = ('<a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rId13"/><a:srcRect/>'
        '<a:tile tx="0" ty="0" sx="50000" sy="50000" flip="none" algn="tl"/></a:blipFill>')


def deck(clip: bool, timing: bool) -> bytes:
    shapes = (rect(2, "Fill target", 500000, 500000, '<a:solidFill><a:srgbClr val="4472C4"/></a:solidFill>')
              + rect(3, "Tiled", 3500000, 500000, TILE) + rect(6, "Stretched", 6500000, 500000, STRETCH)
              + (CLIP if clip else "") + OLE)
    slide = (f"<?xml version='1.0' encoding='UTF-8' standalone='yes'?>\n<p:sld {NS}><p:cSld><p:spTree>"
             '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>'
             f'{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>'
             f'{TIMING if timing else ""}</p:sld>')
    rel = '<Relationship Id="{}" Type="{}" Target="{}"{}/>'
    rels = [rel.format("rId1", f"{R}/slideLayout", "../slideLayouts/slideLayout1.xml", "")]
    if clip:
        rels.append(rel.format("rId11", f"{R}/video", "../media/media1.mp4", ""))
        rels.append(rel.format("rId12", "http://schemas.microsoft.com/office/2007/relationships/media",
                               "../media/media1.mp4", ""))
    rels.append(rel.format("rId13", f"{R}/image", "../media/image1.png", ""))
    rels.append(rel.format("rId14", f"{R}/package", "../embeddings/Microsoft_Excel_Worksheet.xlsx", ""))
    rels.append(rel.format("rId15", f"{R}/image", "../media/image2.png", ""))
    slide_rels = ('<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Relationships '
                  'xmlns="http://schemas.openxmlformats.org/package/2006/relationships">' + "".join(rels)
                  + "</Relationships>")
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item)
            if item.filename == "ppt/slides/slide1.xml":
                data = slide.encode()
            elif item.filename == "ppt/slides/_rels/slide1.xml.rels":
                data = slide_rels.encode()
            elif item.filename == "[Content_Types].xml":
                text = data.decode()
                defaults = "".join(
                    f'<Default Extension="{e}" ContentType="{t}"/>'
                    for e, t in (("png", "image/png"), ("mp4", "video/mp4"),
                                 ("xlsx", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"))
                    if f'Extension="{e}"' not in text)
                data = re.sub(r"(<Types[^>]*>)", lambda m: m.group(1) + defaults, text, count=1).encode()
            dst.writestr(item, data)
        if clip:
            dst.writestr("ppt/media/media1.mp4", video())
        dst.writestr("ppt/media/image1.png", png(8, 4, (200, 60, 40)))
        dst.writestr("ppt/media/image2.png", png(8, 4, (40, 160, 60)))
        dst.writestr("ppt/embeddings/Microsoft_Excel_Worksheet.xlsx", workbook())
    return out.getvalue()


def shape_xml(xml: str, name: str) -> str | None:
    for kind in ("sp", "pic", "graphicFrame"):
        for m in re.finditer(rf"<p:{kind}>.*?</p:{kind}>", xml, re.S):
            if f'name="{name}"' in m.group(0):
                return m.group(0)
    return None


def read_back(data: bytes) -> dict:
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        names = sorted(z.namelist())
        slide = z.read("ppt/slides/slide1.xml").decode()
        rels = z.read("ppt/slides/_rels/slide1.xml.rels").decode()
    timing = re.search(r"<p:timing>.*</p:timing>", slide, re.S)
    return {
        "media_parts": [n for n in names if n.startswith(("ppt/media/", "ppt/embeddings/"))],
        "slide_rels": re.findall(r"<Relationship [^>]*/>", rels),
        "fill_target": shape_xml(slide, "Fill target"),
        "tiled": shape_xml(slide, "Tiled"),
        "stretched": shape_xml(slide, "Stretched"),
        "clip": shape_xml(slide, "Clip"),
        "ole": shape_xml(slide, "Sheet object"),
        "timing": timing.group(0) if timing else None,
    }


def main() -> int:
    version = APP.exists() and plistlib.loads(APP.read_bytes()).get("CFBundleShortVersionString")
    full = deck(clip=True, timing=True)
    dangling = deck(clip=False, timing=True)
    result = {"probe": "media-fill", "date": date.today().isoformat(), "powerpoint": version,
              "lane": "r63-pptx", "runs": {}}
    FILL_PICTURE.write_bytes(png(8, 4, (30, 90, 200)))
    try:
        with oracle.session() as session:
            session.launch()
            for step in ("save", "fill", "delete-video", "dangling-timing"):
                data = dangling if step == "dangling-timing" else full
                done = session.run_script(EDIT, data, name="media-fill", tag=step, args=[step, str(FILL_PICTURE)])
                entry = {"outcome": done.outcome}
                if done:
                    entry.update(read_back(done.path.read_bytes()))
                else:
                    entry["detail"] = done.detail
                result["runs"][step] = entry
    finally:
        FILL_PICTURE.unlink(missing_ok=True)
    OBSERVATIONS.mkdir(exist_ok=True)
    (OBSERVATIONS / "media-fill.json").write_text(json.dumps(result, indent=1) + "\n")
    print(json.dumps(result, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
