#!/usr/bin/env python3
"""How PowerPoint lays SmartArt out from the layout definition when a diagram has no cached
drawing (R3c-4b's probe P1).

Made-up decks from powerpoint-smartart.pptx (the pptx-agent fixture): its slide 1 diagram
keeps its layout definition (``default``, the snake algorithm, or a made-up one) and gets
made-up data; the cached drawing and the presentation points are dropped, so PowerPoint makes
both.  Each deck is captured on screen at 100 % (the display kept awake) and saved again; the
observation records each saved drawing's shapes (box, font size, text box insets).

Cases:
- ``snake-N`` / ``snake-N-long``: ``default`` with N top-level nodes, short and long texts,
  in the fixture's frame (cells per line, the grid's scale, the shared font size);
- ``snake-5-tall``: five nodes in a frame taller than wide (the grid's other shape);
- ``wrap-calibri-H``: a made-up ``tx`` layout of fixed rounded boxes (lProcess2's child
  node, 58.04 mm wide and H mm tall, margins 0.2/0.15 of the size) holding made-up Calibri
  sentences: the size PowerPoint fits a wrapped paragraph at, against the 4b-2a text height;
  ``wrap-calibri-stack-H``: the same boxes H mm tall in a frame 58.18 mm tall, so the stack
  overruns and is scaled back to about 14.54 mm (lProcess2's inner list);
  ``wrap-stated-S``: three sentences whose runs state S pt and a shorter one stating none, the
  boxes' font size shared (``equ``); ``wrap-custom-14``: the same at 14 pt with the three
  points marked ``custT`` (their size set by hand), as lProcess2's child nodes in pptarena-009.

    python3 smartart_layout_probe.py make DIR      # the decks
    python3 smartart_layout_probe.py measure DIR   # PowerPoint, under its lock
"""

from __future__ import annotations

import hashlib
import io
import json
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.path.insert(0, str(Path(__file__).resolve().parent))

OBSERVATION = "smartart-layouts-2026-12-06"
#: The pptx-agent fixture: slide 1 is ``default`` (snake), slide 2 vList2.
DECK = (Path(__file__).resolve().parents[4] / "python" / "pptx-agent" / "tests" / "fixtures"
        / "powerpoint-smartart.pptx")
NS = ('xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" '
      'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" '
      'xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"')
EMPTY = '<dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang="en-US"/></a:p></dgm:t>'
SHORT = ["Plan", "Build", "Test", "Ship", "Learn", "Share", "Grow", "Rest"]
LONG = ["Agree the shared plan with every team before the spring review",
        "Build the first working version and show it to two customers",
        "Test each change on the small office network for one week",
        "Ship the release notes with the update and the help pages",
        "Learn from the support questions in the first month",
        "Share what worked with the other regional offices",
        "Grow the pilot to three more sites over the summer",
        "Rest the old system once every site has moved across"]
#: Made-up Calibri sentences of about 100 characters (lProcess2's long child texts).
SENTENCES = ["Improve access to regional services through partner training on scheduling tools (Pilot ONE)",
             "Introduce office-level practices (shared calendars, guidance on careful booking and reporting)",
             "Set up a process to support new teams joining from partner offices during the transition (TP12)",
             "Work together to agree and carry out effective planning steps (quarterly reviews, etc)"]
#: A made-up sentence that fits larger than 11 pt in the wrap box.
SHORTER = "Support new regional and local groups"
#: The wrap boxes' heights, mm (lProcess2's 14.544, and either side).
HEIGHTS = (14.544, 15.2, 16.0)


def gid(n: int) -> str:
    return "{5A000000-0000-4000-8000-%012X}" % n


def text(paragraphs: list[str], face: str | None = None, size: int | None = None) -> str:
    sz = f' sz="{size * 100}"' if size else ""
    props = f'<a:rPr lang="en-US"{sz}><a:latin typeface="{face}"/></a:rPr>' if face else f'<a:rPr lang="en-US"{sz}/>'
    return ('<dgm:t><a:bodyPr/><a:lstStyle/>'
            + ''.join(f'<a:p><a:r>{props}<a:t>{p}</a:t></a:r></a:p>' for p in paragraphs) + '</dgm:t>')


