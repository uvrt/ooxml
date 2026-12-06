#!/usr/bin/env python3
"""Measure what Word draws behind and in automatic text (lane ph4-wf, probe C1), for Word
check's ``contrast`` fact.

Made-up documents (``cases/wf_cases.py``), Word -- through ``oracle.py``'s machine-wide lock,
started in ``en_US`` -- exporting each to PDF and showing it at 100 % in print layout:

* **threshold**: automatic text (no ``w:color``) on each surface -- paragraph shading, run
  shading, cell shading, a text box's fill -- at greys 00..F0 and FF, and on paragraph shading
  along each channel alone; then every level between the two coarse levels where the text
  turns from white to black.  The text's colour is read from the PDF's characters.
* **highlight**: automatic text on each of the 16 highlight colours.
* **stacking**: highlight, run shading, paragraph shading and cell shading over each other;
  the colour in the gap of ``H H`` (a 200 dpi raster of the PDF) says which is on top, and
  the text's colour which layer Word turns automatic text white for.
* **page colour**: ``w:background`` with and without ``w:displayBackgroundShape``: whether the
  PDF and the screen paint it, and the automatic text's colour on it.

**The screen is the reference**: the fine sweeps, highlights, stacking and page colour documents
are captured (``Session.capture_window``) and the PDF's places mapped onto the capture's page:
per case the colour just left of its label, and the label's ink farthest from it (the text as
drawn); ``screen_agrees`` says whether that is as near white as the PDF's text.  Theme-tinted
colours are already measured (``theme-tints-word.json``, ``theme_tint_probe.py``).

    python crates/ooxml-oracle/word/probes/word_contrast_probe.py
    # writes crates/ooxml-oracle/word/observations/contrast-word.json

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402
from svg_pictures_probe import rgb_rows  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "contrast-word.json"
TEXT = "HHHH mmmm HHHH mmmm HHHH mmmm HHHH"
COARSE = [f"{v:02X}" * 3 for v in range(0, 256, 16)] + ["FFFFFF"]
CHANNELS = {"red": "{:02X}0000", "green": "00{:02X}00", "blue": "0000{:02X}"}
HIGHLIGHTS = ("black", "blue", "cyan", "green", "magenta", "red", "yellow", "white", "darkBlue", "darkCyan",
              "darkGreen", "darkMagenta", "darkRed", "darkYellow", "darkGray", "lightGray")
#: A tiny unshaded paragraph between cases, so no two cases' shading meet.
GAP = wf.para("", '<w:spacing w:after="0" w:line="80" w:lineRule="exact"/>', '<w:sz w:val="4"/>')
LAYERS = {"paragraph": "FFC000", "run": "92D050", "highlight": "FFFF00", "cell": "00B0F0",
          "dark paragraph": "202020", "dark run": "202020", "dark cell": "202020"}

#: Shows the document in print layout at 100 % and writes its window's bounds (``capture_window``).
SHOW = '''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  with timeout of 170 seconds
    tell application "Microsoft Word"
      activate
      open (POSIX file inputPath)
      delay 2
      set bounds of active window to {0, 30, 1100, 900}
      set view type of view of active window to print view
      set percentage of zoom of view of active window to 100
      set b to bounds of active window
    end tell
  end timeout
  delay 3
  set f to open for access (POSIX file outputPath) with write permission
  write ((item 1 of b) as text) & "|" & ((item 2 of b) as text) & "|" & (((item 3 of b) - (item 1 of b)) as text) & "|" & (((item 4 of b) - (item 2 of b)) as text) to f
  close access f
end run
'''


def case(surface: str, k: int, fill: str) -> str:
    """Case ``k``: automatic text labelled ``Case kk`` on ``fill`` as ``surface``."""
    text = f"Case {k:02d} {TEXT}"
    if surface == "paragraph":
        return wf.para(text, wf.shd(fill)) + GAP
    if surface == "run":
        return wf.para(text, "", wf.shd(fill)) + GAP
    if surface == "highlight":
        return wf.para(text, "", f'<w:highlight w:val="{fill}"/>') + GAP
    if surface == "cell":
        return wf.table([[wf.para(text)]], [9000], tcpr=wf.shd(fill)) + GAP
    if surface == "text_box":
        return wf.para("", "", "") .replace("</w:p>", wf.shape(k + 1, 420, 34, fill=fill,
                                                             text=wf.para(text)) + "</w:p>") + GAP
    raise ValueError(surface)


def document(surface: str, fills: list[str]) -> bytes:
    return wf.package("".join(case(surface, k, fill) for k, fill in enumerate(fills)))


def pdf_text_colours(pdf: Path, count: int) -> list[str | None]:
    """The colour of each case's label ``Case kk``, RRGGBB, as the PDF draws it."""
    pages = oracle.pdf_chars(pdf)
    found = [oracle.find_in_pdf(pages, f"Case {k:02d}") for k in range(count)]
    return ["%02X%02X%02X" % chars[0].color if chars else None for chars in found]


