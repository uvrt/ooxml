#!/usr/bin/env python3
"""Which cut PowerPoint measures a family name that carries a weight in (Phase 4 R2b): decks
write ``typeface="Calibri Light"``, ``"Poppins Medium"``, ``"Segoe UI Semibold"`` or
``"DM Sans Bold"``; ``ooxml_fonts::substitutes::peeled`` strips the weight to find a table.

Office's font catalog (``FontCache/4/Catalog/ListAll_hier.Json``) names each cut by its GDI
family (``gn``: "Poppins Light", "Segoe UI Semibold", "Aptos Black") and its full name
(``dn``: "DM Sans Bold"). Per name asked for, one made-up deck line from the frozen
``sample.pptx`` (``text_probe.deck``; ``wrap="none"``, no insets, 28 pt), upright and with
``b="1"``. The names are the weighted ones the BetterOffice decks write and a spread of the
catalog's: installed in PowerPoint (DFonts), downloaded from Office's cloud, a full name that
is no GDI family, and a family nothing has (Inter).

Readings: the object model's line width (``text_probe.DUMP``), the faces PowerPoint's PDF export
names, and, read from the files PowerPoint draws with (DFonts and the cloud cache, where Office
keeps them; nothing is copied), the width of the line in each candidate cut (hmtx advances, no
kerning): ``own`` the cut whose GDI family is the name (its Regular, and for ``b="1"`` its Bold
where it has one), ``full`` the cut whose full name is the name, and ``family`` the peeled
family's Regular and Bold. ``closest`` names the candidate nearest PowerPoint's width.
``oracle.py`` and its lock drive PowerPoint; the decks are staged in ~. Writes
``observations/named-weights.json``.

    python crates/ooxml-oracle/powerpoint/probes/named_weights_probe.py
"""

from __future__ import annotations

import json
import sys
from datetime import date
from pathlib import Path
from xml.sax.saxutils import quoteattr

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import text_probe as tp  # noqa: E402

SIZE = 28
TEXT = "Hamburgefonstiv Pitch 0123"
DFONTS = Path("/Applications/Microsoft PowerPoint.app/Contents/Resources/DFonts")
CLOUD = Path.home() / "Library/Group Containers/UBF8T346G9.Office/FontCache/4/CloudFonts"
#: The names asked for: the weighted names the BetterOffice decks write, then a spread of the
#: catalog's GDI families, full names that are no GDI family, and a family nothing has.
NAMES = [
    "Calibri Light", "Arial Black", "Arial Narrow", "Franklin Gothic Medium", "Segoe UI Light",
    "Segoe UI Semibold", "DengXian Light", "Yu Gothic Light", "Poppins Light", "Poppins Medium",
    "DM Sans Medium", "Roboto Light", "Roboto Black", "Roboto Condensed", "Heebo Black",
    "Source Sans Pro Light", "Lato Light", "Avenir Next LT Pro Light", "DM Mono Medium",
    "Archivo Black", "Arial Rounded MT Bold", "Overpass Medium",
    "Aptos Light", "Aptos SemiBold", "Aptos Black", "Barlow Condensed", "Bahnschrift SemiBold",
    "Segoe UI Black", "Montserrat ExtraBold", "Cambria Math",
    "DM Sans Bold", "Poppins Bold", "Segoe UI Bold", "Arial Bold",
    "Inter SemiBold",
]
PEEL = (" light", " semilight", " semibold", " demibold", " medium", " black", " heavy", " thin",
        " extralight", " extrabold", " ultralight", " bold", " condensed", " narrow")


def faces_index() -> dict:
    """(GDI family, subfamily) and full name -> file and font number, over DFonts and the
    cloud cache, lowercased."""
    from fontTools.ttLib import TTCollection, TTFont

    by_gdi, by_full = {}, {}
    files = [p for folder in (DFONTS, CLOUD) for p in sorted(folder.rglob("*"))
             if p.suffix.lower() in (".ttf", ".otf", ".ttc")]
    for path in files:
        try:
            count = len(TTCollection(path).fonts) if path.suffix.lower() == ".ttc" else 1
        except Exception:  # noqa: BLE001 - a file fontTools cannot read is no candidate
            continue
        for number in range(count):
            try:
                name = TTFont(path, fontNumber=number, lazy=True)["name"]
            except Exception:  # noqa: BLE001
                continue
            family, sub, full = (name.getDebugName(i) or "" for i in (1, 2, 4))
            by_gdi.setdefault((family.lower(), sub.lower()), (path, number))
            by_full.setdefault(full.lower(), (path, number))
    return {"gdi": by_gdi, "full": by_full}


