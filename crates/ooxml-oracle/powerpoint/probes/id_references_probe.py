#!/usr/bin/env python3
"""What follows a shape PowerPoint renumbers on a save (lane coauth-one-id): the ends of the
connectors glued to it and the animation and build entry that name it by its ``cNvPr@id``.

A made-up slide whose first box has the shape tree's own id, 1, which PowerPoint renumbers
(``shape-ids.json``); a box in a group; two boxes that share the id 7. A connector joins the first
box and the one in the group, another ends at 7; the first box and the one in the group appear on
a click. Each reference is told by the name of the shape it names, before and after. With paths,
those decks (a refresh's) are opened and saved too, and told the same way (printed, not kept).

    python crates/ooxml-oracle/powerpoint/probes/id_references_probe.py [deck.pptx ...]

writes crates/ooxml-oracle/powerpoint/observations/id-references.json.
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
import inserted_ids_probe as inserted  # noqa: E402
import oracle  # noqa: E402
import shape_ids_probe as ids  # noqa: E402

SLIDE = "ppt/slides/slide1.xml"
CONNECTOR = ('<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="%d" name="%s"/><p:cNvCxnSpPr>%s</p:cNvCxnSpPr><p:nvPr/></p:nvCxnSpPr>'
             '<p:spPr><a:xfrm><a:off x="600000" y="600000"/><a:ext cx="900000" cy="900000"/></a:xfrm>'
             '<a:prstGeom prst="line"><a:avLst/></a:prstGeom><a:ln w="9525"/></p:spPr></p:cxnSp>')
#: One click's appearance of the shape ``spid``, its time nodes from ``n`` on.
APPEAR = ('<p:par><p:cTn id="{0}" fill="hold"><p:stCondLst><p:cond delay="indefinite"/></p:stCondLst><p:childTnLst>'
          '<p:par><p:cTn id="{1}" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>'
          '<p:par><p:cTn id="{2}" presetID="1" presetClass="entr" presetSubtype="0" fill="hold" grpId="0" '
          'nodeType="clickEffect"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst><p:set><p:cBhvr>'
          '<p:cTn id="{3}" dur="1" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn>'
          '<p:tgtEl><p:spTgt spid="{4}"/></p:tgtEl><p:attrNameLst><p:attrName>style.visibility</p:attrName>'
          '</p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set></p:childTnLst></p:cTn></p:par>'
          '</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>')


def timing(shapes: list[int]) -> str:
    clicks = "".join(APPEAR.format(*(3 + 4 * k + j for j in range(4)), spid) for k, spid in enumerate(shapes))
    builds = "".join(f'<p:bldP spid="{spid}" grpId="0" animBg="1"/>' for spid in shapes)
    return ('<p:timing><p:tnLst><p:par><p:cTn id="1" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst>'
            '<p:seq concurrent="1" nextAc="seek"><p:cTn id="2" dur="indefinite" nodeType="mainSeq"><p:childTnLst>'
            f'{clicks}</p:childTnLst></p:cTn><p:prevCondLst><p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/>'
            '</p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/>'
            '</p:tgtEl></p:cond></p:nextCondLst></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst>'
            f'<p:bldLst>{builds}</p:bldLst></p:timing>')


def deck() -> bytes:
    glue = '<a:stCxn id="%d" idx="0"/><a:endCxn id="%d" idx="2"/>'
    shapes = (ids.shape("Tree id", 1, None, None, 0) + inserted.GROUP % ids.shape("In group", 5, None, None, 1)
              + ids.shape("Twin 1", 7, None, None, 2) + ids.shape("Twin 2", 7, None, None, 3)
              + CONNECTOR % (10, "To group", glue % (1, 5)) + CONNECTOR % (11, "To twin", glue % (5, 7)))
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(ids.deck())) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item)
            if item.filename == SLIDE:
                data = re.sub(rb"<p:sp>.*</p:sp>", shapes.encode(), data, flags=re.S)
                data = data.replace(b"</p:sld>", timing([1, 5]).encode() + b"</p:sld>")
            dst.writestr(item, data)
    return out.getvalue()


def told(data: bytes) -> dict:
    """The shapes' ids by name, and what each reference names."""
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        xml = z.read(SLIDE).decode()
    shapes = [(s["name"], s["id"]) for s in ids.shapes_of(data)]
    named = lambda i: [name for name, at in shapes if at == int(i)]  # noqa: E731
    glue = {}
    for c in re.findall(r"<p:cxnSp>.*?</p:cxnSp>", xml, re.S):
        ends = re.findall(r'<a:(stCxn|endCxn) id="(\d+)"', c)
        glue[re.search(r'name="([^"]*)"', c).group(1)] = {end: named(i) for end, i in ends}
    return {"shapes": shapes, "glue": glue,
            "animated": [named(i) for i in re.findall(r'<p:spTgt spid="(\d+)"', xml)],
            "built": [named(i) for i in re.findall(r'<p:bldP spid="(\d+)"', xml)]}


def main() -> int:
    result = {"probe": "id-references", "date": date.today().isoformat(), "locale": "en_US",
              "powerpoint": plistlib.loads(ids.APP.read_bytes()).get("CFBundleShortVersionString"),
              "given": told(deck())}
    with oracle.session() as session:
        session.launch("en_US", "en-US")
        done = session.run_script(ids.EDIT, deck(), name="id-references", tag="save", args=["save"])
        result["outcome"] = done.outcome
        result["saved"] = told(done.path.read_bytes()) if done else done.detail
        for path in map(Path, sys.argv[1:]):
            data = path.read_bytes()
            done = session.run_script(ids.EDIT, data, name="id-references", tag=path.stem, args=["save"])
            after = told(done.path.read_bytes()) if done else done.detail
            print(path.name, done.outcome, json.dumps({"given": told(data), "saved": after}, indent=1))
    path = ids.OBSERVATIONS / "id-references.json"
    path.write_text(json.dumps(result, indent=1) + "\n")
    print(path.read_text())
    return 0


if __name__ == "__main__":
    sys.exit(main())
