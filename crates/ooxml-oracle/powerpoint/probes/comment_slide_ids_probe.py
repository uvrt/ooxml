#!/usr/bin/env python3
"""Which slide id does a modern comment name (``pc:sldMk``'s ``cId``), and what becomes of a
comment that names none (``cId="0"``) on a slide that has one (round 78)?

A modern comment names its slide by ``sldId`` and ``cId``.  ``ppt_comments`` looked for the
slide's ``p14:creationId`` in ``p:sld/p:extLst``, where PowerPoint does not keep it (it is in
``p:cSld/p:extLst``), so it wrote 0 on every deck PowerPoint had saved.  The made-up deck of
``comments_probe``, each slide given a creation id where PowerPoint has it:

- ``converted``: a legacy comment on slides 1 and 2 beside a modern thread on slide 1, which
  PowerPoint's save turns into modern ones (observation comments-legacy-and-modern): the ids and
  the part name it writes itself;
- ``own``, ``zero``, ``other``: slide 1 with a thread on the slide and one on a shape, naming
  the slide's creation id, 0, or an id no slide has.

Each is opened and saved through the oracle's Session (its lock, en_US), slide 1 captured on
screen, and what the save holds read back.

    python3 crates/ooxml-oracle/powerpoint/probes/comment_slide_ids_probe.py

writes crates/ooxml-oracle/powerpoint/observations/comment-slide-ids.json.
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
import text_probe as tp  # noqa: E402
from comments_probe import CT, INPUTS, LEGACY_AUTHORS, LEGACY_COMMENTS, REL  # noqa: E402
from placeholder_probe import APP, OBSERVATIONS  # noqa: E402

DECK = INPUTS / "ea2c5453e264914b79f4286ed5bd13b1e8426687424b16ff42f75b438b19b03f.pptx"
#: The creation id of slide n is OWN + n.
OWN = 3_000_000_000
P188 = "http://schemas.microsoft.com/office/powerpoint/2018/8/main"
PC = "http://schemas.microsoft.com/office/powerpoint/2013/main/command"
AC = "http://schemas.microsoft.com/office/drawing/2013/main/command"
MAIN = "http://schemas.openxmlformats.org/drawingml/2006/main"
MS = "http://schemas.microsoft.com/office/2018/10/relationships/"
AUTHOR = "{38BFB5D0-A38E-5E40-9E9D-076AAFE462A4}"
AUTHORS = (f'<p188:authorLst xmlns:p188="{P188}"><p188:author id="{AUTHOR}" name="Dana Reviewer" initials="DR" '
           'userId="Dana Reviewer" providerId="None"/></p188:authorLst>')


def threads(cid: int) -> str:
    """A thread on slide 256 and one on its shape 3, naming the slide's creation id ``cid``."""
    slide = f'<pc:docMk/><pc:sldMk cId="{cid}" sldId="256"/>'
    anchors = (f'<pc:sldMkLst xmlns:pc="{PC}">{slide}</pc:sldMkLst>',
               f'<ac:deMkLst xmlns:ac="{AC}" xmlns:pc="{PC}">{slide}<ac:spMk id="3" '
               'creationId="{00000000-0000-0000-0000-000000000000}"/></ac:deMkLst>')
    made = "".join(
        f'<p188:cm id="{{5A58269D-C08B-5128-978D-A617F84FDF5{n}}}" authorId="{AUTHOR}" created="2026-12-09T08:43:0{n}Z">'
        f'{anchor}<p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p>'
        '</p188:txBody></p188:cm>'
        for n, (anchor, text) in enumerate(zip(anchors, ("On the slide", "On a shape")), 1))
    return f'<p188:cmLst xmlns:a="{MAIN}" xmlns:p188="{P188}">{made}</p188:cmLst>'