def data(texts: list[str], layout: str, face: str | None = None, sizes: list[int | None] | None = None,
         custom: bool = False) -> str:
    """A data model of top-level nodes, one per text (its run's size ``sizes``, where one is
    stated, and with ``custom`` its point marked ``custT``, the size set by hand), for the
    layout ``layout``."""
    points = [f'<dgm:pt modelId="{gid(1)}" type="doc"><dgm:prSet loTypeId="{layout}" loCatId="list" '
              'qsTypeId="urn:microsoft.com/office/officeart/2005/8/quickstyle/simple1" qsCatId="simple" '
              'csTypeId="urn:microsoft.com/office/officeart/2005/8/colors/accent1_2" csCatId="accent1"/>'
              f'<dgm:spPr/>{EMPTY}</dgm:pt>']
    links = []
    for k, t in enumerate(texts):
        i = 0x100 + 4 * k
        size = (sizes or [None] * len(texts))[k]
        cust = ' custT="1"' if custom and size else ""
        points.append(f'<dgm:pt modelId="{gid(i)}"><dgm:prSet phldrT="[Text]"{cust}/><dgm:spPr/>{text([t], face, size)}</dgm:pt>')
        points.append(f'<dgm:pt modelId="{gid(i + 1)}" type="parTrans" cxnId="{gid(i + 3)}"><dgm:prSet/><dgm:spPr/>{EMPTY}</dgm:pt>')
        points.append(f'<dgm:pt modelId="{gid(i + 2)}" type="sibTrans" cxnId="{gid(i + 3)}"><dgm:prSet/><dgm:spPr/>{EMPTY}</dgm:pt>')
        links.append(f'<dgm:cxn modelId="{gid(i + 3)}" srcId="{gid(1)}" destId="{gid(i)}" srcOrd="{k}" destOrd="0" '
                     f'parTransId="{gid(i + 1)}" sibTransId="{gid(i + 2)}"/>')
    return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<dgm:dataModel {NS}>'
            f'<dgm:ptLst>{"".join(points)}</dgm:ptLst><dgm:cxnLst>{"".join(links)}</dgm:cxnLst>'
            '<dgm:bg/><dgm:whole/></dgm:dataModel>')


def wrap_layout(height: float, equal: bool = False) -> str:
    """Fixed rounded boxes stacked from the top, ``height`` mm tall: lProcess2's child node."""
    margins = ''.join(f'<dgm:constr type="{m}" refType="primFontSz" fact="{f}"/>'
                      for m, f in (("tMarg", 0.15), ("bMarg", 0.15), ("lMarg", 0.2), ("rMarg", 0.2)))
    return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<dgm:layoutDef {NS} uniqueId="urn:local/p1-wrap">'
            '<dgm:layoutNode name="root"><dgm:alg type="lin"><dgm:param type="linDir" val="fromT"/>'
            '<dgm:param type="vertAlign" val="t"/></dgm:alg><dgm:shape/><dgm:presOf/><dgm:constrLst>'
            f'<dgm:constr type="w" for="ch" forName="t" val="58.043"/><dgm:constr type="h" for="ch" forName="t" val="{height}"/>'
            f'<dgm:constr type="primFontSz" for="ch" forName="t" val="65"{' op="equ"' if equal else ""}/>'
            '</dgm:constrLst><dgm:ruleLst/>'
            '<dgm:forEach name="e" axis="ch" ptType="node"><dgm:layoutNode name="t" styleLbl="node1"><dgm:alg type="tx"/>'
            '<dgm:shape type="roundRect"><dgm:adjLst><dgm:adj idx="1" val="0.1"/></dgm:adjLst></dgm:shape>'
            f'<dgm:presOf axis="desOrSelf" ptType="node"/><dgm:constrLst>{margins}</dgm:constrLst>'
            '<dgm:ruleLst><dgm:rule type="primFontSz" val="5" fact="NaN" max="NaN"/></dgm:ruleLst></dgm:layoutNode>'
            '</dgm:forEach></dgm:layoutNode></dgm:layoutDef>')


def deck(model: str, layout: str | None = None, frame: tuple[int, int] | None = None) -> bytes:
    """The fixture with slide 1's diagram given ``model`` (and ``layout``), its drawing and
    presentation points dropped, its frame ``frame`` (EMU)."""
    out = io.BytesIO()
    with zipfile.ZipFile(DECK) as zin, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name in zin.namelist():
            if name == "ppt/diagrams/drawing1.xml":
                continue
            b = zin.read(name)
            if name == "ppt/diagrams/data1.xml":
                b = model.encode()
            elif name == "ppt/diagrams/layout1.xml" and layout:
                b = layout.encode()
            elif name == "ppt/slides/_rels/slide1.xml.rels":
                b = re.sub(rb'<Relationship [^>]*diagramDrawing"[^>]*/>', b"", b)
            elif name == "[Content_Types].xml":
                b = b.replace(b'<Override PartName="/ppt/diagrams/drawing1.xml"', b'<Override PartName="/ppt/x"')
                b = re.sub(rb'<Override PartName="/ppt/x"[^>]*/>', b"", b)
            elif name == "ppt/slides/slide1.xml" and frame:
                b = re.sub(rb'(<p:graphicFrame>.*?<a:ext )cx="\d+" cy="\d+"',
                           lambda m: m.group(1) + f'cx="{frame[0]}" cy="{frame[1]}"'.encode(), b, count=1, flags=re.S)
            # A fixed time: the same case gives the same bytes (the oracle caches by content).
            z.writestr(zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0)), b, zipfile.ZIP_DEFLATED)
    return out.getvalue()


