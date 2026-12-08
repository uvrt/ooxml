#!/usr/bin/env python3
"""How PowerPoint lays out hierarchy6, pyramid2 and target1 when a diagram has no cached
drawing (R3c-4c's rows of probe P1).

Made-up decks from powerpoint-smartart.pptx (the pptx-agent fixture): its slide 1 diagram gets
a built-in layout definition and made-up data; the cached drawing and the presentation points
are dropped, so PowerPoint makes both.  Each deck is captured on screen and saved again; the
observation records each saved drawing's shapes (box, rotation, font size, insets, path).

The layout definitions are Office's built-in ones: hierarchy6 from the repository's fixture
smartart-hierarchy6-six-levels.pptx, pyramid2 and target1 from any deck given to ``make`` that
carries them (a layout definition is found by its ``uniqueId``).

Cases:
- ``hier-*``: hierarchy6 (``hierRoot``, ``hierChild``, ``conn``): a lone root; a root with two
  children; three levels; five children side by side; long texts; a tree with two background
  labels (its later top-level nodes);
- ``pyramid-N`` / ``pyramid-N-long``: pyramid2 (a triangle beside a ``lin`` list);
- ``target-N``: target1 (a ``composite`` of aspect ratio 1.25: rings, labels, callout lines),
  in the fixture's frame and, for ``target-3-tall``, a frame taller than wide.

    python3 smartart_hierarchy_probe.py make DIR [DECK ...]   # the decks
    python3 smartart_hierarchy_probe.py measure DIR           # PowerPoint, under its lock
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

from smartart_layout_probe import DECK, EMPTY, NS, compact, deck, gid  # noqa: E402

OBSERVATION = "smartart-layouts-4c-2026-12-08"
OFFICE = "urn:microsoft.com/office/officeart/2005/8/layout/"
HIERARCHY = OFFICE + "hierarchy6"
PYRAMID = OFFICE + "pyramid2#1"
TARGET = OFFICE + "target1"
#: The repository's PowerPoint save carrying hierarchy6's definition.
HIERARCHY_DECK = Path(__file__).resolve().parents[2] / "fixtures" / "smartart" / "smartart-hierarchy6-six-levels.pptx"
SHORT = ["Plan", "Build", "Test", "Ship", "Learn", "Share", "Grow", "Rest"]
LONG = ["Agree the shared plan with every team",
        "Build the first working version for two customers",
        "Test each change on the small office network",
        "Ship the release notes with the update",
        "Learn from the support questions in the first month"]

#: A node: its text and its children.
Node = tuple[str, list["Node"]]


def model(layout: str, tree: list[Node]) -> str:
    """A data model of the top-level nodes ``tree`` (with their children) for ``layout``."""
    points = [f'<dgm:pt modelId="{gid(1)}" type="doc"><dgm:prSet loTypeId="{layout}" loCatId="list" '
              'qsTypeId="urn:microsoft.com/office/officeart/2005/8/quickstyle/simple1" qsCatId="simple" '
              'csTypeId="urn:microsoft.com/office/officeart/2005/8/colors/accent1_2" csCatId="accent1"/>'
              f'<dgm:spPr/>{EMPTY}</dgm:pt>']
    links = []
    counter = iter(range(0x100, 0x10000, 4))

    def add(source: int, order: int, node: Node) -> None:
        i = next(counter)
        text = (f'<dgm:t><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{node[0]}</a:t></a:r></a:p>'
                '</dgm:t>')
        points.append(f'<dgm:pt modelId="{gid(i)}"><dgm:prSet phldrT="[Text]"/><dgm:spPr/>{text}</dgm:pt>')
        points.append(f'<dgm:pt modelId="{gid(i + 1)}" type="parTrans" cxnId="{gid(i + 3)}"><dgm:prSet/><dgm:spPr/>{EMPTY}</dgm:pt>')
        points.append(f'<dgm:pt modelId="{gid(i + 2)}" type="sibTrans" cxnId="{gid(i + 3)}"><dgm:prSet/><dgm:spPr/>{EMPTY}</dgm:pt>')
        links.append(f'<dgm:cxn modelId="{gid(i + 3)}" srcId="{gid(source)}" destId="{gid(i)}" srcOrd="{order}" destOrd="0" '
                     f'parTransId="{gid(i + 1)}" sibTransId="{gid(i + 2)}"/>')
        for k, c in enumerate(node[1]):
            add(i, k, c)

    for k, node in enumerate(tree):
        add(1, k, node)
    return (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<dgm:dataModel {NS}>'
            f'<dgm:ptLst>{"".join(points)}</dgm:ptLst><dgm:cxnLst>{"".join(links)}</dgm:cxnLst>'
            '<dgm:bg/><dgm:whole/></dgm:dataModel>')


def layouts(decks: list[Path]) -> dict[str, str]:
    """The layout definitions the decks carry, by ``uniqueId``."""
    out = {}
    for path in decks:
        with zipfile.ZipFile(path) as z:
            for name in z.namelist():
                if re.fullmatch(r"ppt/diagrams/layout\d+\.xml", name):
                    xml = z.read(name).decode()
                    found = re.search(r'<dgm:layoutDef [^>]*uniqueId="([^"]*)"', xml)
                    if found:
                        out.setdefault(found.group(1), xml)
    return out


def leaves(texts: list[str]) -> list[Node]:
    return [(t, []) for t in texts]


def cases(found: dict[str, str] | None = None) -> list[tuple[str, bytes | None]]:
    """The cases, with their decks where ``found`` has their layouts."""
    found = found or {}

    def make(layout: str, tree: list[Node], frame: tuple[int, int] | None = None) -> bytes | None:
        definition = found.get(layout)
        return deck(model(layout, tree), definition, frame) if definition else None

    out = [("hier-1", make(HIERARCHY, [("Lead", [])])),
           ("hier-2", make(HIERARCHY, [("Lead", leaves(SHORT[:2]))])),
           ("hier-3-levels", make(HIERARCHY, [("Lead", [("Plan", leaves(["Draft", "Review"])), ("Build", [])])])),
           ("hier-5-wide", make(HIERARCHY, [("Lead", leaves(SHORT[:5]))])),
           ("hier-long", make(HIERARCHY, [(LONG[0], [(LONG[1], leaves(LONG[2:4])), (LONG[4], [])])])),
           ("hier-labels", make(HIERARCHY, [("Lead", [("Plan", leaves(["Draft"])), ("Build", [])]),
                                            ("Board", []), ("Teams", []), ("Staff", [])]))]
    out += [(f"pyramid-{n}", make(PYRAMID, leaves(SHORT[:n]))) for n in (1, 3, 5)]
    out.append(("pyramid-4-long", make(PYRAMID, leaves(LONG[:4]))))
    out += [(f"target-{n}", make(TARGET, leaves(SHORT[:n]))) for n in (1, 2, 3, 4, 5)]
    out.append(("target-3-tall", make(TARGET, leaves(SHORT[:3]), frame=(3429000, 5486400))))
    return out


def make_all(folder: Path, decks: list[Path]) -> int:
    folder.mkdir(parents=True, exist_ok=True)
    missing = []
    for name, b in cases(layouts([HIERARCHY_DECK, *decks])):
        if b is None:
            missing.append(name)
        else:
            (folder / f"{name}.pptx").write_bytes(b)
    if missing:
        print("no layout definition for:", ", ".join(missing), file=sys.stderr)
    return 1 if missing else 0


def shapes(saved: bytes) -> list[dict]:
    """The saved drawing's shapes: box, rotation, geometry, text, font sizes, insets, path."""
    with zipfile.ZipFile(io.BytesIO(saved)) as z:
        drawing = z.read("ppt/diagrams/drawing1.xml").decode()
    rows = []
    for sp in re.findall(r"<dsp:sp .*?</dsp:sp>", drawing, re.S):
        box = re.search(r'<a:off x="(-?\d+)" y="(-?\d+)"/><a:ext cx="(\d+)" cy="(\d+)"', sp)
        rot = re.search(r'<a:xfrm rot="(-?\d+)"', sp)
        prst = re.search(r'prst="(\w+)"', sp)
        rows.append({"box": [int(v) for v in box.groups()] if box else None,
                     "rot": int(rot.group(1)) / 60000 if rot else 0,
                     "geom": prst.group(1) if prst else "custom",
                     "text": " | ".join(re.findall(r"<a:t>([^<]*)", sp)),
                     "sz": sorted({int(v) / 100 for v in re.findall(r' sz="(\d+)"', sp)}),
                     "insets": [int(v) for v in re.findall(r'[lt]Ins="(\d+)"', sp)[:2]],
                     "path": [[int(x), int(y)] for x, y in re.findall(r'<a:pt x="(-?\d+)" y="(-?\d+)"/>', sp)]})
    return rows


