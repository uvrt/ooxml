#!/usr/bin/env python3
"""Whether SmartArt text takes anything from the deck's text styles: the presentation's
``defaultTextStyle`` and the master's ``otherStyle`` (decision ``diagram-text-styles-2026-12-08``,
after R3c-4d measured the size).

Made-up decks from powerpoint-smartart.pptx (the pptx-agent fixture), slide 1's diagram laid out
again by PowerPoint (its cached drawing dropped) in P1's ``wrap`` layout, 60 mm boxes: a node
sized by hand (``custT``, 20 pt) of two paragraphs, and a node not sized by hand. Its runs and
paragraphs state nothing else. Cases:

- ``base``: both text styles empty (as in the fixture);
- ``default``: ``defaultTextStyle`` level 1 with ``lnSpc`` 200 %, ``spcBef`` 30 pt, bold,
  italic, red and Courier New;
- ``other``: the master's ``otherStyle`` level 1 with the same spacing, bold, italic, green and
  Georgia.

PowerPoint's PDF of each gives every text show on the slide's page: its face (``/BaseFont``),
fill colour, size and origin; a window capture is kept as the screen's answer.

    python3 diagram_text_styles_probe.py DIR
"""

from __future__ import annotations

import hashlib
import io
import re
import sys
import zipfile
import zlib
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
sys.path.insert(0, str(Path(__file__).resolve().parent))

from smartart_layout_probe import DECK, compact, wrap_layout  # noqa: E402
from smartart_sized_probe import WRAP, deck, model  # noqa: E402

OBSERVATION = "diagram-text-styles-2026-12-08"
LEVEL = ('<a:lvl1pPr><a:lnSpc><a:spcPct val="200000"/></a:lnSpc><a:spcBef><a:spcPts val="3000"/></a:spcBef>'
         '<a:defRPr b="1" i="1"><a:solidFill><a:srgbClr val="{colour}"/></a:solidFill>'
         '<a:latin typeface="{face}"/></a:defRPr></a:lvl1pPr>')


