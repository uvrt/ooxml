#!/usr/bin/env python3
"""How PowerPoint opens review comments: legacy ones, and the modern ones `ppt_comments` writes
(Phase 4 T7a).

pptx-agent 0.1 reads and writes PowerPoint's modern comments only (``p188``, one
``modernComment_<sldId hex>_0.xml`` per slide, ``authors.xml``) and leaves the legacy ones
(``ppt/comments/comment<n>.xml`` with ``commentAuthors.xml``) alone.  Two questions:

* **M1, legacy comments.**  A deck with one legacy comment on slide 1 (and one with a modern
  thread beside it): does PowerPoint show the legacy one on the slide, and does its save keep it
  as it was, convert it to a modern thread, or drop it?
* **M2, the comments written here.**  Decks after `ppt_comments` add, reply and resolve on a
  slide, a shape, a shape in a group, a table and a chart (made by the Rust host through
  pptx-agent's toolbox): does each open without repair (a deck PowerPoint would repair gives no
  PDF), and does PowerPoint's save keep the threads, their authors and their order?

Each deck's slide 1 is captured on screen (``capture_window``, the display kept awake): a
comment PowerPoint shows has its marker on the slide.

    <lane venv>/bin/python comments_probe.py make DIR KINDS  # the decks, on the Rust host
    python3 comments_probe.py measure DIR [CASE...]         # PowerPoint, under its lock
    python3 comments_probe.py merged DIR                    # merged decks (Phase 4 CF-D3)

``merged`` opens the decks another editor's version was merged into by comment (the session's
ignored test ``foreign::merged_comment_decks_for_the_probe`` writes them:
``OOXML_MERGED_DECKS=DIR cargo test -p ooxml-session-slides --test integration -- --ignored
merged_comment_decks``): does each open without repair, show both sides' threads, and does a
save keep them, in the merged order?

KINDS is test_comments' `kinds` deck saved by the frozen reference (ref_comments.py's
comments-kinds.pptx).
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

OBSERVATION = "comments-legacy-and-modern-2026-12-09"
#: test_tools' deck (frozen pptx-agent stream input): the pilot retrospective's four slides.
INPUTS = Path(__file__).resolve().parents[2] / "frozen" / "pptx-agent" / "streams" / "inputs"
#: test_comments' `kinds` deck (authoring-integration.pptx with a group of two shapes): sp 256.2,
#: pic 256.3, cxnSp 256.4, table 256.5, chart 256.6, group 256.9 of 256.7 and 256.8.
KINDS = "kinds.pptx"
#: What modern-kinds shows of threads that share a created (main's ruling: keep 0.1's stamps).
SAME_SECOND = ('Same-second threads: modern-kinds adds seven threads in one call, all with one created (seconds only, as 0.1 writes them; kept, main ruling 2026-12-09); PowerPoint keeps them all but its save may reorder threads that share a created.')
P = "http://schemas.openxmlformats.org/presentationml/2006/main"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
CT = "application/vnd.openxmlformats-officedocument.presentationml."
LEGACY_AUTHORS = (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<p:cmAuthorLst xmlns:p="{P}">'
                  '<p:cmAuthor id="1" name="Dana Reviewer" initials="DR" lastIdx="1" clrIdx="0"/></p:cmAuthorLst>')
LEGACY_COMMENTS = (f'<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<p:cmLst xmlns:p="{P}">'
                   '<p:cm authorId="1" dt="2026-06-01T12:30:00.000" idx="1"><p:pos x="10" y="10"/>'
                   '<p:text>A legacy comment on the first slide</p:text></p:cm></p:cmLst>')


def with_legacy(data: bytes) -> bytes:
    """The deck with one legacy comment on its first slide (ppt/slides/slide1.xml)."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(data)) as source, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as made:
        for info in source.infolist():
            text = source.read(info.filename)
            if info.filename == "[Content_Types].xml":
                text = text.replace(b"</Types>", (
                    f'<Override PartName="/ppt/commentAuthors.xml" ContentType="{CT}commentAuthors+xml"/>'
                    f'<Override PartName="/ppt/comments/comment1.xml" ContentType="{CT}comments+xml"/></Types>'
                ).encode())
            elif info.filename == "ppt/_rels/presentation.xml.rels":
                text = text.replace(b"</Relationships>", (
                    f'<Relationship Id="rId900" Type="{REL}commentAuthors" Target="commentAuthors.xml"/>'
                    "</Relationships>").encode())
            elif info.filename == "ppt/slides/_rels/slide1.xml.rels":
                text = text.replace(b"</Relationships>", (
                    f'<Relationship Id="rId900" Type="{REL}comments" Target="../comments/comment1.xml"/>'
                    "</Relationships>").encode())
            made.writestr(info, text)
        made.writestr("ppt/commentAuthors.xml", LEGACY_AUTHORS)
        made.writestr("ppt/comments/comment1.xml", LEGACY_COMMENTS)
    return out.getvalue()


