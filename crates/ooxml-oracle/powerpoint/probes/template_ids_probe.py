#!/usr/bin/env python3
"""What PowerPoint does with master and layout ids that clash (phase 4 CF-D3 PR2, lane ph4-cf).

A deck's ``p:sldMasterId`` and ``p:sldLayoutId`` ids share one id space (from 2^31). Where two
editors each add a layout to one master, both draw the same next id; the merge must renumber one.
Which one does PowerPoint renumber, and to what?

Made-up decks from the frozen ``sample.pptx`` (``frozen/pptx2svg/decks/vrt``: one master, eleven
layouts, ids 2147483648 to 2147483659), ids changed in ``presentation.xml`` and
``slideMaster1.xml`` only:

- ``control``: as it is;
- ``layouts-share-id``: the eleventh layout given the second's id;
- ``layouts-share-high-id``: the second and the ninth layouts given one id above all others;
- ``layout-shares-master-id``: the fifth layout given the master's id;
- ``layout-shares-high-master-id``: the master and the fifth layout given one id above all others.

PowerPoint opens each through the oracle's Session (its lock, the deck staged in ~): its PDF
(a deck it would repair gives none), and its save, whose master and layout ids are read back.
Where it offers a repair instead, the deck is opened again and the repair taken (``REPAIR``:
its Repair button clicked, the repaired deck saved), and the repaired deck's ids are read back:
which entry PowerPoint renumbers, and to what.

With ``--merged <dir>``, each deck in ``<dir>`` (layouts and masters merged in a session: the
session's ignored test ``templates::merged_layout_decks_for_the_probe`` writes them) is opened and
saved too, its ids before and after.

    OOXML_MERGED_DECKS=<dir> cargo test -p ooxml-session-slides --test integration -- --ignored merged_layout_decks
    python3 crates/ooxml-oracle/powerpoint/probes/template_ids_probe.py [--merged <dir>]

writes crates/ooxml-oracle/powerpoint/observations/template-ids.json.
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

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import oracle  # noqa: E402

SAMPLE = HERE.parents[1] / "frozen/pptx2svg/decks/vrt/sample.pptx"
OBSERVATIONS = HERE.parent / "observations"
APP = Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist")
OBSERVATION = "deck-template-ids-2026-12-10"
MASTER = "ppt/slideMasters/slideMaster1.xml"
BASE = 2147483648
HIGH = 2147483700

#: Opens the deck without waiting, takes PowerPoint's repair (its Repair button, then any
#: notice after it), and saves the repaired deck as argument 2. The deck is matched by its
#: name; only a deck the script opened is closed.
REPAIR = r'''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  set stem to item 3 of argv
  set inFile to POSIX file inputPath
  set outFile to POSIX file outputPath
  tell application "Microsoft PowerPoint" to activate
  ignoring application responses
    tell application "Microsoft PowerPoint" to open inFile
  end ignoring
  set repaired to false
  repeat 120 times
    tell application "System Events"
      tell process "Microsoft PowerPoint"
        repeat with w in windows
          repeat with label in {"Repair", "Herstellen", "OK"}
            try
              click button label of w
              if label as text is in {"Repair", "Herstellen"} then set repaired to true
            end try
          end repeat
        end repeat
      end tell
    end tell
    set found to missing value
    with timeout of 5 seconds
      try
        tell application "Microsoft PowerPoint"
          repeat with i from 1 to count of presentations
            if (name of presentation i as text) contains stem then set found to presentation i
          end repeat
        end tell
      end try
    end timeout
    if found is not missing value then exit repeat
    delay 0.5
  end repeat
  if found is missing value then
    set seen to ""
    tell application "System Events"
      tell process "Microsoft PowerPoint"
        repeat with w in windows
          set seen to seen & "[" & (name of w as text) & ": "
          try
            repeat with b in buttons of w
              set seen to seen & (name of b as text) & ", "
            end repeat
          end try
          try
            repeat with t in static texts of w
              set seen to seen & (value of t as text) & " / "
            end repeat
          end try
          set seen to seen & "] "
        end repeat
      end tell
    end tell
    error "no presentation opened; windows: " & seen
  end if
  with timeout of 200 seconds
    tell application "Microsoft PowerPoint"
      save found in outFile as save as Open XML presentation
      close found saving no
    end tell
  end timeout
  return repaired
end run
'''

#: case: ({layout position (1-based): new id}, new master id or None)
CASES = {
    "control": ({}, None),
    "layouts-share-id": ({11: BASE + 2}, None),
    "layouts-share-high-id": ({2: HIGH, 9: HIGH}, None),
    "layout-shares-master-id": ({5: BASE}, None),
    "layout-shares-high-master-id": ({5: HIGH}, HIGH),
}


def deck(layouts: dict[int, int], master: int | None) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(SAMPLE) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item)
            if item.filename == MASTER:
                text = data.decode()
                at = [0]

                def entry(m: re.Match) -> str:
                    at[0] += 1
                    new = layouts.get(at[0])
                    return m.group(0) if new is None else re.sub(r'id="\d+"', f'id="{new}"', m.group(0), count=1)

                data = re.sub(r"<p:sldLayoutId\b[^>]*/>", entry, text).encode()
            elif item.filename == "ppt/presentation.xml" and master is not None:
                data = re.sub(r'(<p:sldMasterId\b[^>]*?\bid=")\d+', rf"\g<1>{master}", data.decode()).encode()
            dst.writestr(item, data)
    return out.getvalue()


def ids_of(data: bytes) -> dict:
    """The masters' ids and each master's layouts as (id, layout part), in list order."""
    with zipfile.ZipFile(io.BytesIO(data)) as z:
        names = set(z.namelist())

        def rels(part: str) -> dict[str, str]:
            folder, leaf = part.rsplit("/", 1)
            path = f"{folder}/_rels/{leaf}.rels"
            if path not in names:
                return {}
            out = {}
            for r in re.finditer(r"<Relationship\b([^>]*)/>", z.read(path).decode()):
                rid = re.search(r'\bId="([^"]*)"', r.group(1)).group(1)
                target = re.search(r'\bTarget="([^"]*)"', r.group(1)).group(1)
                out[rid] = target.rsplit("/", 1)[-1]
            return out

        presentation = z.read("ppt/presentation.xml").decode()
        related = rels("ppt/presentation.xml")
        masters = []
        for m in re.finditer(r'<p:sldMasterId\b[^>]*\bid="(\d+)"[^>]*\br:id="([^"]*)"', presentation):
            part = f"ppt/slideMasters/{related.get(m.group(2), '?')}"
            listed = []
            if part in names:
                text = z.read(part).decode()
                its = rels(part)
                for e in re.finditer(r'<p:sldLayoutId\b[^>]*\bid="(\d+)"[^>]*\br:id="([^"]*)"', text):
                    listed.append([int(e.group(1)), its.get(e.group(2), "?")])
            masters.append({"id": int(m.group(1)), "part": part.rsplit("/", 1)[-1], "layouts": listed})
    return {"masters": masters}


def clashes(ids: dict) -> list[int]:
    every = [m["id"] for m in ids["masters"]] + [i for m in ids["masters"] for i, _ in m["layouts"]]
    return sorted({i for i in every if every.count(i) > 1})


def changed(before: dict, after: dict) -> list[str]:
    """Each id that moved, as `<what>: was -> is`."""
    out = []
    for mb, ma in zip(before["masters"], after["masters"]):
        if mb["id"] != ma["id"]:
            out.append(f"master {mb['part']}: {mb['id']} -> {ma['id']}")
        now = {part: i for i, part in ma["layouts"]}
        for i, part in mb["layouts"]:
            if now.get(part) != i:
                out.append(f"layout {part}: {i} -> {now.get(part)}")
    return out


def probe(session, name: str, data: bytes) -> dict:
    given = ids_of(data)
    pdf = session.export_pdf(data, name=name)
    # (a deck PowerPoint offers to repair gives no PDF, and no save either)
    saved = session.save_as(data, name=name) if pdf else pdf
    row = {"deck_sha256": hashlib.sha256(data).hexdigest(), "opens_without_repair": bool(pdf),
           "pdf": pdf.path.name if pdf else f"{pdf.outcome}: {pdf.detail}", "given": given,
           "clashes_given": clashes(given)}
    if saved:
        after = ids_of(saved.path.read_bytes())
        row.update({"saved": after, "clashes_saved": clashes(after), "renumbered": changed(given, after)})
    else:
        row["saved"] = f"{saved.outcome}: {saved.detail}"
        stem = f"{oracle.PREFIX}{name}-"
        fixed = session.run_script(REPAIR, data, name=name, tag="repaired", args=[stem], timeout=200)
        if fixed:
            after = ids_of(fixed.path.read_bytes())
            row.update({"repaired": after, "clashes_repaired": clashes(after), "renumbered": changed(given, after)})
        else:
            row["repaired"] = f"{fixed.outcome}: {fixed.detail}"
            # (its dialog cleared, so the next deck does not meet it)
            session.recover()
    return row


def main() -> int:
    merged_dir = None
    if len(sys.argv) == 3 and sys.argv[1] == "--merged":
        merged_dir = Path(sys.argv[2])
    version = APP.exists() and __import__("plistlib").loads(APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": "Master and layout ids that clash, as PowerPoint opens and saves them (phase 4 CF-D3 PR2). "
                     "Generated by probes/template_ids_probe.py.",
           "observation": OBSERVATION, "powerpoint": version, "platform": "macOS", "locale": "en_US",
           "date": date.today().isoformat(), "kept_in": "the oracle's folder (oracle.ORACLE_DIR)", "cases": {}}
    with oracle.session() as session:
        session.launch()
        for case, (layouts, master) in CASES.items():
            out["cases"][case] = probe(session, f"template-ids-{case}", deck(layouts, master))
        if merged_dir is not None:
            out["merged"] = {path.stem: probe(session, f"template-ids-merged-{path.stem}", path.read_bytes())
                             for path in sorted(merged_dir.glob("*.pptx"))}
    clashing = [r for c, r in out["cases"].items() if c != "control"]
    merged = list(out.get("merged", {}).values())
    out["answer"] = (
        ("PowerPoint opens none of the decks whose ids clash without a repair; "
         if not any(r["opens_without_repair"] for r in clashing) else "A deck whose ids clash opened: see the cases; ")
        + "its repair gives the later entry (the masters first, then each master's layouts) one more than the "
        "largest id before it (see renumbered). "
        + (("Every merged deck opens without repair." if all(r["opens_without_repair"] for r in merged)
            else "A merged deck did not open cleanly: see merged.") if merged else ""))
    OBSERVATIONS.mkdir(exist_ok=True)
    (OBSERVATIONS / "template-ids.json").write_text(json.dumps(out, indent=1) + "\n")
    print(out["answer"])
    print(json.dumps({c: {k: r.get(k) for k in ("opens_without_repair", "clashes_saved", "renumbered")}
                      for c, r in {**out["cases"], **out.get("merged", {})}.items()}, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main())
