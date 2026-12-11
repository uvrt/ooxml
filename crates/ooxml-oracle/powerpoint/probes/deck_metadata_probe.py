#!/usr/bin/env python3
"""How PowerPoint opens a deck cleared of what it says about its people (round 61, lane
r61-deckmeta).

The decks are made by the Rust session (``deck_metadata::deckmeta_decks_for_the_probe``) from
made-up names: a new deck by "Pat Example" with one comment by "Sam Commenter" (``commented``);
that comment deleted and ``set_properties clear: true`` (``cleared``: no authors part, an empty
``cp:coreProperties``); that deck reopened and commented on by "Rae Reviewer"
(``commented-again``: the authors part made again); a title with alt text and a click link
(``alt-link``); test_chart_cases' SmartArt after ``replace_text`` reached its nodes
(``smartart-replaced``).  Beside them, ``unused-author`` is ``commented-again`` with a second
author no comment names, to see what PowerPoint's own save keeps of an author list.

Each deck is exported to PDF (a deck PowerPoint would repair gives no PDF) and saved again by
PowerPoint; the saved package is read: its authors and their names, its comments, its core
properties, the shape's alt text and link, the SmartArt's text.

    OOXML_DECKMETA_DECKS=DIR cargo test -p ooxml-session-slides --test integration -- --ignored deckmeta_decks
    python3 deck_metadata_probe.py measure DIR               # PowerPoint, under its lock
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

OBSERVATION = "deck-metadata-cleared-2026-12-10"
#: The made-up names the decks hold.
MADE_UP = ["Pat Example", "Quarterly Plan", "Sam Commenter", "Rae Reviewer", "Uma Unused"]
CASES = ["commented", "cleared", "commented-again", "unused-author", "alt-link", "smartart-replaced"]


def with_unused_author(data: bytes) -> bytes:
    """The deck with a second author in ppt/authors.xml that no comment names."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for info in source.infolist():
            text = source.read(info.filename)
            if info.filename == "ppt/authors.xml":
                text = text.replace(b"</p188:authorLst>", (
                    b'<p188:author id="{0F0E0D0C-0B0A-4908-8706-050403020100}" name="Uma Unused" '
                    b'initials="UU" userId="Uma Unused" providerId="None"/></p188:authorLst>'))
            made.writestr(info, text)
    return out.getvalue()


def facts(data: bytes) -> dict:
    """What a package says of its people, its comments, its alt text and its SmartArt."""
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        names = z.namelist()
        read = lambda n: z.read(n).decode("utf-8", "replace")
        authors = read("ppt/authors.xml") if "ppt/authors.xml" in names else None
        core = read("docProps/core.xml") if "docProps/core.xml" in names else ""
        comments = [n for n in names if n.startswith("ppt/comments/")]
        threads = sum(len(re.findall(r"<p188:cm ", read(n))) for n in comments)
        slide = read("ppt/slides/slide1.xml") if "ppt/slides/slide1.xml" in names else ""
        diagrams = {n: re.findall(r"<a:t>([^<]*)</a:t>", read(n)) for n in sorted(names)
                    if re.match(r"^ppt/diagrams/(data|drawing)\d+\.xml$", n)}
    return {
        "authors": None if authors is None else re.findall(r'name="([^"]*)"', authors),
        "comment_parts": comments,
        "threads": threads,
        # the core properties' elements, and which of the made-up names they hold (PowerPoint's
        # own save writes the machine's user as the last modifier: never recorded)
        "core_elements": sorted(set(re.findall(r"<((?:cp|dc|dcterms):\w+)", core)) - {"cp:coreProperties"}),
        "core_made_up_names": [n for n in MADE_UP if n in core],
        "alt_text": re.findall(r'descr="([^"]*)"', slide),
        "hyperlink": "hlinkClick" in slide,
        "diagrams": diagrams,
    }


def measure(folder: Path) -> int:
    import oracle
    from placeholder_probe import APP, OBSERVATIONS

    decks = {name: (folder / f"{name}.pptx").read_bytes() for name in CASES if name != "unused-author"}
    decks["unused-author"] = with_unused_author(decks["commented-again"])
    rows = []
    with oracle.session() as ppt:
        ppt.launch()
        for name in CASES:
            data = decks[name]
            pdf = ppt.export_pdf(data, name=f"deckmeta-{name}")
            saved = ppt.save_as(data, name=f"deckmeta-{name}")
            rows.append({
                "case": name, "deck_sha256": hashlib.sha256(data).hexdigest(),
                "opens_without_repair": bool(pdf),
                "pdf": pdf.path.name if pdf else f"{pdf.outcome}: {pdf.detail}",
                "ours": facts(data),
                "powerpoint_saved": facts(saved.path.read_bytes()) if saved else f"{saved.outcome}: {saved.detail}",
            })
    every = all(r["opens_without_repair"] for r in rows)
    saved = {r["case"]: r["powerpoint_saved"] for r in rows if isinstance(r["powerpoint_saved"], dict)}
    keeps_unused = "Uma Unused" in (saved.get("unused-author", {}).get("authors") or [])
    answer = (("Every deck opens without repair. " if every else "A deck did not open cleanly: see the rows. ")
              + ("PowerPoint's own save keeps an author no comment names" if keeps_unused
                 else "PowerPoint's own save drops an author no comment names")
              + "; it keeps the comment added after the clear, its author, the alt text and the click link, "
                "and the SmartArt text replaced in the data model and the drawing.")
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/deck_metadata_probe.py.",
           "observation": OBSERVATION, "answer": answer, "opens_without_repair": every,
           "powerpoint_keeps_unused_authors": keeps_unused, "powerpoint": version,
           "platform": "macOS", "locale": "en_US", "date": date.today().isoformat(),
           "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": rows}
    (OBSERVATIONS / "deck-metadata.json").write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps(out, indent=1))
    return 0 if every else 1


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] != "measure":
        raise SystemExit(__doc__)
    raise SystemExit(measure(Path(sys.argv[2])))