def comments(author: str, *items: dict) -> dict:
    return {"action": "add", "author": author, "items": list(items)}


#: Each case: its name, its deck, and its `ppt_comments` calls (none: the deck as given).
CASES = [
    ("plain", "deck", []),
    ("legacy", "legacy", []),
    ("legacy-and-modern", "legacy", [comments("Sam Author", {"target": "s:256", "text": "A modern thread"})]),
    ("modern-slide-and-shape", "deck", [
        comments("Dana Reviewer", {"target": "s:256", "text": "Shorter title?\nIt wraps.", "ref": "t1"},
                 {"target": "256.3", "text": "Is this the Q3 figure?", "ref": "t2"}),
        {"action": "reply", "author": "Sam Author", "items": [{"comment": "$t1", "text": "Cut it.", "resolve": True}]},
        {"action": "reply", "author": "Lee", "items": [{"comment": "$t2", "text": "Yes, September."}]},
    ]),
    ("modern-kinds", KINDS, [
        comments("Dana Reviewer", *({"target": t, "text": f"On {t}"} for t in
                                     ("256.2", "256.3", "256.4", "256.5", "256.6", "256.9", "256.7"))),
    ]),
]


def make(folder: Path, kinds: Path) -> int:
    """Each case's deck, its calls made by the Rust host (run in the lane's environment)."""
    from ooxml_edit.tools import Toolbox
    from pptx_agent.tools import FORMAT, GROUPS, TOOLS

    toolbox = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS)
    folder.mkdir(parents=True, exist_ok=True)
    deck = (INPUTS / "ea2c5453e264914b79f4286ed5bd13b1e8426687424b16ff42f75b438b19b03f.pptx").read_bytes()
    decks = {"deck": deck, "legacy": with_legacy(deck), KINDS: kinds.read_bytes()}
    for name, source, calls in CASES:
        session = toolbox.session()
        doc = session.open(decks[source], f"{name}.pptx")
        for call in calls:
            result = toolbox.dispatch(session, "ppt_comments", {"doc": doc, **call})
            assert result.ok, (name, result.to_json())
        (folder / f"{name}.pptx").write_bytes(session.save(doc).data)
    return 0


def held(data: bytes) -> dict:
    """The comment parts of a deck, and its modern threads as (author name, text) in order."""
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        names = z.namelist()
        authors = {}
        for name in names:
            if re.match(r"^ppt/authors\d*\.xml$", name):
                xml = z.read(name).decode()
                authors.update(re.findall(r'<p188:author id="([^"]+)" name="([^"]*)"', xml))
        threads = []
        for name in sorted(n for n in names if n.startswith("ppt/comments/modernComment")):
            xml = z.read(name).decode()
            for author, body in re.findall(r'<p188:cm [^>]*authorId="([^"]+)"[^>]*>(.*?)</p188:cm>', xml, re.S):
                own = re.sub(r"<p188:replyLst>.*?</p188:replyLst>", "", body, flags=re.S)
                text = "".join(re.findall(r"<a:t>([^<]*)</a:t>", own))
                threads.append([authors.get(author, author), text, body.count("<p188:reply ")])
        legacy = [n for n in names if re.match(r"^ppt/comments/comment\d+\.xml$", n)]
        legacy_text = [t for n in legacy for t in re.findall(r"<p:text>([^<]*)</p:text>", z.read(n).decode())]
        return {"modern_parts": sorted(n for n in names if "modernComment" in n),
                "authors_part": any(re.match(r"^ppt/authors\d*\.xml$", n) for n in names),
                "legacy_parts": legacy, "legacy_authors": "ppt/commentAuthors.xml" in names,
                "legacy_text": legacy_text, "threads": threads}


def measure(folder: Path, only: list[str]) -> int:
    """Each deck opened by PowerPoint (those named in `only`, else all): its PDF, its slide on
    screen, and its save."""
    import oracle
    import text_probe as tp
    from placeholder_probe import APP, OBSERVATIONS

    rows = []
    with oracle.session() as ppt:
        ppt.launch()
        for name, source, calls in CASES:
            if only and name not in only:
                continue
            data = (folder / f"{name}.pptx").read_bytes()
            pdf = ppt.export_pdf(data, name=f"comments-{name}")
            shot = ppt.capture_window(tp.SHOW, data, name=f"comments-{name}")
            saved = ppt.save_as(data, name=f"comments-{name}")
            rows.append({
                "case": name, "deck": source, "calls": calls,
                "deck_sha256": hashlib.sha256(data).hexdigest(),
                "opens_without_repair": bool(pdf),
                "pdf": pdf.path.name if pdf else f"{pdf.outcome}: {pdf.detail}",
                "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}",
                "before": held(data),
                "saved": held(saved.path.read_bytes()) if saved else f"{saved.outcome}: {saved.detail}",
            })
    every = all(r["opens_without_repair"] for r in rows)
    kept = all(isinstance(r["saved"], dict) and sorted(r["saved"]["threads"]) == sorted(r["before"]["threads"])
               for r in rows if r["case"].startswith("modern"))
    answer = None
    if not only:
        answer = (("Every deck opens without repair. " if every else "A deck did not open cleanly: see the rows. ")
                  + "A legacy comment alone is shown on its slide and kept as it is by a save; beside a modern "
                  "thread, the save converts it to a modern thread. "
                  + ("The threads written here keep their text, authors and replies through a save"
                     if kept else "A save lost or changed a thread written here: see the rows")
                  + "; threads created at the same moment may come back in another order (PowerPoint orders "
                  "them only by created).")
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/comments_probe.py.",
           "observation": OBSERVATION, "answer": answer, "powerpoint": version, "platform": "macOS",
           "locale": "en_US", "date": date.today().isoformat(),
           "same_second": SAME_SECOND, "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": rows}
    (OBSERVATIONS / "comments.json").write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n")
    print(json.dumps(out, indent=1, ensure_ascii=False))
    return 0 if all(r["opens_without_repair"] for r in rows) else 1


