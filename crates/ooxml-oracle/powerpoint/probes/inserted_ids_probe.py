#!/usr/bin/env python3
"""The ids PowerPoint gives what a person adds beside an agent (lane coauth-renumbered): for a
new shape, text box, table, picture, line, connector and slide, and for a group copied, made through its object
model, the ``cNvPr@id``, whether it writes an ``a16:creationId``, and for a slide the ``sldId``
and the ``p14:creationId``.

Each thing is added alone to a made-up deck (the frozen ``sample.pptx``, its slide 1 holding two
boxes with ids 2 and 7, so that the lowest free id, 3, and the highest plus one, 8, differ), and
a slide to the deck with its slides' ids made 256, 300 and 280 on (the highest neither last nor
next to a free one). The deck PowerPoint saved is read back.

    python crates/ooxml-oracle/powerpoint/probes/inserted_ids_probe.py

writes crates/ooxml-oracle/powerpoint/observations/inserted-ids.json.
"""

from __future__ import annotations

import io
import json
import plistlib
import re
import struct
import sys
import zipfile
import zlib
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import shape_ids_probe as ids  # noqa: E402

PRESENTATION = "ppt/presentation.xml"
FRAME = "left position:50, top:50, width:200, height:80"
#: What is added: its statements, ``p`` the deck, ``s`` its slide 1, ``img`` a picture's path.
ADDED = {
    "shape": f"make new shape at end of s with properties {{auto shape type:autoshape rectangle, {FRAME}}}",
    "text box": f"make new text box at end of s with properties {{{FRAME}}}",
    "table": f"make new shape table at end of s with properties {{number of rows:2, number of columns:2, {FRAME}}}",
    "picture": f"make new picture at end of s with properties {{file name:img, {FRAME}}}",
    "line": "make new line shape at end of s with properties "
            "{begin line X:50, begin line Y:50, end line X:200, end line Y:90}",
    "connector": f"make new connector at end of s with properties {{{FRAME}}}",
    # (its dictionary's ``group`` is refused by every shape range: a group is copied instead)
    "group copied": "duplicate shape 1 of s",
    "slide": "make new slide at end of p with properties {custom layout:custom layout 2 of slide master of p}",
}
SCRIPT = """
on run argv
  set inFile to POSIX file (item 1 of argv)
  set outFile to POSIX file (item 2 of argv)
  set img to item 3 of argv
  tell application "Microsoft PowerPoint"
    open inFile
    delay 3
    set p to active presentation
    set s to slide 1 of p
    ADD
    save p in outFile as save as Open XML presentation
    close p saving no
  end tell
end run
"""


def png() -> bytes:
    """A made-up picture: 2 x 2 blue pixels."""
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\0" + b"\x20\x40\xc0" * 2 for _ in range(2))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 2, 2, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


#: The two boxes in a group (id 9), for ``group copied``.
GROUP = ('<p:grpSp><p:nvGrpSpPr><p:cNvPr id="9" name="Given group"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr>'
         '<a:xfrm><a:off x="500000" y="400000"/><a:ext cx="3000000" cy="1200000"/><a:chOff x="500000" y="400000"/>'
         '<a:chExt cx="3000000" cy="1200000"/></a:xfrm></p:grpSpPr>%s</p:grpSp>')


def deck(kind: str) -> bytes:
    given = [ids.shape("Box A", 2, None, None, 0), ids.shape("Box B", 7, None, None, 1)]
    shapes = GROUP % "".join(given) if kind == "group copied" else "".join(given)
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(ids.deck())) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item)
            if item.filename == "ppt/slides/slide1.xml":
                data = re.sub(rb"<p:sp>.*</p:sp>", shapes.encode(), data, flags=re.S)
            elif kind == "slide" and item.filename == PRESENTATION:
                to = iter([256, 300, *range(280, 300)])
                old = re.findall(rb'<p:sldId [^>]*\bid="(\d+)"', data)
                pairs = {was: str(next(to)).encode() for was in old}
                data = re.sub(rb'(<p(?:14)?:sldId [^>]*?\bid=")(\d+)"',
                              lambda m: m.group(1) + pairs.get(m.group(2), m.group(2)) + b'"', data)
            dst.writestr(item, data)
    return out.getvalue()


def slides_of(data: bytes) -> list[dict]:
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        rels = re.findall(r"<Relationship [^>]*>", z.read("ppt/_rels/presentation.xml.rels").decode())
        targets = {re.search(r'\bId="([^"]*)"', r).group(1): re.search(r'Target="([^"]*)"', r).group(1) for r in rels}
        out = []
        for m in re.finditer(r"<p:sldId [^>]*>", z.read(PRESENTATION).decode()):
            part = targets[re.search(r'r:id="([^"]*)"', m.group(0)).group(1)]
            made = re.search(r'<p14:creationId\b[^>]*\bval="(\d+)"', z.read("ppt/" + part).decode())
            out.append({"id": int(re.search(r'\bid="(\d+)"', m.group(0)).group(1)), "creation_id": bool(made)})
    return out


def main() -> int:
    result = {"probe": "inserted-ids", "date": date.today().isoformat(), "locale": "en_US",
              "powerpoint": plistlib.loads(ids.APP.read_bytes()).get("CFBundleShortVersionString"),
              "given": ids.shapes_of(deck("shape")), "added": {}}
    only = sys.argv[1:] or list(ADDED)
    picture = None
    try:
        with oracle.session() as session:
            picture = oracle.ORACLE_DIR / "inserted-ids-probe.png"  # (a folder its sandbox may read)
            picture.write_bytes(png())
            session.launch("en_US", "en-US")
            for kind in only:
                given = deck(kind)
                done = session.run_script(SCRIPT.replace("ADD", ADDED[kind]), given, name="inserted-ids",
                                          tag=kind.replace(" ", "-"), args=[str(picture), "en_US"])
                entry = {"outcome": done.outcome}
                if not done:
                    entry["detail"] = done.detail
                    if not oracle.running():
                        session.launch("en_US", "en-US")
                elif kind == "slide":
                    entry["given"], entry["slides"] = slides_of(given), slides_of(done.path.read_bytes())
                else:
                    known = [s["name"] for s in result["given"]]
                    entry["shapes"] = [{**s, "creation_id": bool(s["creation_id"])}
                                       for s in ids.shapes_of(done.path.read_bytes()) if s["name"] not in known or kind == "group copied"]
                result["added"][kind] = entry
    finally:
        if picture:
            picture.unlink(missing_ok=True)
    print(json.dumps(result, indent=1))
    if only == list(ADDED):
        (ids.OBSERVATIONS / "inserted-ids.json").write_text(json.dumps(result, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
