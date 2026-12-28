#!/usr/bin/env python3
"""Where may PowerPoint break a chart's texts, and what do the spaces in them keep: a no-break
space, a narrow one, a figure space, two spaces, spaces at an end, a tab and a line break in the
names of standing, lying and radar charts, a legend, an axis' title and data labels?

Every case (``cases``) is a made-up chart, given as what differs from ``chart_crowded_names_probe``'s
``SPEC`` (its names in Arial 10) and, for the other texts, ``legend_name``, ``axis_title`` and
``label_names``. PowerPoint (en_US) draws them through the oracle Session. Each deck's window at
100 % is captured, the reference; its PDF, which agrees with it, gives the places. The
observation keeps for each case its spec and every line of its texts: ``[degrees read upwards, x,
y, words]``, where the first word's baseline starts, points from the chart's left top, and
``words`` are ``[word, how far along the line it starts]``: a word is what has no gap in it.

    <a python with pypdfium2> crates/ooxml-oracle/powerpoint/probes/chart_name_spaces_probe.py
"""

from __future__ import annotations

import ctypes
import json
import math
import plistlib
import sys
from datetime import date
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import chart_crowded_names_probe as names  # noqa: E402

p = names.p
#: The other probe's own maker of charts (``decks`` puts this one's in its place).
PLAIN = names.chart
NAME = "chart-name-spaces"
#: The characters between two words, by the name they have in a case's.
BETWEEN = {"space": " ", "two": "  ", "three": "   ", "nbsp": "\u00a0", "narrow": "\u202f", "figure": "\u2007",
           "em": "\u2003", "thin": "\u2009", "ideographic": "\u3000", "zero": "\u200b", "tab": "\t", "break": "\n",
           "joiner": "\u2060", "nbsp-space": "\u00a0 ", "space-nbsp": " \u00a0", "hyphen": "-", "nb-hyphen": "\u2011",
           "slash": "/", "dash": "\u2013"}
#: Rarer ones, in fewer cases.
RARE = {"none": "", "en": "\u2002", "third": "\u2004", "sixth": "\u2006", "punctuation": "\u2008", "hair": "\u200a",
        "math": "\u205f", "ogham": "\u1680", "soft": "\u00ad", "em-dash": "\u2014", "question": "?", "comma": ","}
#: Names with a dash, each of two halves that fit a line of the narrow charts and not together.
DASHES = {"digits": "1234567-1234567", "digits-en": "1234567\u20131234567", "digits-em": "123456\u2014123456",
          "letters-digits": "Alphabet-1234567", "digits-letters": "1234567-Alphabet", "letter-digit-en": "Alphabet\u20131234567",
          "minus": "Alphabet -1234567", "double": "Alphabet--Alphabet", "spaced": "Alphabets - Alphabets",
          "spaced-en": "Alphabets \u2013 Alphabets", "paren": "Alphabets (-12345)"}
#: The slide each deck has, points: a window at 100 % shows all of it.
SLIDE = (960, 540)


