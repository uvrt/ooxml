#!/usr/bin/env python3
"""Characters that show nothing, in fonts that lack them, and the ways to keep a term on one line
(round 84), in Open Sans, Calibri and Aptos:

* ``characters``: U+2060, 200B, 200D, FEFF, 00AD, 2011 and 2212 (and ``-`` and the en dash, which
  the fonts have) at 40 pt, read from the window at 100 % (two pixels a point). ``room``: three of
  each between two H, in one run with them and in a run of its own: what one adds to the distance
  of the H, em. ``ink``: the marks three of them make, and the size of the first, em (a box, a dash,
  nothing). ``pitch``: how far a line with one stands from the lines above and below it, in all,
  less that of a line without, em. ``face``: the one the PDF export names (``null``: none drawn).
* ``terms``: ``Delivery takes 0–3 months`` at 20 pt, a no-break space before ``months``, in boxes
  from 118 to 226 pt wide, the dash written in seven ways: for each the widths at which PowerPoint's
  object model ends a line inside the term, and the lines at the first of them. Every width holds
  the term on a line of its own. ``looks``: the window with each on one line, kept in the oracle
  folder and looked at by eye.
* ``dots``: ``characters`` of U+FEFF alone, with ``-``, in six more fonts: a dot of Courier New where
  the font lacks it, nothing where it has it.
* ``soft_hyphen``: ``Delivery inter<U+00AD>national`` at 20 pt in boxes as wide as ``Delivery inter``
  and up to 12 pt more: the lines at each width, and where the first line's ink ends, pt.

Seen in the windows (29 December 2026, PowerPoint 16.106): U+2011 is the font's own hyphen, as wide
and as long as ``-`` (``face`` is ``null``: the PDF's text gives ``-`` for it). U+FEFF in Aptos is a
small dot of Courier New. U+200D shows nothing inside a run, but in Open Sans the letter after it is
drawn in Times New Roman; three in a run of their own show the joiner's sign, a stroke with a cross.
A soft hyphen at a line's end is drawn as the hyphen, and the line ends there only where it fits.

Made-up decks from the frozen ``sample.pptx``. The Mac is measured, not Windows. Writes
``observations/no-room.json``.

    python crates/ooxml-oracle/powerpoint/probes/no_room_probe.py
"""

from __future__ import annotations

import json
import sys
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import glyph_fallback_probe as fallback  # noqa: E402
import oracle  # noqa: E402
import symbol_widths_probe as sw  # noqa: E402
import text_probe as tp  # noqa: E402

FACES = ("Open Sans", "Calibri", "Aptos")
CHARACTERS = {"U+2060": "\u2060", "U+200B": "\u200b", "U+200D": "\u200d", "U+FEFF": "\ufeff", "U+00AD": "\u00ad",
              "U+2011": "\u2011", "U+2212": "\u2212", "U+002D": "-", "U+2013": "\u2013"}
SIZE, COUNT = 40, 3
TERM_SIZE = 20
#: The words before the term, what the term starts and ends with.
BEFORE, FIRST, LAST = "Delivery takes ", "0", "3\u00a0months"
WAYS = ("plain", "word joiners", "no-break hyphen", "minus", "zero width no-break spaces", "own run",
        "own run, word joiners")
#: One that holds the term alone, and seven where the sentence without its last words may fit.
WIDTHS = (118, 142, 156, 170, 184, 198, 212, 226)
#: The text of every line of the slide's shapes, and no more: ``tp.DUMP``, which asks each line's
#: bounds and font too, did not end in ten minutes on 217 boxes.
LINES = tp.DUMP[:tp.DUMP.index("        set report to report & \"shape\"")] + '''        set report to report & "shape" & tab & (name of sh) & linefeed
        set tr to text range of text frame of sh
        repeat with k from 1 to count of lines of tr
          set report to report & "line" & tab & (content of line k of tr) & linefeed
        end repeat
      end repeat
''' + tp.DUMP[tp.DUMP.index("      close opened saving no"):]


#: Fonts for ``dots``; the files ``soft_hyphen``'s widths are counted from; what is added to them.
DOTS = ("Arial", "Georgia", "Times New Roman", "Verdana", "Tahoma", "Segoe UI")
HYPHENED = {"Open Sans": HERE.parents[3] / "python/ooxml-fonts/src/ooxml_fonts/files/OpenSans-Regular.ttf",
            "Calibri": oracle.POWERPOINT_APP / "Contents/Resources/DFonts/Calibri.ttf",
            "Arial": Path("/System/Library/Fonts/Supplemental/Arial.ttf")}
