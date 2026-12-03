#!/usr/bin/env python3
"""Which of Office's cloud fonts are open-licensed, read from the files PowerPoint downloads
(Phase 4 R2, decision missing-face-calibri-2026-12-02: a family PowerPoint has is measured
with its own table, one it has not as Calibri).

Office lists the fonts it can download in its catalog
(``~/Library/Group Containers/UBF8T346G9.Office/FontCache/4/Catalog/ListAll_hier.Json``) and
fetches one on first use into ``FontCache/4/CloudFonts/<family>/``.  The catalog says nothing
of a font's licence; the font file does (``name`` IDs 13 and 14).  So:

1. ``download``: a deck made from the frozen ``sample.pptx`` whose slide 1 holds one small
   text box per catalog name asked for (by default each catalog family's own name), opened
   and exported to PDF by PowerPoint (``oracle.py``, its lock, the deck staged in ~): drawing
   them makes PowerPoint fetch each family's files.
2. ``licences``: each file in the cloud cache, its family, subfamily and licence (``name``
   13 and 14, and 0, where Ubuntu states its licence), classified ``ofl`` (SIL Open Font License), ``ubuntu`` (Ubuntu Font Licence),
   ``apache`` or ``other``; written to observations/cloud-fonts.json.

    python crates/ooxml-oracle/powerpoint/probes/cloud_fonts_probe.py download [NAME ...]
    python crates/ooxml-oracle/powerpoint/probes/cloud_fonts_probe.py licences

Nothing is copied from the cache: the files are read where Office keeps them.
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
from text_probe import APP, OBSERVATIONS, deck, slide  # noqa: E402

CACHE = Path.home() / "Library/Group Containers/UBF8T346G9.Office/FontCache/4"
CATALOG = CACHE / "Catalog/ListAll_hier.Json"
EMU = 12700


def catalog() -> list[dict]:
    return json.loads(CATALOG.read_text(encoding="utf-8-sig"))["Fonts"]


def boxes(names: list[str]) -> str:
    """One 22 x 13 pt text box per name, 32 to a row, its text 'Ag' in that face at 6 pt."""
    out = []
    for k, name in enumerate(names):
        x, y = 4 + (k % 32) * 22, 4 + (k // 32) * 13
        face = quoteattr(name)
        out.append(
            f'<p:sp><p:nvSpPr><p:cNvPr id="{k + 2}" name="f{k}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr><a:xfrm><a:off x="{x * EMU}" y="{y * EMU}"/><a:ext cx="{22 * EMU}" cy="{13 * EMU}"/></a:xfrm>'
            '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>'
            '<p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0"><a:noAutofit/></a:bodyPr>'
            f'<a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="600" dirty="0"><a:latin typeface={face}/>'
            f'<a:cs typeface={face}/></a:rPr><a:t>Ag</a:t></a:r>'
            f'<a:r><a:rPr lang="en-US" sz="600" b="1" dirty="0"><a:latin typeface={face}/></a:rPr><a:t>g</a:t></a:r>'
            '</a:p></p:txBody></p:sp>')
    return "".join(out)


def download(names: list[str]) -> None:
    """Asks for ``names`` (by default each catalog family not yet in the cache)."""
    have = {d.name for d in (CACHE / "CloudFonts").iterdir()} if (CACHE / "CloudFonts").exists() else set()
    names = names or sorted({f["f"] for f in catalog()} - have)
    with oracle.session() as ppt:
        for start in range(0, len(names), 1000):
            part = names[start:start + 1000]
            pdf = ppt.export_pdf(deck(slide(boxes(part))), name=f"cloud-fonts-{start}-{len(part)}",
                                 timeout=900)
            print(f"{len(part)} names from {start}:", pdf.outcome, pdf.detail if not pdf else "")


def licence_kind(text: str) -> str:
    low = text.lower()
    if "open font license" in low or "openfontlicense" in low or "scripts.sil.org/ofl" in low or "ofl" in low.split():
        return "ofl"
    if "ubuntu font licen" in low or "ubuntu.com/legal" in low or "font.ubuntu.com/licence" in low:
        return "ubuntu"
    if "apache license" in low or "apache.org/licenses" in low:
        return "apache"
    return "other"


def licences() -> None:
    from fontTools.ttLib import TTCollection, TTFont

    rows = []
    for path in sorted((CACHE / "CloudFonts").rglob("*")):
        if not path.is_file() or path.suffix.lower() not in (".ttf", ".otf", ".ttc"):
            continue
        fonts = TTCollection(str(path)).fonts if path.suffix.lower() == ".ttc" else [TTFont(str(path), lazy=True)]
        for font in fonts:
            name = font["name"]
            get = lambda i: (name.getDebugName(i) or "").strip()  # noqa: E731
            text = f"{get(0)} {get(13)} {get(14)}"
            rows.append({"folder": path.parent.name, "file": path.name, "family": get(16) or get(1),
                         "subfamily": get(17) or get(2), "full": get(4), "version": get(5),
                         "latin": all(ord(c) in (font.getBestCmap() or {}) for c in "AZaz09 "),
                         "licence": licence_kind(text), "copyright": get(0)[:120], "licence_text": get(13)[:120], "licence_url": get(14)})
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    record = {"_about": "Each file in Office's cloud-font cache (FontCache/4/CloudFonts) after "
                        "cloud_fonts_probe.py download: its family and subfamily (name 16/17, else 1/2), full name, "
                        "version, whether it maps A-Z a-z 0-9 and space (latin), and licence from name 0, 13 and 14, classified ofl, ubuntu, apache or other. Regenerate "
                        "with crates/ooxml-oracle/powerpoint/probes/cloud_fonts_probe.py licences.",
              "powerpoint": version, "date": date.today().isoformat(), "files": rows}
    (OBSERVATIONS / "cloud-fonts.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    counts: dict[str, int] = {}
    for r in rows:
        counts[r["licence"]] = counts.get(r["licence"], 0) + 1
    print(len(rows), "faces", counts)


if __name__ == "__main__":
    command, *rest = sys.argv[1:] or ["licences"]
    download(rest) if command == "download" else licences()
