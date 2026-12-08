#!/usr/bin/env python3
"""Which size PowerPoint derives a hand-sized SmartArt point's size-driven fields from: the
text box insets (``primFontSz`` margins) and the bullet indent (``marL``) of text marked
``custT``, where its runs differ in size (R3c-4b-4, decision ``custT-sized-fields``).

Made-up decks from powerpoint-smartart.pptx (the pptx-agent fixture), each diagram's cached
drawing and presentation points dropped so PowerPoint lays it out again, then saved; the
observation records each saved shape's insets, indents and run sizes.

Cases:
- ``inset-*`` (slide 1, P1's ``wrap`` layout: margins 0.2 and 0.15 of ``primFontSz``, each
  node its own size): one node per variant: runs 10 then 24 pt in one paragraph, 24 then 10,
  paragraphs of 10 and 24, a first run without ``sz`` before 24, and 18 alone; ``inset-large``
  sizes past the rule's 65 pt (72) and a small one (8); ``inset-unsized-first`` a paragraph
  without ``sz`` before one at 24;
- ``bullet-*`` (slide 2, vList2: the child text bulleted, ``marL`` in 1/16-inch steps): a
  parent whose children are ``custT`` at 28; 12 then 28 in one paragraph; 28 then 12; two
  children at 12 and 28, and at 28 and 12; one at 28 beside one not sized by hand; 12 alone; an empty child
  beside one at 28; one not sized by hand before one at 12.

    python3 smartart_sized_probe.py make DIR      # the decks
    python3 smartart_sized_probe.py measure DIR   # PowerPoint, under its lock
"""

from __future__ import annotations

import hashlib
import io
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.path.insert(0, str(Path(__file__).resolve().parent))

from smartart_layout_probe import DECK, EMPTY, NS, compact, gid, wrap_layout  # noqa: E402

OBSERVATION = "custT-sized-fields-2026-12-08"
WRAP = "urn:local/p1-wrap"
VLIST2 = "urn:microsoft.com/office/officeart/2005/8/layout/vList2"

#: A paragraph: its runs as (text, size in points or None).
Paragraph = list[tuple[str, int | None]]


def body(paragraphs: list[Paragraph]) -> str:
    out = []
    for runs in paragraphs:
        rs = "".join(f'<a:r><a:rPr lang="en-US"{f" sz={chr(34)}{s * 100}{chr(34)}" if s else ""}/><a:t>{t}</a:t></a:r>'
                     for t, s in runs)
        out.append(f"<a:p>{rs}</a:p>" if runs else '<a:p><a:endParaRPr lang="en-US"/></a:p>')
    return f'<dgm:t><a:bodyPr/><a:lstStyle/>{"".join(out)}</dgm:t>'


def model(layout: str, tree: list[tuple[list[Paragraph], bool, list[tuple[list[Paragraph], bool]]]]) -> str:
    """A data model of top-level nodes (paragraphs, ``custT``, children as (paragraphs,
    ``custT``)) for ``layout``."""
    points = [f'<dgm:pt modelId="{gid(1)}" type="doc"><dgm:prSet loTypeId="{layout}" loCatId="list" '
              'qsTypeId="urn:microsoft.com/office/officeart/2005/8/quickstyle/simple1" qsCatId="simple" '
              'csTypeId="urn:microsoft.com/office/officeart/2005/8/colors/accent1_2" csCatId="accent1"/>'
              f'<dgm:spPr/>{EMPTY}</dgm:pt>']
    links = []
    counter = iter(range(0x100, 0x10000, 4))

    def add(source: int, order: int, paragraphs: list[Paragraph], custom: bool) -> int:
        i = next(counter)
        cust = ' custT="1"' if custom else ""
        points.append(f'<dgm:pt modelId="{gid(i)}"><dgm:prSet phldrT="[Text]"{cust}/><dgm:spPr/>{body(paragraphs)}</dgm:pt>')
        points.append(f'<dgm:pt modelId="{gid(i + 1)}" type="parTrans" cxnId="{gid(i + 3)}"><dgm:prSet/><dgm:spPr/>{EMPTY}</dgm:pt>')
        points.append(f'<dgm:pt modelId="{gid(i + 2)}" type="sibTrans" cxnId="{gid(i + 3)}"><dgm:prSet/><dgm:spPr/>{EMPTY}</dgm:pt>')
        links.append(f'<dgm:cxn modelId="{gid(i + 3)}" srcId="{gid(source)}" destId="{gid(i)}" srcOrd="{order}" destOrd="0" '
                     f'parTransId="{gid(i + 1)}" sibTransId="{gid(i + 2)}"/>')
        return i

    for k, (paragraphs, custom, children) in enumerate(tree):
        parent = add(1, k, paragraphs, custom)
        for j, (cp, cc) in enumerate(children):
            add(parent, j, cp, cc)
    return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<dgm:dataModel {NS}>'
            f'<dgm:ptLst>{"".join(points)}</dgm:ptLst><dgm:cxnLst>{"".join(links)}</dgm:cxnLst>'
            '<dgm:bg/><dgm:whole/></dgm:dataModel>')


