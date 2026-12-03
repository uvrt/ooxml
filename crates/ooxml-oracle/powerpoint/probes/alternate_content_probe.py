#!/usr/bin/env python3
"""Which ``mc:AlternateContent`` branch PowerPoint draws, by the namespaces a Choice requires
(Phase 4 R2: take a Choice only when every prefix in its ``Requires`` names a namespace
PowerPoint understands, resolved through the in-scope declarations; else the Fallback).

One slide, made from the frozen ``sample.pptx`` (``text_probe.deck``): per case an
``mc:AlternateContent`` whose Choice holds a text box reading ``C-<case>`` and whose Fallback
holds one reading ``F-<case>``.  PowerPoint opens the deck (``oracle.py``, its lock, the deck
staged in ~) and answers each top-level shape's text (``text_probe.DUMP``); the text says
which branch it took.  Cases:

* one per candidate namespace, its prefix declared on the ``mc:AlternateContent``;
* ``root-p14``: ``p14`` declared on the slide root, not on the element (an ancestor);
* ``two-known`` (``p14 a14``), ``known-unknown`` (``p14 unk``): every prefix must resolve.

A prefix declared nowhere is not a case: PowerPoint does not open such a deck within the
oracle's 150 s (a repair prompt), so the deck is malformed rather than a choice.

Writes ``observations/alternate-content.json``: case -> the namespace(s) and the branch drawn.

    python crates/ooxml-oracle/powerpoint/probes/alternate_content_probe.py
"""

from __future__ import annotations

import json
import sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import text_probe as tp  # noqa: E402

#: Candidate namespaces by prefix: Office's extension namespaces a deck's Requires names,
#: one from each other application, and one nobody knows.
CANDIDATES = {
    "p14": "http://schemas.microsoft.com/office/powerpoint/2010/main",
    "p15": "http://schemas.microsoft.com/office/powerpoint/2012/main",
    "p16": "http://schemas.microsoft.com/office/powerpoint/2015/main",
    "p159": "http://schemas.microsoft.com/office/powerpoint/2015/09/main",
    "p1710": "http://schemas.microsoft.com/office/powerpoint/2017/10/main",
    "p188": "http://schemas.microsoft.com/office/powerpoint/2018/8/main",
    "a14": "http://schemas.microsoft.com/office/drawing/2010/main",
    "a15": "http://schemas.microsoft.com/office/drawing/2012/main",
    "a16": "http://schemas.microsoft.com/office/drawing/2014/main",
    "a1611": "http://schemas.microsoft.com/office/drawing/2016/11/main",
    "asvg": "http://schemas.microsoft.com/office/drawing/2016/SVG/main",
    "c16": "http://schemas.microsoft.com/office/drawing/2014/chart",
    "dgm14": "http://schemas.microsoft.com/office/drawing/2010/diagram",
    "am3d": "http://schemas.microsoft.com/office/drawing/2017/model3d",
    "aink": "http://schemas.microsoft.com/office/drawing/2016/ink",
    "cx": "http://schemas.microsoft.com/office/drawing/2014/chartex",
    "c14": "http://schemas.microsoft.com/office/drawing/2007/8/2/chart",
    "v": "urn:schemas-microsoft-com:vml",
    "o": "urn:schemas-microsoft-com:office:office",
    "wps": "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
    "w14": "http://schemas.microsoft.com/office/word/2010/wordml",
    "x14": "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main",
    "mc": "http://schemas.openxmlformats.org/markup-compatibility/2006",
    "a": "http://schemas.openxmlformats.org/drawingml/2006/main",
    "p": "http://schemas.openxmlformats.org/presentationml/2006/main",
    "unk": "http://example.com/ooxml-probe/unknown",
}
MC = CANDIDATES["mc"]


def box(k: int, text: str) -> str:
    x, y = 20 + (k % 6) * 150, 20 + (k // 6) * 60
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{1000 + k * 2 + (text[0] == "F")}" name="{text}"/><p:cNvSpPr txBox="1"/>'
            f'<p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="{x * 12700}" y="{y * 12700}"/>'
            f'<a:ext cx="{140 * 12700}" cy="{40 * 12700}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>'
            f'</p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1200"/>'
            f'<a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>')


def cases() -> dict[str, tuple[str, dict[str, str]]]:
    """Case -> (Requires, the declarations on the mc:AlternateContent)."""
    out = {f"ns-{prefix}": (prefix, {prefix: uri}) for prefix, uri in CANDIDATES.items()}
    out["root-p14"] = ("p14", {})  # p14 declared on the slide root only
    out["two-known"] = ("p14 a14", {"p14": CANDIDATES["p14"], "a14": CANDIDATES["a14"]})
    out["known-unknown"] = ("p14 unk", {"p14": CANDIDATES["p14"], "unk": CANDIDATES["unk"]})
    return out


def slide_xml() -> str:
    parts = []
    for k, (case, (requires, declared)) in enumerate(cases().items()):
        xmlns = "".join(f' xmlns:{prefix}="{uri}"' for prefix, uri in declared.items() if prefix not in ("a", "p", "mc"))
        parts.append(f'<mc:AlternateContent xmlns:mc="{MC}"{xmlns}><mc:Choice Requires="{requires}">'
                     f'{box(k, "C-" + case)}</mc:Choice><mc:Fallback>{box(k, "F-" + case)}</mc:Fallback>'
                     '</mc:AlternateContent>')
    xml = tp.slide("".join(parts))
    # the ancestor case: p14 declared on the slide root
    return xml.replace("<p:sld ", f'<p:sld xmlns:p14="{CANDIDATES["p14"]}" ', 1)


def main() -> int:
    with oracle.session() as ppt:
        done = ppt.run_script(tp.DUMP, tp.deck(slide_xml()), name="alternate-content", tag="model", suffix=".txt")
    if not done:
        print(done.outcome, done.detail)
        return 1
    drawn = [row.split("\t")[7] for row in done.path.read_text().splitlines()
             if row.startswith("line\t") and len(row.split("\t")) > 7]
    result = {}
    for case, (requires, declared) in cases().items():
        branch = ("choice" if f"C-{case}" in drawn else "fallback" if f"F-{case}" in drawn else "neither")
        result[case] = {"requires": requires, "declared_on_element": declared, "drawn": branch}
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    record = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/alternate_content_probe.py.",
              "powerpoint": version, "date": date.today().isoformat(), "cases": result}
    (tp.OBSERVATIONS / "alternate-content.json").write_text(json.dumps(record, indent=1) + "\n")
    for case, row in result.items():
        print(f"{case:16} {row['requires']:10} {row['drawn']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