def styled(data: bytes, where: str) -> bytes:
    """``data`` with ``where``'s text style (``default`` or ``other``) given level 1."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as zin, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for name in zin.namelist():
            b = zin.read(name)
            if name == "ppt/presentation.xml" and where == "default":
                b = b.replace(b'<a:defPPr><a:defRPr lang="en-US"/></a:defPPr>',
                              b'<a:defPPr><a:defRPr lang="en-US"/></a:defPPr>'
                              + LEVEL.format(colour="FF0000", face="Courier New").encode())
            elif name == "ppt/slideMasters/slideMaster1.xml" and where == "other":
                b = b.replace(b"<p:otherStyle/>",
                              f"<p:otherStyle>{LEVEL.format(colour='00B050', face='Georgia')}</p:otherStyle>".encode())
            z.writestr(zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0)), b, zipfile.ZIP_DEFLATED)
    return out.getvalue()


def cases() -> list[tuple[str, bytes]]:
    nodes = [([[("First", 20)], [("Second", 20)]], True, []), ([[("Plan ahead", None)]], False, [])]
    base = deck(1, model(WRAP, nodes), wrap_layout(60.0), (7315200, 5486400))
    return [("base", base), ("default", styled(base, "default")), ("other", styled(base, "other"))]


def objects(pdf: bytes) -> dict[int, bytes]:
    return {int(m.group(1)): m.group(2) for m in re.finditer(rb"(\d+) 0 obj(.*?)endobj", pdf, re.S)}


def stream(body: bytes) -> str:
    m = re.search(rb"stream\r?\n(.*?)\r?\nendstream", body, re.S)
    if not m:
        return ""
    try:
        return zlib.decompress(m.group(1)).decode("latin-1")
    except zlib.error:
        return m.group(1).decode("latin-1")


def page_shows(pdf: bytes, page: int, height: float = 540.0) -> list[dict]:
    """Page ``page``'s (from 1) text shows: face, fill colour, size and origin (points, top left)."""
    objs = objects(pdf)
    pages = [n for n, b in sorted(objs.items()) if re.search(rb"/Type\s*/Page\b", b)]
    kids = re.search(rb"/Kids\s*\[([^\]]*)\]", next((b for b in objs.values() if re.search(rb"/Type\s*/Pages\b", b)), b""))
    if kids:
        pages = [int(k) for k in re.findall(rb"(\d+) 0 R", kids.group(1))]
    body = objs[pages[page - 1]]

    def deref(value: bytes) -> bytes:
        m = re.fullmatch(rb"\s*(\d+) 0 R\s*", value)
        return objs.get(int(m.group(1)), b"") if m else value

    resources = deref(re.search(rb"/Resources\s*(\d+ 0 R|<<.*>>)", body, re.S).group(1))
    fonts_at = re.search(rb"/Font\s*(\d+ 0 R|<<.*?>>)", resources, re.S)
    fonts = {}
    if fonts_at:
        for key, ref in re.findall(rb"/(\S+?)\s+(\d+) 0 R", deref(fonts_at.group(1))):
            base = re.search(rb"/BaseFont\s*/([^\s/<>\[\]]+)", objs.get(int(ref), b""))
            fonts[key.decode()] = base.group(1).split(b"+", 1)[-1].decode() if base else "?"
    contents = re.search(rb"/Contents\s*(\[[^\]]*\]|\d+ 0 R)", body)
    text = "".join(stream(objs.get(int(r), b"")) for r in re.findall(rb"(\d+) 0 R", contents.group(1)))
    found, face, size, colour = [], None, None, None
    matrix, cm = (1.0, 0.0, 0.0, 1.0, 0.0, 0.0), (1.0, 0.0, 0.0, 1.0, 0.0, 0.0)
    for t in re.finditer(r"(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(-?[\d.]+)\s+(cm|Tm)\b"
                         r"|/(\S+)\s+(-?[\d.]+)\s+Tf\b|([\d.]+)\s+([\d.]+)\s+([\d.]+)\s+(rg|sc|scn)\b|(Tj|TJ)\b", text):
        if t.group(7) == "cm":
            cm = tuple(float(t.group(i)) for i in range(1, 7))
        elif t.group(7) == "Tm":
            matrix = tuple(float(t.group(i)) for i in range(1, 7))
        elif t.group(8):
            face, size = fonts.get(t.group(8), t.group(8)), float(t.group(9))
        elif t.group(13):
            colour = "".join(f"{round(float(t.group(i)) * 255):02X}" for i in (10, 11, 12))
        elif t.group(14) and size is not None:
            a, b, c, d, e, f = matrix
            scale = (c * c + d * d) ** 0.5 * (cm[2] ** 2 + cm[3] ** 2) ** 0.5
            found.append({"face": face, "colour": colour, "size": round(size * scale, 2),
                          "x": round(cm[0] * e + cm[2] * f + cm[4], 2), "y": round(height - (cm[1] * e + cm[3] * f + cm[5]), 2)})
    return found


def main(folder: Path) -> int:
    import oracle
    from placeholder_probe import APP, OBSERVATIONS

    import text_probe as tp

    folder.mkdir(parents=True, exist_ok=True)
    rows = []
    with oracle.session() as ppt:
        ppt.launch()
        for name, data_ in cases():
            (folder / f"{name}.pptx").write_bytes(data_)
            pdf = ppt.export_pdf(data_, name=f"dgm-styles-{name}")
            shot = ppt.capture_window(tp.SHOW, data_, name=f"dgm-styles-{name}")
            rows.append({"case": name, "deck_sha256": hashlib.sha256(data_).hexdigest(),
                         "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}",
                         "shows": page_shows(pdf.path.read_bytes(), 1) if pdf else f"{pdf.outcome}: {pdf.detail}"})
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/diagram_text_styles_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "deck_sha256": hashlib.sha256(DECK.read_bytes()).hexdigest(),
           "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": rows}
    (OBSERVATIONS / "diagram-text-styles.json").write_text(compact(out))
    print(compact(out))
    return 0 if all(isinstance(r["shows"], list) for r in rows) else 1


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    raise SystemExit(main(Path(sys.argv[1])))