def cases() -> list[tuple[str, bytes]]:
    snake = "urn:microsoft.com/office/officeart/2005/8/layout/default"
    out = [(f"snake-{n}", deck(data(SHORT[:n], snake))) for n in (1, 2, 3, 5, 8)]
    out += [(f"snake-{n}-long", deck(data(LONG[:n], snake))) for n in (3, 8)]
    out.append(("snake-5-tall", deck(data(SHORT[:5], snake), frame=(3429000, 5486400))))
    out += [(f"wrap-calibri-{h}", deck(data(SENTENCES, "urn:local/p1-wrap", "Calibri"), wrap_layout(h)))
            for h in HEIGHTS]
    # Three runs with a stated size and one without, the sizes shared (lProcess2's childNode).
    out += [(f"wrap-stated-{sz}", deck(data(SENTENCES[:3] + [SHORTER], "urn:local/p1-wrap", "Calibri", [sz] * 3 + [None]),
                                       wrap_layout(HEIGHTS[0], equal=True))) for sz in (11, 14)]
    # The same with the three points' sizes set by hand (custT, as in pptarena-009).
    out.append(("wrap-custom-14", deck(data(SENTENCES[:3] + [SHORTER], "urn:local/p1-wrap", "Calibri", [14] * 3 + [None],
                                            custom=True), wrap_layout(HEIGHTS[0], equal=True))))
    # The same boxes made taller and stacked past the frame: scaled back to about 14.54 mm.
    out += [(f"wrap-calibri-stack-{h}", deck(data(SENTENCES, "urn:local/p1-wrap", "Calibri"), wrap_layout(h),
                                             frame=(7315200, 2094336))) for h in (40, 80)]
    return out


def make(folder: Path) -> int:
    folder.mkdir(parents=True, exist_ok=True)
    for name, b in cases():
        (folder / f"{name}.pptx").write_bytes(b)
    return 0


def shapes(saved: bytes) -> list[dict]:
    """The saved drawing's shapes: box, text, font sizes and insets."""
    with zipfile.ZipFile(io.BytesIO(saved)) as z:
        drawing = z.read("ppt/diagrams/drawing1.xml").decode()
    rows = []
    for sp in re.findall(r"<dsp:sp .*?</dsp:sp>", drawing, re.S):
        box = re.search(r'<a:off x="(-?\d+)" y="(-?\d+)"/><a:ext cx="(\d+)" cy="(\d+)"', sp)
        rows.append({"box": [int(v) for v in box.groups()] if box else None,
                     "text": " | ".join(re.findall(r"<a:t>([^<]*)", sp)),
                     "sz": sorted({int(v) / 100 for v in re.findall(r' sz="(\d+)"', sp)}),
                     "insets": [int(v) for v in re.findall(r'[lt]Ins="(\d+)"', sp)[:2]]})
    return rows


def answer(rows: list[dict]) -> str:
    """What the rows show, in words."""
    by = {r["case"]: [x["sz"] for x in r["shapes"] or []] for r in rows}
    custom = by.get("wrap-custom-14", [])
    stated = by.get("wrap-stated-14", [])
    return ("snake: cells per line give the least-scaled grid (8 nodes: 3 x 3), scaled by whole 4096ths and "
            "centred, a short last line centred; see the shapes. "
            + ("A run's sz without custT gives way to the fitted size. " if stated and all(z == stated[-1] for z in stated)
               else "A run's sz without custT is kept: see wrap-stated-*. ")
            + ("Text marked custT keeps its sz and overruns its box; the shared size is fitted to the other text."
               if custom[:3] == [[14.0]] * 3 else "custT text does not keep its size: see wrap-custom-14."))


def compact(out: dict) -> str:
    """The observation as JSON, one line per case."""
    head = json.dumps({k: v for k, v in out.items() if k != "cases"}, indent=1)[:-2]
    rows = ",\n".join("  " + json.dumps(r, ensure_ascii=False) for r in out["cases"])
    return f'{head},\n "cases": [\n{rows}\n ]\n}}\n'


def measure(folder: Path) -> int:
    import oracle
    import text_probe as tp
    from placeholder_probe import APP, OBSERVATIONS

    rows = []
    with oracle.session() as ppt:
        ppt.launch()
        for name, _ in cases():
            data_ = (folder / f"{name}.pptx").read_bytes()
            shot = ppt.capture_window(tp.SHOW, data_, name=f"p1-{name}")
            saved = ppt.save_as(data_, name=f"p1-{name}")
            rows.append({"case": name, "deck_sha256": hashlib.sha256(data_).hexdigest(),
                         "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}",
                         "saved": saved.path.name if saved else f"{saved.outcome}: {saved.detail}",
                         "shapes": shapes(saved.path.read_bytes()) if saved else None})
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/smartart_layout_probe.py.",
           "observation": OBSERVATION, "answer": answer(rows), "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "deck_sha256": hashlib.sha256(DECK.read_bytes()).hexdigest(),
           "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": rows}
    (OBSERVATIONS / "smartart-layouts.json").write_text(compact(out))
    print(compact(out))
    return 0 if all(r["shapes"] for r in rows) else 1


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("make", "measure"):
        raise SystemExit(__doc__)
    raise SystemExit((make if sys.argv[1] == "make" else measure)(Path(sys.argv[2])))