def measure(folder: Path) -> int:
    import oracle
    import text_probe as tp
    from placeholder_probe import APP, OBSERVATIONS

    rows = []
    with oracle.session() as ppt:
        ppt.launch()
        for name, _ in cases():
            data_ = (folder / f"{name}.pptx").read_bytes()
            shot = ppt.capture_window(tp.SHOW, data_, name=f"p1c-{name}")
            saved = ppt.save_as(data_, name=f"p1c-{name}")
            rows.append({"case": name, "deck_sha256": hashlib.sha256(data_).hexdigest(),
                         "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}",
                         "saved": saved.path.name if saved else f"{saved.outcome}: {saved.detail}",
                         "shapes": shapes(saved.path.read_bytes()) if saved else None})
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/smartart_hierarchy_probe.py.",
           "observation": OBSERVATION,
           "answer": "See the shapes: each case's saved drawing is the reference the interpreter's made drawing "
                     "is held to (oracle diagram-drawing over the saves).",
           "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "deck_sha256": hashlib.sha256(DECK.read_bytes()).hexdigest(),
           "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": rows}
    (OBSERVATIONS / "smartart-layouts-4c.json").write_text(compact(out))
    print(compact(out))
    return 0 if all(r["shapes"] for r in rows) else 1


if __name__ == "__main__":
    if len(sys.argv) < 3 or sys.argv[1] not in ("make", "measure"):
        raise SystemExit(__doc__)
    folder = Path(sys.argv[2])
    raise SystemExit(make_all(folder, [Path(p) for p in sys.argv[3:]]) if sys.argv[1] == "make" else measure(folder))
