#!/usr/bin/env python3
"""Does PowerPoint open a deck with redline copies without a repair, and keep them (round 68, PR2a, PR2b)?

A redline copy is a hidden slide (``show="0"``) at the end of the deck carrying the slide tag
``UVRT_REDLINE`` (``p:cSld/p:custDataLst/p:tags``, a tags part of its own), with a slide id from
the top of the id space down (2147483647, 2147483646, ...) and, where the deck has sections, a
section of its own named ``Redline``. Made-up decks: ooxml-slides' ignored test
``redline::tests::redline_decks_for_the_probe`` writes them from test_golden's
pilot-retrospective deck -- the third slide removed, a copy of the second (new) and of the removed
third slide (from the base):

- ``copies``: the deck as it is (no sections);
- ``copies-sections``: the deck with two sections;
- ``changed-table`` (PR2b): a made-up 3 x 3 table deck whose table lost its second row and column,
  gained a row and had a cell changed, with the changed slide's copy: the removed row and column
  put back struck (``a:tr``/``a:gridCol`` inserted, red ``sngStrike`` runs), the rest marked.

PowerPoint opens and saves each through the oracle's Session (its lock, en_US); a deck it would
repair gives no save (``rejected``), which is recorded, and no deck after it is tried. Each saved
deck's slides are read back: id, ``show``, their ``UVRT_REDLINE`` tag, their tables' rows and
columns and struck runs; and its sections.

    OOXML_REDLINE_DECKS=<dir> cargo test -p ooxml-slides --lib -- --ignored redline_decks_for_the_probe
    python3 crates/ooxml-oracle/powerpoint/probes/redline_copies_probe.py <dir>

writes crates/ooxml-oracle/powerpoint/observations/redline-copies.json.
"""

from __future__ import annotations

import hashlib
import io
import json
import posixpath
import re
import sys
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import oracle  # noqa: E402

OBSERVATIONS = HERE.parent / "observations"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")
OBSERVATION = "redline-copies-2026-12-17"
CASES = ("copies", "copies-sections", "changed-table")
TAG = "UVRT_REDLINE"


def rels(z: zipfile.ZipFile, part: str) -> dict[str, str]:
    """``part``'s relationships: id -> target part."""
    folder, name = posixpath.split(part)
    path = posixpath.join(folder, "_rels", name + ".rels")
    if path not in z.namelist():
        return {}
    out = {}
    for rel in re.finditer(r"<Relationship\b[^>]*>", z.read(path).decode()):
        rid = re.search(r'\bId="([^"]+)"', rel.group(0))
        target = re.search(r'\bTarget="([^"]+)"', rel.group(0))
        if rid and target and 'TargetMode="External"' not in rel.group(0):
            out[rid.group(1)] = posixpath.normpath(posixpath.join(folder, target.group(1)))
    return out


def unescaped(text: str) -> str:
    for entity, char in (("&quot;", '"'), ("&apos;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")):
        text = text.replace(entity, char)
    return text


def deck_of(data: bytes) -> dict:
    """The deck's slides in order (id, hidden, its UVRT_REDLINE tag) and its sections."""
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        presentation = z.read("ppt/presentation.xml").decode()
        targets = rels(z, "ppt/presentation.xml")
        slides = []
        for entry in re.finditer(r"<p:sldId\b[^>]*/>", presentation):
            sid = int(re.search(r'\bid="(\d+)"', entry.group(0)).group(1))
            part = targets[re.search(r'\br:id="([^"]+)"', entry.group(0)).group(1)]
            xml = z.read(part).decode()
            root = re.search(r"<p:sld\b[^>]*>", xml).group(0)
            show = re.search(r'\bshow="([^"]*)"', root)
            tag = None
            common = re.search(r"</p:spTree>(.*?)</p:cSld>", xml, re.S)
            holder = common and re.search(r'<p:custDataLst>.*?<p:tags r:id="([^"]+)"', common.group(1), re.S)
            if holder:
                tags = z.read(rels(z, part)[holder.group(1)]).decode()
                found = re.search(rf'<p:tag name="{TAG}" val="([^"]*)"', tags)
                tag = found and unescaped(found.group(1))
            slides.append({"id": sid, "part": part, "show": show and show.group(1), "tag": tag,
                           "rows": len(re.findall(r"<a:tr\b", xml)), "columns": len(re.findall(r"<a:gridCol\b", xml)),
                           "struck": len(re.findall(r'strike="sngStrike"', xml))})
        sections = [{"name": unescaped(s.group(1)), "ids": [int(i) for i in re.findall(r'<p14:sldId id="(\d+)"', s.group(2))]}
                    for s in re.finditer(r'<p14:section name="([^"]*)"[^>]*>(.*?)</p14:section>', presentation, re.S)]
    return {"slides": slides, "sections": sections}


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    decks = Path(sys.argv[1])
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": "Redline copies (hidden, tagged slides at the end) as PowerPoint opens and saves them "
                     "(round 68 PR2a, PR2b). Generated by probes/redline_copies_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": {}}
    with oracle.session() as session:
        session.launch()
        for case in CASES:
            data = (decks / f"{case}.pptx").read_bytes()
            saved = session.save_as(data, name=f"redline-{case}")
            row = {"deck_sha256": hashlib.sha256(data).hexdigest(), "given": deck_of(data),
                   "opens_without_repair": bool(saved)}
            if saved:
                row["saved"] = deck_of(saved.path.read_bytes())
            else:
                row["saved"] = f"{saved.outcome}: {saved.detail}"
            out["cases"][case] = row
            if not saved:
                break
    OBSERVATIONS.mkdir(exist_ok=True)
    (OBSERVATIONS / "redline-copies.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps({c: {"opens_without_repair": r["opens_without_repair"],
                          "saved": r["saved"] if isinstance(r["saved"], str) else
                          [(s["id"], s["show"], bool(s["tag"])) for s in r["saved"]["slides"]]}
                      for c, r in out["cases"].items()}, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