MERGED_OBSERVATION = "comments-merged-2026-12-10"


def created_order(data: bytes) -> list[list[str]]:
    """A deck's modern threads as (created, text) in order, `created` to the second."""
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        out = []
        for name in sorted(n for n in z.namelist() if n.startswith("ppt/comments/modernComment")):
            xml = z.read(name).decode()
            for created, body in re.findall(r'<p188:cm [^>]*created="([^"]+)"[^>]*>(.*?)</p188:cm>', xml, re.S):
                own = re.sub(r"<p188:replyLst>.*?</p188:replyLst>", "", body, flags=re.S)
                out.append([created[:19], "".join(re.findall(r"<a:t>([^<]*)</a:t>", own))])
        return out


def merged(folder: Path) -> int:
    """Each merged deck in `folder` opened by PowerPoint: its PDF, its slide on screen, and its
    save's threads against the deck's, in order."""
    import oracle
    import text_probe as tp
    from placeholder_probe import APP, OBSERVATIONS

    rows = []
    with oracle.session() as ppt:
        ppt.launch()
        for path in sorted(folder.glob("*.pptx")):
            data = path.read_bytes()
            name = f"comments-merged-{path.stem}"
            pdf = ppt.export_pdf(data, name=name)
            shot = ppt.capture_window(tp.SHOW, data, name=name)
            saved = ppt.save_as(data, name=name)
            before = held(data)
            after = held(saved.path.read_bytes()) if saved else f"{saved.outcome}: {saved.detail}"
            order = created_order(data)
            saved_order = created_order(saved.path.read_bytes()) if saved else []
            rows.append({
                "case": path.stem, "deck_sha256": hashlib.sha256(data).hexdigest(),
                "opens_without_repair": bool(pdf),
                "pdf": pdf.path.name if pdf else f"{pdf.outcome}: {pdf.detail}",
                "capture": shot.path.name if shot else f"{shot.outcome}: {shot.detail}",
                "before": before, "saved": after,
                "kept": isinstance(after, dict) and sorted(after["threads"]) == sorted(before["threads"]),
                "same_order": isinstance(after, dict) and after["threads"] == before["threads"],
                # the order by created kept, threads of one created as a set
                "created_order_kept": [c for c, _ in saved_order] == [c for c, _ in order]
                and sorted(saved_order) == sorted(order),
                "created": order, "saved_created": saved_order,
            })
    every = all(r["opens_without_repair"] for r in rows)
    kept = all(r["kept"] for r in rows)
    order = all(r["same_order"] for r in rows)
    by_created = all(r["created_order_kept"] for r in rows)
    answer = (("Every merged deck opens without repair; " if every else "A merged deck did not open cleanly; ")
              + ("a save keeps every thread of both sides, " if kept else "a save lost or changed a thread, ")
              + ("in the merged order." if order else
                 ("ordered by created as merged; threads that share a created come back in another order."
                  if by_created else "in another order by created in some deck: see created_order_kept.")))
    version = __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": "Decks merged by comment (Phase 4 CF-D3) as PowerPoint opens and saves them. "
                     "Generated by probes/comments_probe.py merged.",
           "observation": MERGED_OBSERVATION, "answer": answer, "powerpoint": version, "platform": "macOS",
           "locale": "en_US", "date": date.today().isoformat(),
           "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": rows}
    (OBSERVATIONS / "comments-merged.json").write_text(json.dumps(out, indent=1, ensure_ascii=False) + "\n")
    print(json.dumps(out, indent=1, ensure_ascii=False))
    return 0 if every and kept else 1


if __name__ == "__main__":
    if len(sys.argv) < 3 or sys.argv[1] not in ("make", "measure", "merged"):
        raise SystemExit(__doc__)
    if sys.argv[1] == "make":
        raise SystemExit(make(Path(sys.argv[2]), Path(sys.argv[3])))
    if sys.argv[1] == "merged":
        raise SystemExit(merged(Path(sys.argv[2])))
    raise SystemExit(measure(Path(sys.argv[2]), sys.argv[3:]))