def deck(slide: int, data: str, layout: str | None = None, frame: tuple[int, int] | None = None) -> bytes:
    """The fixture with slide ``slide``'s diagram given ``data`` (and ``layout``), its cached
    drawing dropped, its frame ``frame`` (EMU)."""
    out = io.BytesIO()
    drawing = f"ppt/diagrams/drawing{slide}.xml"
    with zipfile.ZipFile(DECK) as zin, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name in zin.namelist():
            if name == drawing:
                continue
            b = zin.read(name)
            if name == f"ppt/diagrams/data{slide}.xml":
                b = data.encode()
            elif name == f"ppt/diagrams/layout{slide}.xml" and layout:
                b = layout.encode()
            elif name == f"ppt/slides/_rels/slide{slide}.xml.rels":
                b = re.sub(rb'<Relationship [^>]*diagramDrawing"[^>]*/>', b"", b)
            elif name == "[Content_Types].xml":
                b = re.sub(rf'<Override PartName="/{drawing}"[^>]*/>'.encode(), b"", b)
            elif name == f"ppt/slides/slide{slide}.xml" and frame:
                b = re.sub(rb'(<p:graphicFrame>.*?<a:ext )cx="\d+" cy="\d+"',
                           lambda m: m.group(1) + f'cx="{frame[0]}" cy="{frame[1]}"'.encode(), b, count=1, flags=re.S)
            z.writestr(zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0)), b, zipfile.ZIP_DEFLATED)
    return out.getvalue()


def cases() -> list[tuple[str, int, bytes]]:
    tall = wrap_layout(25.0)
    frame = (7315200, 5486400)
    inset = [
        ("first-small", [[("Plan ", 10), ("ahead", 24)]]),
        ("first-large", [[("Plan ", 24), ("ahead", 10)]]),
        ("paragraphs", [[("Plan", 10)], [("ahead", 24)]]),
        ("first-unsized", [[("Plan ", None), ("ahead", 24)]]),
        ("one-size", [[("Plan ahead", 18)]]),
    ]
    out = [("inset-runs", 1, deck(1, model(WRAP, [(p, True, []) for _, p in inset]), tall, frame))]
    out.append(("inset-large", 1, deck(1, model(WRAP, [([[("Go", 72)]], True, []), ([[("Plan ahead", 8)]], True, [])]),
                                       tall, frame)))
    # A first paragraph whose run states no size before one at 24 pt, in one hand-sized point.
    out.append(("inset-unsized-first", 1, deck(1, model(WRAP, [([[("Plan", None)], [("ahead", 24)]], True, [])]), tall, frame)))
    goals = [[("Goals", None)]]

    def bullets(children: list[tuple[list[Paragraph], bool]]) -> bytes:
        return deck(2, model(VLIST2, [(goals, False, children)]))

    out += [
        ("bullet-28", 2, bullets([([[("Faster edits", 28)]], True), ([[("Fewer prompts", 28)]], True)])),
        ("bullet-first-small", 2, bullets([([[("Faster ", 12), ("edits", 28)]], True)])),
        ("bullet-first-large", 2, bullets([([[("Faster ", 28), ("edits", 12)]], True)])),
        ("bullet-children", 2, bullets([([[("Faster edits", 12)]], True), ([[("Fewer prompts", 28)]], True)])),
        ("bullet-mixed", 2, bullets([([[("Faster edits", 28)]], True), ([[("Fewer prompts", None)]], False)])),
        ("bullet-12", 2, bullets([([[("Faster edits", 12)]], True)])),
        ("bullet-empty", 2, bullets([([[]], False), ([[("Fewer prompts", 28)]], True)])),
        ("bullet-children-down", 2, bullets([([[("Faster edits", 28)]], True), ([[("Fewer prompts", 12)]], True)])),
        ("bullet-late", 2, bullets([([[("Faster edits", None)]], False), ([[("Fewer prompts", 12)]], True)])),
    ]
    return out