def line_width(where) -> float | None:
    from fontTools.ttLib import TTFont

    if where is None:
        return None
    font = TTFont(where[0], fontNumber=where[1], lazy=True)
    cmap, hmtx, upem = font.getBestCmap(), font["hmtx"].metrics, font["head"].unitsPerEm
    if any(ord(ch) not in cmap for ch in TEXT):
        return None
    return round(sum(hmtx[cmap[ord(ch)]][0] for ch in TEXT) / upem * SIZE, 3)


def peeled(name: str) -> str:
    key = name.lower()
    while True:
        suffix = next((s for s in PEEL if key.endswith(s) and len(key) > len(s)), None)
        if suffix is None:
            return key
        key = key[: -len(suffix)].strip()


def candidates(index: dict, name: str, bold: bool) -> dict:
    gdi, full = index["gdi"], index["full"]
    key, family = name.lower(), peeled(name)
    own = gdi.get((key, "bold")) if bold else None
    own = own or gdi.get((key, "regular"))
    fam = (gdi.get((family, "bold")) if bold else None) or gdi.get((family, "regular"))
    out = {"own": own, "full": full.get(key) if key != family else None, "family": fam if family != key else None}
    return {k: {"file": f"{v[0].parent.name}/{v[0].name}#{v[1]}", "width_pt": line_width(v)}
            for k, v in out.items() if v is not None}


def boxes() -> str:
    out = []
    for i, name in enumerate(NAMES):
        for b in (0, 1):
            face = quoteattr(name)
            run = (f'<a:r><a:rPr lang="en-US" sz="{SIZE * 100}" b="{b}" dirty="0"><a:solidFill>'
                   f'<a:srgbClr val="000000"/></a:solidFill><a:latin typeface={face}/><a:ea typeface={face}/>'
                   f'<a:cs typeface={face}/></a:rPr><a:t>{TEXT}</a:t></a:r>')
            body = '<a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0"><a:noAutofit/></a:bodyPr>'
            k = 2 * i + b
            out.append(tp.box(k + 2, f"n{k}", 10 + 470 * b, 5 + 14 * i, 460, 12, body, f"<a:p>{run}</a:p>"))
    return "".join(out)


def main() -> int:
    data = tp.deck(tp.slide(boxes()))
    with oracle.session() as ppt:
        done = ppt.run_script(tp.DUMP, data, name="named-weights", tag="model", suffix=".txt", timeout=600)
        if not done:
            print(done.outcome, done.detail)
            return 1
        shapes = {s["name"]: s for s in tp.model(done.path.read_text())}
        pdf = ppt.export_pdf(data, name="named-weights")
        fonts = tp.faces(pdf.path.read_bytes()) if pdf else f"{pdf.outcome}: {pdf.detail}"
    index = faces_index()
    cases = {}
    for i, name in enumerate(NAMES):
        for b in (0, 1):
            shape = shapes.get(f"n{2 * i + b}", {})
            width = shape["lines"][0]["width"] if shape.get("lines") else None
            found = candidates(index, name, bool(b))
            known = [k for k in found if found[k]["width_pt"] is not None]
            closest = min(known, key=lambda k: abs(found[k]["width_pt"] - width), default=None) if width else None
            key = f"{name}/{'bold' if b else 'regular'}"
            cases[key] = {"powerpoint_pt": width, "candidates": found, "closest": closest}
            print(f"{key:34} PP {width}  " + "  ".join(f"{k} {v['width_pt']}" for k, v in found.items())
                  + f"  -> {closest}")
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    record = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/named_weights_probe.py.",
              "decision": "named-weights-2026-12-03",
              "answer": "A weight's or width's GDI family (Calibri Light, Poppins Medium, Segoe UI Semibold, Arial "
                        "Narrow) is drawn in that cut; a full name that is no GDI family (DM Sans Bold, Arial Bold) "
                        "in the family's upright, or with b=1 its Bold; a family PowerPoint lacks (Inter SemiBold, "
                        "Archivo Black) in Calibri.",
              "powerpoint": version, "date": date.today().isoformat(), "size_pt": SIZE, "text": TEXT,
              "pdf_faces": fonts, "cases": cases}
    (tp.OBSERVATIONS / "named-weights.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