def cases() -> dict[str, dict]:
    out: dict[str, dict] = {}

    def add(name: str, texts, w: float = 228, h: float = 150, **more) -> None:
        out[name] = {"names": list(texts), "w": w, "h": h, **more}

    for key, gap in BETWEEN.items():
        words = gap.join(("Alpha", "Bravo", "Delta"))
        # room for all of it; for two words of it; for one; and turned
        add(f"fits-{key}", [words, "Cost"], 300, 110)
        add(f"two-{key}", [words, "Cost", "Time"], 228, 110)
        add(f"one-{key}", [words, "Cost", "Time", "Team"], 190, 130)
        add(f"up-{key}", [words, "Cost"], 200, 170, rot=-90)
        add(f"side-{key}", [words, "Cost"], 300, 110, kind="bar")
        add(f"side-two-{key}", [words, "Cost"], 160, 110, kind="bar")
        add(f"side-cut-{key}", [words, "Cost"], 160, 60, kind="bar")
        add(f"up-cut-{key}", [words, "Cost", "Time", "Team"], 200, 110, rot=-90)
        add(f"slant-cut-{key}", [words, "Cost", "Time", "Team"], 200, 110, rot=-45)
        add(f"legend-{key}", "AB", 228, 110, legend="r", legend_name=words + gap + "Gamma" + gap + "Omega")
        add(f"title-{key}", "AB", 130, 130, axis_title=gap.join(("Alpha", "Bravo", "Delta", "Gamma", "Omega", "Sigma")))
        add(f"label-{key}", (gap.join(("Alpha", "Bravo", "Delta", "Gamma")), "Cost"), 228, 150, label_names=True)
        add(f"radar-{key}", (words + gap + "Gamma", "Cost", words + gap + "Gamma", "Time"), 228, 150, kind="radar")
    for key, gap in RARE.items():
        words = gap.join(("Alpha", "Bravo", "Delta"))
        add(f"two-{key}", [words, "Cost", "Time"], 228, 110)
        add(f"one-{key}", [words, "Cost", "Time", "Team"], 190, 130)
        add(f"side-two-{key}", [words, "Cost"], 160, 110, kind="bar")
        add(f"legend-{key}", "AB", 228, 110, legend="r", legend_name=words + gap + "Gamma" + gap + "Omega")
    # spaces at an end: do they count for the middle, for the room and for the plot
    for key in ("space", "three", "nbsp", "narrow", "figure", "tab"):
        gap = BETWEEN[key]
        for where, text in (("after", "Alpha" + gap), ("before", gap + "Alpha")):
            add(f"{where}-{key}", [text, "Cost"], 228, 110)
            add(f"{where}-side-{key}", [text, "Cost"], 228, 110, kind="bar")
            add(f"{where}-up-{key}", [text, "Cost"], 200, 130, rot=-90)
        add(f"only-{key}", [gap, "Cost"], 228, 110)
        # a line broken with three spaces before its last word, and a name's own line ending in them
        add(f"own-{key}", [f"Alpha{gap}\n{gap}Bravo", "Cost"], 228, 130)
        add(f"own-side-{key}", [f"Alpha{gap}\n{gap}Bravo", "Cost"], 228, 130, kind="bar")
    # the width at which a name with a trailing space turns
    word = names.width("Accountability")
    for i, more in enumerate((-1, -0.3, 0.3, 1, 2, 2.5, 3.1, 4)):
        for key in ("none", "space", "nbsp", "narrow"):
            text = "Accountability" + (BETWEEN | RARE)[key]
            add(f"turns-{key}-{i}", [text] * 5, names.wide(5, word + more), 160)
        for key in ("space", "two", "narrow", "zero", "hyphen"):
            add(f"turns-of-{key}-{i}", [f"Accountability{BETWEEN[key]}of"] * 5, names.wide(5, word + more), 160)
    # two spaces where a line of two words just fits with one, and with two
    pair, one = names.width("AlphaBravo"), names.width(" ")
    for i, more in enumerate((-0.4, 0.4, one - 0.4, one + 0.4, 2 * one - 0.4, 2 * one + 0.4, 3 * one + 0.4)):
        for key in ("space", "two", "nbsp"):
            add(f"pair-{key}-{i}", [BETWEEN[key].join(("Alpha", "Bravo"))] * 4, names.wide(4, pair + more), 110)
    # as in the inventory of rules
    add("units", ["10\u00a0000 units", "20\u00a0000 units", "30\u00a0000 units", "40\u00a0000 units"], 170, 130)
    add("colon", ["Groupe\u00a0: total", "Groupe\u00a0: reste", "Autres"], 170, 130)
    # a dash beside a digit, a space or another dash
    for key, text in DASHES.items():
        add(f"dash-side-{key}", [text, "Cost"], 160, 110, kind="bar")
        add(f"dash-up-{key}", [text, "Cost"], 200, 140, rot=-90)
        add(f"dash-legend-{key}", "AB", 190, 110, legend="r", legend_name=text)
    for i in range(6):
        add(f"dash-level-{i}", ["Alpha-Bravo Delta-Gamma", "Cost"], names.wide(2, 58 + 8 * i), 110)
        add(f"dash-years-{i}", ["Fiscal 2019-2020", "Fiscal 2020-2021"], names.wide(2, 46 + 6 * i), 110)
    return out


def chart(case: dict) -> str:
    """The chart part of ``case``."""
    spec = names.SPEC | case
    if spec["kind"] == "radar":
        made = PLAIN({**case, "kind": "line"})
        made = made.replace('<c:lineChart><c:grouping val="standard"/>', '<c:radarChart><c:radarStyle val="marker"/>')
        made = made.replace('<c:marker val="1"/>', "").replace("</c:lineChart>", "</c:radarChart>")
        made = made.replace('<c:smooth val="0"/>', "")
    else:
        made = PLAIN(case)
    if "legend_name" in case:
        made = made.replace("<c:tx><c:v>S</c:v></c:tx>", f"<c:tx><c:v>{case['legend_name']}</c:v></c:tx>")
        made = made.replace("</c:legend>", text_look() + "</c:legend>")
    if "axis_title" in case:
        title = (f'<c:title><c:tx><c:rich><a:bodyPr/><a:p><a:r><a:rPr lang="en-US" sz="1000" b="0"><a:latin typeface="Arial"/>'
                 f'</a:rPr><a:t>{case["axis_title"]}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val="0"/></c:title>')
        if "\n" in title:
            title = title.replace("\n", "&#10;")
        made = made.replace("<c:numFmt", title + "<c:numFmt", 1)
    if case.get("label_names"):
        shown = {"LegendKey": 0, "Val": 0, "CatName": 1, "SerName": 0, "Percent": 0, "BubbleSize": 0}
        labels = f'<c:dLbls>{p.shape(p.NO_LINE)}{text_look()}' + "".join(
            f'<c:show{key} val="{on}"/>' for key, on in shown.items()) + "</c:dLbls>"
        made = made.replace("<c:cat>", labels + "<c:cat>", 1)
        made = made.replace('<c:tickLblPos val="nextTo"/>', '<c:tickLblPos val="none"/>', 1)
    return made