def make(folder: Path) -> int:
    folder.mkdir(parents=True, exist_ok=True)
    for name, _, b in cases():
        (folder / f"{name}.pptx").write_bytes(b)
    return 0


def shapes(saved: bytes, slide: int) -> list[dict]:
    """The saved drawing's text shapes: text, run sizes, insets [l, t, r, b] and each
    paragraph's marL."""
    with zipfile.ZipFile(io.BytesIO(saved)) as z:
        rels = z.read(f"ppt/slides/_rels/slide{slide}.xml.rels").decode()
        target = re.search(r'Target="\.\./diagrams/(drawing\d+\.xml)"', rels)
        drawing = z.read(f"ppt/diagrams/{target.group(1)}").decode()
    rows = []
    for sp in re.findall(r"<dsp:sp .*?</dsp:sp>", drawing, re.S):
        if "<dsp:txBody>" not in sp:
            continue
        paragraphs = re.findall(r"<a:p>.*?</a:p>", sp, re.S)
        rows.append({"text": " | ".join("".join(re.findall(r"<a:t>([^<]*)", p)) for p in paragraphs),
                     "sz": [[int(v) / 100 for v in re.findall(r' sz="(\d+)"', p)] for p in paragraphs],
                     "insets": [int(re.search(rf'{k}Ins="(\d+)"', sp).group(1)) if re.search(rf'{k}Ins="', sp) else None
                                for k in "ltrb"],
                     "marL": [int(m.group(1)) if (m := re.search(r'marL="(\d+)"', p)) else None for p in paragraphs]})
    return rows


def answer(rows: list[dict]) -> str:
    """What the rows show, in words."""
    by = {r["case"]: r["shapes"] or [] for r in rows}
    runs = [s["insets"][0] for s in by.get("inset-runs", [])]
    children = by.get("bullet-children", [{}, {}])[-1]
    late = by.get("bullet-late", [{}, {}])[-1]
    empty = by.get("bullet-empty", [{}, {}])[-1]
    first = runs[:3] == [25400, 60960, 25400]
    return ("Insets follow the first paragraph of a custT point, its first run's sz: "
            + ("10 then 24 pt gives 0.2 x 10, 24 then 10 gives 0.2 x 24, paragraphs 10 and 24 give 10; "
               if first else "see inset-runs; ")
            + "a first run without sz leaves the fitted size; text not sized by hand before a custT point is "
            + ("passed over (bullet-late: 0.1 x 12). " if late.get("insets", [0, 0])[1] == 15240 else "see bullet-late. ")
            + "Each bulleted paragraph's marL follows its own first run's size "
            + (f"(bullet-children: {children.get('marL')}). " if children else ". ")
            + "An empty child point keeps its empty paragraph in place "
            + (f"(bullet-empty: {empty.get('text')!r})." if empty else "."))


def measure(folder: Path) -> int:
    import oracle
    from placeholder_probe import APP, OBSERVATIONS

    rows = []
    with oracle.session() as ppt:
        ppt.launch()
        for name, slide, _ in cases():
            data_ = (folder / f"{name}.pptx").read_bytes()
            saved = ppt.save_as(data_, name=f"sized-{name}")
            rows.append({"case": name, "slide": slide, "deck_sha256": hashlib.sha256(data_).hexdigest(),
                         "saved": saved.path.name if saved else f"{saved.outcome}: {saved.detail}",
                         "shapes": shapes(saved.path.read_bytes(), slide) if saved else None})
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/smartart_sized_probe.py.",
           "observation": OBSERVATION, "answer": answer(rows), "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "deck_sha256": hashlib.sha256(DECK.read_bytes()).hexdigest(),
           "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": rows}
    (OBSERVATIONS / "smartart-sized-fields.json").write_text(compact(out))
    print(compact(out))
    return 0 if all(r["shapes"] for r in rows) else 1


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in ("make", "measure"):
        raise SystemExit(__doc__)
    raise SystemExit((make if sys.argv[1] == "make" else measure)(Path(sys.argv[2])))