def luma(fill: str) -> float | None:
    """Rec. 601 luma of ``fill`` (RRGGBB; ``None`` for a highlight's name)."""
    if len(fill) != 6 or not all(c in "0123456789ABCDEF" for c in fill):
        return None
    r, g, b = (int(fill[k:k + 2], 16) for k in (0, 2, 4))
    return round(0.299 * r + 0.587 * g + 0.114 * b, 2)


def page_on_screen(rows: list) -> tuple[int, int, float] | None:
    """The page's left and top on a window capture, px, and its px per pt: the run of one colour
    in the capture's middle row as wide as an A4 page at 1.5 to 2.5 px per pt, its top where
    that colour starts in the page's left margin."""
    for probe_row in range(len(rows) - 150, len(rows) // 3, -20):  # above the status bar, clear of text
        middle = rows[probe_row]
        runs, start = [], 0
        for x in range(1, len(middle) + 1):
            if x == len(middle) or max(abs(a - b) for a, b in zip(middle[x], middle[start])) > 6:
                runs.append((start, x - start))
                start = x
        pages = [(x, n) for x, n in runs if 1.5 * 595.3 < n < 2.5 * 595.3]
        if pages:
            break
    else:
        return None
    left, width = pages[0]
    colour, column = middle[left + 4], left + 4
    top = probe_row
    while top > 0 and max(abs(a - b) for a, b in zip(rows[top - 1][column], colour)) <= 6:
        top -= 1
    return left, top, width / 595.3


def pdf_boxes(pdf: Path, count: int) -> list[list | None]:
    """Each case's label ``Case kk``: its first four characters' boxes, pt from the page's
    top-left, ``[left, top, right, bottom]``."""
    import pypdfium2

    document_ = pypdfium2.PdfDocument(str(pdf))
    page = document_[0]
    textpage, height = page.get_textpage(), page.get_height()
    text = textpage.get_text_range()
    boxes: list[list | None] = []
    for k in range(count):
        at = text.find(f"Case {k:02d}")
        if at < 0:
            boxes.append(None)
            continue
        found = []
        for i in range(at, at + 4):
            left, bottom, right, top = textpage.get_charbox(i)
            found.append([left, height - top, right, height - bottom])
        boxes.append(found)
    document_.close()
    return boxes


def hexed(p) -> str:
    return "%02X%02X%02X" % tuple(p[:3])


def screen_colours(capture: Path, pdf: Path, count: int,
                   behind_at: list[tuple[float, float] | None] | None = None) -> list[dict | None]:
    """Each case as the screen shows it (the PDF's places mapped onto the capture's page): the
    colour just left of the label (what is behind the text) and, of the pixels in the label's
    glyph boxes, the one farthest from it (the text's colour as drawn); ``behind_at``, per case, the
    point (pt) to read what is behind from instead."""
    rows = list(rgb_rows(capture.read_bytes()))
    page = page_on_screen(rows)
    if page is None:
        return [None] * count
    left, top, scale = page
    out: list[dict | None] = []
    for k, boxes in enumerate(pdf_boxes(pdf, count)):
        if boxes is None:
            out.append(None)
            continue
        def at(x: float, y: float):
            return rows[int(top + y * scale)][int(left + x * scale)]
        x0, y0, _, y1 = boxes[0]
        if int(top + y1 * scale) >= len(rows) - 60:  # below the window's visible page
            out.append(None)
            continue
        point = behind_at[k] if behind_at and behind_at[k] else (x0 - 1.2, (y0 + y1) / 2)
        behind = at(*point)
        pixels = [rows[y][x] for bx0, by0, bx1, by1 in boxes
                  for y in range(int(top + by0 * scale), int(top + by1 * scale) + 1)
                  for x in range(int(left + bx0 * scale), int(left + bx1 * scale) + 1)]
        ink = max(pixels, key=lambda p: sum((a - b) ** 2 for a, b in zip(p, behind)))
        out.append({"behind": hexed(behind), "text": hexed(ink)})
    return out


def lightness(colour: str | None) -> str | None:
    """``white`` or ``black``: which a drawn colour is nearer to."""
    if colour is None:
        return None
    return "white" if sum(int(colour[k:k + 2], 16) for k in (0, 2, 4)) > 3 * 128 else "black"


def sweep(word, surface: str, fills: list[str], name: str, *, screen: bool = False) -> dict:
    data = document(surface, fills)
    got = word.export_pdf(data, name=name)
    colours = pdf_text_colours(got.path, len(fills)) if got.ok else [None] * len(fills)
    out = {"outcome": got.outcome, "cases": [{"fill": f, "luma": luma(f), "text": c}
                                             for f, c in zip(fills, colours)]}
    if not got.ok:
        out["detail"] = got.detail[:300]
    if screen and got.ok:
        shown = word.capture_window(SHOW, data, name=name)
        seen = screen_colours(shown.path, got.path, len(fills)) if shown.ok else [None] * len(fills)
        for entry, on_screen in zip(out["cases"], seen):
            if on_screen is not None:
                entry["screen"] = on_screen
                entry["screen_agrees"] = lightness(on_screen["text"]) == lightness(entry["text"])
        out["screen_outcome"] = shown.outcome
    return out


def flips(cases: list[dict]) -> tuple[int, int] | None:
    """The two neighbouring cases between which the text turns from white to black."""
    for k in range(len(cases) - 1):
        if cases[k]["text"] == "FFFFFF" and cases[k + 1]["text"] != "FFFFFF":
            return k, k + 1
    return None


def stacking() -> tuple[bytes, list[tuple[str, list[str]]]]:
    """Each case a paragraph ``Case kk H H ...`` with the named layers; cell layers put it in a
    one-cell table."""
    combos = [["paragraph", "run"], ["paragraph", "highlight"], ["run", "highlight"],
              ["paragraph", "run", "highlight"], ["cell", "paragraph"], ["cell", "run"], ["cell", "highlight"],
              ["cell", "paragraph", "run", "highlight"], ["dark paragraph", "highlight"], ["dark paragraph", "run"],
              ["dark run", "highlight"], ["dark cell", "paragraph"], ["dark cell", "highlight"], ["cell", "dark run"]]
    body = []
    for k, combo in enumerate(combos):
        ppr = "".join(wf.shd(LAYERS[n]) for n in combo if n.endswith("paragraph"))
        rpr = "".join(wf.shd(LAYERS[n]) for n in combo if n.endswith("run"))
        rpr = ('<w:highlight w:val="yellow"/>' if "highlight" in combo else "") + rpr
        p = wf.para(f"Case {k:02d} H H H", ppr, rpr)
        cell = [n for n in combo if n.endswith("cell")]
        body.append((wf.table([[p]], [9000], tcpr=wf.shd(LAYERS[cell[0]])) if cell else p) + GAP)
    return wf.package("".join(body)), list(zip([f"{k:02d}" for k in range(len(combos))], combos))


def gap_colours(pdf: Path, count: int) -> list[tuple[str, tuple[float, float]] | None]:
    """The colour in the gap between the first two ``H`` after each label, from a 200 dpi raster,
    and the gap's point, pt from the page's top-left."""
    import pypdfium2

    chars = oracle.pdf_chars(pdf)
    document_ = pypdfium2.PdfDocument(str(pdf))
    found: list[tuple[str, tuple[float, float]] | None] = [None] * count
    for index, page in enumerate(document_):
        textpage = page.get_textpage()
        bitmap = page.render(scale=200 / 72).to_pil().convert("RGB")
        height = page.get_height()
        full = "".join(c.char for c in chars[index])
        for k in range(count):
            at = full.find(f"Case {k:02d} H H")
            if at < 0:
                continue
            _, bottom, right, top = textpage.get_charbox(at + 8)
            left, _, _, _ = textpage.get_charbox(at + 10)
            x, y = (right + left) / 2, height - (bottom + top) / 2
            found[k] = ("%02X%02X%02X" % bitmap.getpixel((int(x * 200 / 72), int(y * 200 / 72))), (x, y))
        page.close()
    document_.close()
    return found


def page_colour(word, fill: str, shown: bool, *, screen: bool) -> dict:
    data = wf.package(wf.para(f"Case 00 {TEXT}"), background=fill, display_background=shown)
    name = f"wf-contrast-page-{fill}-{int(shown)}"
    got = word.export_pdf(data, name=name)
    out = {"fill": fill, "luma": luma(fill), "display_background_shape": shown, "outcome": got.outcome}
    if got.ok:
        import pypdfium2

        out["text"] = pdf_text_colours(got.path, 1)[0]
        pdf = pypdfium2.PdfDocument(str(got.path))
        out["pdf_page"] = "%02X%02X%02X" % pdf[0].render(scale=1).to_pil().convert("RGB").getpixel((20, 20))
        pdf.close()
    if screen and got.ok:
        captured = word.capture_window(SHOW, data, name=name)
        seen = screen_colours(captured.path, got.path, 1)[0] if captured.ok else None
        out["screen"] = {"outcome": captured.outcome, **(seen or {})}
    return out


def main() -> None:
    observed = {
        "word": subprocess.run(["defaults", "read", str(oracle.WORD_APP / "Contents" / "Info.plist"),
                                "CFBundleShortVersionString"], capture_output=True, text=True).stdout.strip(),
        "_about": "lane ph4-wf probe C1: automatic text and what is behind it, PDF characters and the screen",
        "locale": "en_US", "text": TEXT, "threshold": {}, "fine": {}}
    with oracle.session(locale="en_US") as word:
        for surface in ("paragraph", "run", "cell", "text_box"):
            observed["threshold"][surface] = sweep(word, surface, COARSE, f"wf-contrast-{surface}")
        for channel, form in CHANNELS.items():
            fills = [form.format(v) for v in range(0, 256, 32)] + [form.format(255)]
            observed["threshold"][f"paragraph {channel}"] = sweep(word, "paragraph", fills,
                                                                  f"wf-contrast-{channel}")
        for key, coarse in list(observed["threshold"].items()):
            pair = flips(coarse["cases"])
            if pair is None:
                continue
            low, high = (coarse["cases"][k]["fill"] for k in pair)
            surface = key.split()[0]
            channels = [int(low[k:k + 2], 16) for k in (0, 2, 4)]
            top = [int(high[k:k + 2], 16) for k in (0, 2, 4)]
            steps = max(t - c for t, c in zip(top, channels))
            fills = ["".join(f"{c + (t - c) * s // steps:02X}" for c, t in zip(channels, top))
                     for s in range(steps + 1)]
            observed["fine"][key] = sweep(word, surface, fills, f"wf-contrast-fine-{key.replace(' ', '-')}",
                                          screen=len(fills) <= 33)
        observed["highlight"] = sweep(word, "highlight", list(HIGHLIGHTS), "wf-contrast-highlight", screen=True)
        data, combos = stacking()
        got = word.export_pdf(data, name="wf-contrast-stacking")
        if got.ok:
            gaps = gap_colours(got.path, len(combos))
            texts = pdf_text_colours(got.path, len(combos))
            shown = word.capture_window(SHOW, data, name="wf-contrast-stacking")
            seen = (screen_colours(shown.path, got.path, len(combos), [g[1] if g else None for g in gaps])
                    if shown.ok else [None] * len(combos))
            cases = []
            for (k, combo), gap, text, on_screen in zip(combos, gaps, texts, seen):
                entry = {"case": k, "layers": combo, "gap": gap[0] if gap else None, "text": text}
                if on_screen:
                    entry["screen"] = {"gap": on_screen["behind"], "text": on_screen["text"]}
                cases.append(entry)
            observed["stacking"] = {"layers": LAYERS, "cases": cases}
        # Word shows the page colour on screen only, and turns automatic text white on it only with
        # w:displayBackgroundShape: those are captured at every level.
        observed["page_colour"] = [page_colour(word, fill, shown, screen=shown or fill in ("1F1F1F", "C0C0C0"))
                                   for shown in (True, False)
                                   for fill in ("1F1F1F", "3B3B3B", "3C3C3C", "404040", "606060", "808080",
                                                "C0C0C0")]
    OBSERVATIONS.write_text(wf.compact_json(observed) + "\n")
    print(json.dumps(observed, indent=1, sort_keys=True)[:6000])


if __name__ == "__main__":
    main()