def deck(cid: int, legacy: tuple[int, ...] = ()) -> bytes:
    """The deck with creation ids, slide 1's modern threads naming ``cid``, and a legacy
    comment on the slides ``legacy``."""
    with zipfile.ZipFile(DECK) as z:
        parts = {n: z.read(n).decode() if n.endswith((".xml", ".rels")) else z.read(n) for n in z.namelist()}
    for n in range(1, 5):
        made = (f'<p:extLst><p:ext uri="{{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}}"><p14:creationId '
                f'xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" val="{OWN + n}"/></p:ext></p:extLst>')
        name = f"ppt/slides/slide{n}.xml"
        parts[name] = parts[name].replace("</p:cSld>", made + "</p:cSld>")
    types, related = [], {}
    types.append(('ppt/comments/modernComment_100_0.xml', "application/vnd.ms-powerpoint.comments+xml", threads(cid)))
    types.append(("ppt/authors.xml", "application/vnd.ms-powerpoint.authors+xml", AUTHORS))
    related["ppt/_rels/presentation.xml.rels"] = f'<Relationship Id="rId901" Type="{MS}authors" Target="authors.xml"/>'
    related["ppt/slides/_rels/slide1.xml.rels"] = (
        f'<Relationship Id="rId901" Type="{MS}comments" Target="../comments/modernComment_100_0.xml"/>')
    parts["ppt/slides/slide1.xml"] = parts["ppt/slides/slide1.xml"].replace("</p:sld>", (
        '<p:extLst><p:ext uri="{6950BFC3-D8DA-4A85-94F7-54DA5524770B}"><p188:commentRel '
        f'xmlns:p188="{P188}" r:id="rId901"/></p:ext></p:extLst></p:sld>'))
    if legacy:
        types.append(("ppt/commentAuthors.xml", f"{CT}commentAuthors+xml", LEGACY_AUTHORS))
        related["ppt/_rels/presentation.xml.rels"] += (
            f'<Relationship Id="rId900" Type="{REL}commentAuthors" Target="commentAuthors.xml"/>')
    for n in legacy:
        types.append((f"ppt/comments/comment{n}.xml", f"{CT}comments+xml", LEGACY_COMMENTS))
        rels = f"ppt/slides/_rels/slide{n}.xml.rels"
        related[rels] = related.get(rels, "") + (
            f'<Relationship Id="rId900" Type="{REL}comments" Target="../comments/comment{n}.xml"/>')
    for name, more in related.items():
        parts[name] = parts[name].replace("</Relationships>", more + "</Relationships>")
    declared = "".join(f'<Override PartName="/{name}" ContentType="{kind}"/>' for name, kind, _ in types)
    parts["[Content_Types].xml"] = parts["[Content_Types].xml"].replace("</Types>", declared + "</Types>")
    parts.update((name, body) for name, _, body in types)
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name, body in parts.items():
            z.writestr(zipfile.ZipInfo(name, (2026, 12, 25, 0, 0, 0)), body)
    return out.getvalue()


def held(data: bytes) -> dict:
    """The slides' creation ids, and each modern comments part's threads: the slide named, the
    anchor and the text."""
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        slides, comments = {}, {}
        for name in sorted(z.namelist()):
            if re.match(r"ppt/slides/slide\d+\.xml$", name):
                found = re.search(r'<p14:creationId\b[^>]*\bval="(\d+)"', z.read(name).decode())
                slides[name.rsplit("/", 1)[1]] = found and int(found.group(1))
            elif "modernComment" in name and name.endswith(".xml"):
                comments[name.rsplit("/", 1)[1]] = [
                    {"cId": int(re.search(r'\bcId="(\d+)"', cm).group(1)),
                     "sldId": int(re.search(r'\bsldId="(\d+)"', cm).group(1)),
                     "on": "shape" if "<ac:spMk" in cm else "slide",
                     "text": "".join(re.findall(r"<a:t>([^<]*)</a:t>", cm))}
                    for cm in re.findall(r"<p188:cm .*?</p188:cm>", z.read(name).decode(), re.S)]
        return {"creation_ids": slides, "comments": comments}


CASES = {"converted": deck(OWN + 1, (1, 2)), "own": deck(OWN + 1), "zero": deck(0), "other": deck(77)}


def main() -> int:
    rows = {}
    with oracle.session() as ppt:
        ppt.launch()
        for name, data in CASES.items():
            shot = ppt.capture_window(tp.SHOW, data, name=f"comment-slide-ids-{name}")
            saved = ppt.save_as(data, name=f"comment-slide-ids-{name}")
            rows[name] = {"opens_without_repair": bool(saved),
                          "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}",
                          "given": held(data),
                          "saved": held(saved.path.read_bytes()) if saved else f"{saved.outcome}: {saved.detail}"}
            print(name, json.dumps(rows[name], indent=1), flush=True)
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    (OBSERVATIONS / "comment-slide-ids.json").write_text(json.dumps({
        "_about": "Which slide id a modern comment names, and what PowerPoint does with one that names 0 or another "
                  "(round 78). Generated by probes/comment_slide_ids_probe.py.",
        "observation": "comment-slide-ids-2026-12-25", "powerpoint": version, "platform": "macOS", "locale": "en_US",
        "date": date.today().isoformat(), "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": rows,
    }, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