HEAD, TAIL, MORE = "Delivery inter", "national", (-1.5, 0.5, 2.5, 4.5, 6, 7, 8.5, 12)


def run(text: str, face: str, colour: str = sw.BLUE, size: int = SIZE) -> str:
    return sw.run(text, size, face, colour)


def term(way: str, face: str) -> str:
    """The sentence, its term written in this way."""
    dash = {"word joiners": "\u2060–\u2060", "no-break hyphen": "\u2011", "minus": "\u2212",
            "zero width no-break spaces": "\ufeff–\ufeff", "own run, word joiners": "\u2060–\u2060"}.get(way, "–")
    words = lambda text: run(text, face, size=TERM_SIZE)  # noqa: E731
    if way.startswith("own run"):
        return words(BEFORE + FIRST) + words(dash) + words(LAST)
    return words(BEFORE + FIRST + dash + LAST)


def rooms(ppt, face: str, characters: dict[str, str] = CHARACTERS) -> dict[str, dict]:
    """``room`` and ``ink``: rows of an H, the characters and an H; red, where a run of their own."""
    rows = {"none": run("HH", face)}
    for name, ch in characters.items():
        rows[f"{name} in"] = run(f"H{ch * COUNT}H", face)
        rows[f"{name} own"] = run("H", face) + run(ch * COUNT, face, sw.RED) + run("H", face)
    screen = sw.shown(ppt, f"no-room-{face.replace(' ', '')}",
                      [sw.box(i, *sw.place(i), row) for i, row in enumerate(rows.values())])
    em = SIZE * screen.scale
    frames = {name: (*sw.place(i), sw.WIDTH - 8, sw.HEIGHT - 2) for i, name in enumerate(rows)}

    def span(name: str) -> float:
        """From the start of the row's ink to its end: the two H and what stands between them."""
        first, last = screen.ends(screen.part(screen.blue, *frames[name]).max(0))
        return (last - first) / em

    out = {}
    for name in characters:
        red = screen.part(screen.red, *frames[f"{name} own"])
        marks = screen.stretches(red.max(0))
        rows_of = screen.ends(red.max(1))
        out[name] = {"room": {"in the run": round((span(f"{name} in") - span("none")) / COUNT, 3),
                              "a run of its own": round((span(f"{name} own") - span("none")) / COUNT, 3)},
                     "ink": {"marks": len(marks), "size": [round((marks[0][1] - marks[0][0]) / em, 3),
                                                           round((rows_of[1] - rows_of[0]) / em, 3)]}
                     if marks else None}
    return out