#: More than any space in a name is wide: past it stands another name.
WIDEST_GAP = 12
#: How the PDF says a hyphen that ends a line.
NAMED = {2: "-"}


def text_look() -> str:
    return ('<c:txPr><a:bodyPr/><a:p><a:pPr><a:defRPr sz="1000"><a:latin typeface="Arial"/></a:defRPr></a:pPr>'
            '<a:endParaRPr lang="en-US"/></a:p></c:txPr>')


def lines(sheet, frame: names.Frame) -> list[list]:
    """The lines of text in ``frame`` of a page (see the module's text)."""
    import pypdfium2.raw as raw

    _, x0, y0, w, h = frame
    height, page = sheet.get_height(), sheet.get_textpage()
    x, y, m = ctypes.c_double(), ctypes.c_double(), raw.FS_MATRIX()
    out: list[list] = []
    line = end = None  # the line read, where it starts and the pen after its last character
    for at in range(raw.FPDFText_CountChars(page.raw)):
        char = NAMED.get(raw.FPDFText_GetUnicode(page.raw, at), chr(raw.FPDFText_GetUnicode(page.raw, at)))
        raw.FPDFText_GetCharOrigin(page.raw, at, x, y)
        raw.FPDFText_GetMatrix(page.raw, at, m)
        if math.hypot(m.a, m.b) * raw.FPDFText_GetFontSize(page.raw, at) > 12:  # the slide's own, under the chart
            continue
        px, py = x.value - x0, height - y.value - y0
        if raw.FPDFText_IsGenerated(page.raw, at) == 1 or char.isspace() or not (-3 <= px <= w + 3 and 0 <= py <= h):
            continue
        turn = -round(math.degrees(raw.FPDFText_GetCharAngle(page.raw, at))) % 360
        turn = turn if turn <= 180 else turn - 360
        sin, cos = math.sin(math.radians(turn)), math.cos(math.radians(turn))
        along, across = px * cos - py * sin, px * sin + py * cos
        gap = along - end if line and line[0] == turn and abs(across - line[1]) < 1.5 else None
        if gap is None or not -1.5 < gap < WIDEST_GAP:
            line = (turn, across, along)
            out.append([turn, round(px, 2), round(py, 2), [[char, 0.0]]])
        elif gap < 1:
            out[-1][3][-1][0] += char
        else:
            out[-1][3].append([char, round(along - line[2], 2)])
        end = along + advance(char)
    return sorted(out, key=lambda one: (one[2], one[1]))


def advance(char: str) -> float:
    try:
        return names.width(char)
    except KeyError:
        return names.width("m")


def number(line: list) -> bool:
    return line[0] == 0 and len(line[3]) == 1 and line[3][0][0].isdigit() and len(line[3][0][0]) <= 2


def decks(every: dict[str, dict]) -> list[tuple[list[names.Frame], bytes]]:
    names.chart = chart
    return [(frames, names.deck(every, frames, SLIDE)) for frames in names.pages(every, SLIDE)]


def main() -> int:
    import pypdfium2 as pdfium

    every = cases()
    found: dict[str, dict] = {}
    captures = []
    with p.oracle.session() as ppt:
        ppt.launch()
        for index, (frames, data) in enumerate(decks(every), 1):
            made = ppt.export_pdf(data, name=f"{NAME}-{index}", timeout=400)
            seen = ppt.capture_window(p.SHOW, data, name=f"{NAME}-{index}", args=["1"])
            print(index, made.outcome, made.detail, seen.outcome, seen.detail, seen.path, flush=True)
            if not (made and seen):
                return 1
            captures.append(seen.path.name)
            sheet = pdfium.PdfDocument(str(made.path))[0]
            for frame in frames:
                texts = [one for one in lines(sheet, frame) if not number(one)]
                found[frame[0]] = {"spec": every[frame[0]], "lines": texts}
    version = plistlib.loads(Path("/Applications/Microsoft PowerPoint.app/Contents/Info.plist").read_bytes())
    head = {"_about": " ".join(__doc__.split("\n\n")[0].split()) + f" Generated by probes/{Path(__file__).name}.",
            "powerpoint": version["CFBundleShortVersionString"], "platform": "macOS", "locale": "en_US",
            "date": date.today().isoformat(), "captures": captures, "spec": names.SPEC}
    (p.OBSERVATIONS / f"{NAME}.json").write_text(names.written(head, found))
    print(len(found), "cases")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