def pitches(ppt, face: str) -> dict[str, float | None]:
    """``pitch``: three lines, the middle one with the character: from the first's foot to the last's."""
    size, texts = 20, {"none": "HH", **{name: f"H{ch}H" for name, ch in CHARACTERS.items()}}
    boxes = []
    for i, text in enumerate(texts.values()):
        lines = "</a:p><a:p>".join(run(line, face, size=size) for line in ("H", text, "H"))
        boxes.append(sw.box(i, 12 + i % 5 * 150, 20 + i // 5 * 200, lines, 140, 180))
    screen = sw.shown(ppt, f"no-room-pitch-{face.replace(' ', '')}", boxes)
    feet = {}
    for i, name in enumerate(texts):
        ink = screen.part(screen.blue, 12 + i % 5 * 150, 20 + i // 5 * 200, 140, 180)
        lines = screen.stretches(ink.max(1))
        # (a mark apart from its letters is a stretch of its own: not read)
        feet[name] = lines[2][1] - lines[0][1] if len(lines) == 3 else None
    return {name: None if feet[name] is None else round((feet[name] - feet["none"]) / size / screen.scale, 3)
            for name in CHARACTERS}


def faces(ppt, face: str, characters: dict[str, str] = CHARACTERS) -> dict[str, str | None]:
    chars = "".join(characters.values())
    pdf = ppt.export_pdf(sw.slide([sw.box(0, 12, 20, run("H" + "n".join(chars) + "H", face), 700, 60)]),
                         name=f"no-room-{face.replace(' ', '')}")
    if not pdf:
        raise SystemExit(f"{pdf.outcome}: {pdf.detail}")
    return dict(zip(characters, fallback.drawn_with(pdf.path, chars)))


def lines_of(ppt, boxes: list[str], name: str) -> dict[int, list[str]]:
    """Each box's lines, by the object model."""
    done = ppt.run_script(LINES, tp.deck(tp.slide("".join(boxes))), name=name, tag="model", suffix=".txt", timeout=240)
    if not done:
        raise SystemExit(f"{done.outcome}: {done.detail}")
    lines: dict[int, list[str]] = {}
    for row in done.path.read_text().splitlines():
        f = row.split("\t")
        if f[0] == "shape":
            lines[k := int(f[1][1:])] = []
        elif f[0] == "line" and len(f) > 1:
            lines[k].append(f[1].rstrip("\r\v\n"))
    return lines


def terms(ppt, face: str) -> dict[str, dict]:
    """The lines of each way at each width, by the object model; and the window of all on one line."""
    cases = [(way, width) for way in WAYS for width in WIDTHS]
    wrapped = [sw.box(k, 5 + k % 4 * 235, 5 + k % 90 * 5, term(way, face), width, 60).replace(
        'wrap="none"', 'wrap="square"') for k, (way, width) in enumerate(cases)]
    lines = lines_of(ppt, wrapped, f"no-room-terms-{face.replace(' ', '')}")
    out: dict[str, dict] = {way: {"broken_at": [], "lines": None} for way in WAYS}
    for k, (way, width) in enumerate(cases):
        if not lines.get(k):
            raise SystemExit(f"{face}, {way} at {width}: no lines read")
        # the term is whole where one line holds its first digit and its last word
        if any(FIRST in line and "months" in line for line in lines[k]):
            continue
        out[way]["broken_at"].append(width)
        out[way]["lines"] = out[way]["lines"] or lines[k]
    shot = ppt.capture_window(sw.WINDOW, sw.slide([sw.box(i, 12, 14 + i * 40, term(way, face), 500, 36)
                                                   for i, way in enumerate(WAYS)]),
                              name=f"no-room-looks-{face.replace(' ', '')}")
    if not shot:
        raise SystemExit(f"{shot.outcome}: {shot.detail}")
    print(f"look at {shot.path}: {', '.join(WAYS)}, from the top")
    return out


def dots(ppt, face: str) -> dict[str, dict]:
    characters = {name: CHARACTERS[name] for name in ("U+FEFF", "U+002D")}
    room, drawn = rooms(ppt, face, characters), faces(ppt, face, characters)
    return {name: {**room[name], "face": drawn[name]} for name in characters}


def soft_hyphen(ppt) -> dict[str, dict]:
    from fontTools.ttLib import TTFont

    def advance(face: str, text: str) -> float:
        font = TTFont(HYPHENED[face], lazy=True)
        cmap, hmtx = font.getBestCmap(), font["hmtx"]
        return sum(hmtx[cmap[ord(ch)]][0] for ch in text) / font["head"].unitsPerEm * TERM_SIZE

    cases = [(face, more) for face in HYPHENED for more in MORE]
    at = lambda k: (12 + k % 4 * 200, 14 + k // 4 * 84)  # noqa: E731
    boxes = [sw.box(k, *at(k), run(HEAD + "\u00ad" + TAIL, face, size=TERM_SIZE), round(advance(face, HEAD) + more, 2),
                    80).replace('wrap="none"', 'wrap="square"') for k, (face, more) in enumerate(cases)]
    lines = lines_of(ppt, boxes, "soft-hyphen")
    screen = sw.shown(ppt, "soft-hyphen", boxes)
    out: dict[str, dict] = {}
    for k, (face, more) in enumerate(cases):
        ink = screen.ends(screen.part(screen.blue, *at(k), 180, 24).max(0))
        row = out.setdefault(face, {"head": round(advance(face, HEAD), 2), "hyphen": round(advance(face, "-"), 2), "more": {}})
        row["more"][str(more)] = {"lines": lines[k], "first_line_ends": round(ink[1] / screen.scale, 2)}
    return out


def main() -> int:
    characters, kept = {}, {}
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        for face in FACES:
            found, pitch, drawn = rooms(ppt, face), pitches(ppt, face), faces(ppt, face)
            characters[face] = {name: {**found[name], "pitch": pitch[name], "face": drawn[name]} for name in CHARACTERS}
            kept[face] = terms(ppt, face)
        dotted, soft = {face: dots(ppt, face) for face in DOTS}, soft_hyphen(ppt)
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    record = {"_about": " ".join(__doc__.split()) + " Regenerate with the probe.",
              "platform": "PowerPoint for the Mac; Windows PowerPoint is not measured", "powerpoint": version,
              "date": date.today().isoformat(), "characters": characters, "terms": kept,
              "dots": dotted, "soft_hyphen": soft}
    (tp.OBSERVATIONS / "no-room.json").write_text(json.dumps(record, indent=1, ensure_ascii=True) + "\n")
    for face in FACES:
        for name, row in characters[face].items():
            print(face, name, json.dumps(row))
        for way, row in kept[face].items():
            print(face, way, json.dumps(row))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
