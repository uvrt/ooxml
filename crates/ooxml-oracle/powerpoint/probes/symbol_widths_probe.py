#!/usr/bin/env python3
"""How far apart, how large and how high PowerPoint draws symbols (round 83, decision
symbol-widths-2026-12-29), read from its window at 100 % (two pixels a point):

* ``symbols``: a row of three of each symbol at 40 pt after an H: the distance from one to the
  next, the ink's width and height, and where it begins and ends above the baseline, all in em.
  Wingdings, Wingdings 2 and 3, Webdings and Symbol through ``a:sym``, and symbols Open Sans and
  Calibri lack, which the Mac draws in Segoe UI Symbol, Cambria Math and Times New Roman.
* ``counts``: 1, 4, 9 and 18 Wingdings squares, a run each, and a letter after them, at 12 and
  18 pt: the distance, the square's width, where the last ends and where the letter begins, points.
* ``meeting``: five of each block element and box drawing character in a row, in four faces:
  which make one stretch of ink, and which stand apart.
* ``unknown_font``: a text of Cyrillic, of Greek, of symbols, of a mix and of Latin between two H
  at 24 pt, in two fonts PowerPoint does not have and in Calibri: the text's width, em.

Made-up decks from the frozen ``sample.pptx``; three green squares on each slide say where it is
in the window. Writes ``observations/symbol-widths.json``.

    python crates/ooxml-oracle/powerpoint/probes/symbol_widths_probe.py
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

EMU = 12700
SIZE = 40
RED, BLUE, GREEN = "FF0000", "0000FF", "00FF00"
SYMBOLS = {"Wingdings": (0x6E, 0x6C, 0xA7, 0x6F, 0xA8, 0x71, 0x75, 0x76, 0xFC, 0xFB, 0xFE, 0xD8, 0xE0, 0xE8, 0xF0,
                         0xAB, 0x4A, 0x9F),
           "Symbol": (0xB7, 0xAE, 0xDE), "Wingdings 2": (0x98, 0x50, 0xA2), "Wingdings 3": (0x7D,),
           "Webdings": (0x6E, 0x67)}
LACKED = {"Open Sans": "⇒✓★■●→▲", "Calibri": "⇒✓★"}
MEETING = "█▉▌▐░▒▓▀▄▁▆─━═│┃║┼╬┌┐└┘├┤┬╱╭■▬"
FACES = ("Calibri", "Open Sans", "Arial", "Aptos")
UNKNOWN = ("Calibri", "Inter", "Nosuch Sans")
TEXTS = ("ж", "Жаба и щит", "λόγος αβδ", "⇒★✓■●→", "5 ★ из 5", "naïve")
COUNTS = [(size, x, n) for size, x in ((12, 12), (18, 300)) for n in (1, 4, 9, 18)]
#: Where the green squares stand, points.
MARKS = ((2, 2), (800, 2), (2, 525))
COLUMNS, WIDTH, HEIGHT = 4, 195, 49
WINDOW = tp.SHOW.replace("set width of w to 1100", "set width of w to 1270").replace(
    "set left position of w to 40", "set left position of w to 0")
#: Calibri's H, ems: where a row's first symbol starts.
H = 1276 / 2048


def run(text: str, size: int, face: str = "Calibri", colour: str = BLUE, symbol: str | None = None) -> str:
    sym = f'<a:sym typeface="{symbol}" charset="2"/>' if symbol else ""
    return (f'<a:r><a:rPr lang="en-US" sz="{size * 100}" dirty="0"><a:solidFill><a:srgbClr val="{colour}"/>'
            f'</a:solidFill><a:latin typeface="{face}"/>{sym}</a:rPr><a:t>{text}</a:t></a:r>')


def box(k: int, x: float, y: float, runs: str, w: float = WIDTH - 8, h: float = HEIGHT - 1) -> str:
    body = '<a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0"><a:noAutofit/></a:bodyPr>'
    return tp.box(k + 2, f"b{k}", x, y, w, h, body, f"<a:p>{runs}</a:p>").replace("BFBFBF", "FFFFFF")


def slide(boxes: list[str]) -> bytes:
    marks = [f'<p:sp><p:nvSpPr><p:cNvPr id="{900 + k}" name="m{k}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm>'
             f'<a:off x="{x * EMU}" y="{y * EMU}"/><a:ext cx="{6 * EMU}" cy="{6 * EMU}"/></a:xfrm>'
             f'<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="{GREEN}"/></a:solidFill>'
             '<a:ln><a:noFill/></a:ln></p:spPr></p:sp>' for k, (x, y) in enumerate(MARKS)]
    return tp.deck(tp.slide("".join(boxes + marks)))


def place(i: int) -> tuple[int, int]:
    return 12 + i % COLUMNS * WIDTH, 14 + i // COLUMNS * HEIGHT


class Screen:
    """A captured window: how much red and blue its pixels hold, and where the slide is."""

    def __init__(self, png: Path) -> None:
        import numpy as np
        from PIL import Image

        self.np = np
        pixels = np.asarray(Image.open(png).convert("RGB")).astype(int)
        r, g, b = pixels[..., 0], pixels[..., 1], pixels[..., 2]
        green = (g > 200) & (r < 150) & (b < 150)
        green[:, :540] = False  # the thumbnails'
        ys, xs = np.nonzero(green)
        left, top = xs.min(), ys.min()
        right = xs[(xs > left + 400)].min()
        below = ys[(ys > top + 200)].min()
        self.scale = (right - left) / (MARKS[1][0] - MARKS[0][0])
        if round((below - top) / (MARKS[2][1] - MARKS[0][1]), 3) != round(self.scale, 3):
            raise SystemExit(f"{png.name}: the slide is not all in the window")
        self.x, self.y = left - MARKS[0][0] * self.scale, top - MARKS[0][1] * self.scale
        ink = np.clip((255 - g) / 255, 0, 1)
        self.red, self.blue = ink * (r > b + 40), ink * (b > r + 40)

    def part(self, colour, x: float, y: float, w: float, h: float):
        s = self.scale
        return colour[round(self.y + y * s):round(self.y + (y + h) * s), round(self.x + x * s):round(self.x + (x + w) * s)]

    def ends(self, along) -> tuple[float, float] | None:
        """The first and last ink of a profile, to a part of a pixel by how full the end pixels are."""
        inked = self.np.nonzero(along > 0.02)[0]
        if not len(inked):
            return None
        a, b = inked[0], inked[-1]
        full = along[a:b + 1].max()
        return a + 1 - min(1, along[a] / full), b + min(1, along[b] / full)

    def stretches(self, along) -> list[tuple[float, float]]:
        steps = self.np.diff(self.np.concatenate([[0], (along > 0.1).astype(int), [0]]))
        out = []
        for a, b in zip(self.np.nonzero(steps == 1)[0], self.np.nonzero(steps == -1)[0]):
            if b - a > 1:
                alone = along.copy()
                alone[:max(a - 1, 0)], alone[b + 1:] = 0, 0
                out.append(self.ends(alone))
        return out


def symbols(ppt) -> dict[str, dict]:
    cases = [(f"{face} {code:02X}", run(chr(0xF000 + code), SIZE, "Calibri", RED, face) * 3)
             for face, codes in SYMBOLS.items() for code in codes]
    cases += [(f"{face} {ch}", run(ch * 3, SIZE, face, RED)) for face, chars in LACKED.items() for ch in chars]
    screen = shown(ppt, "symbols", [box(i, *place(i), run("H", SIZE) + row) for i, (_, row) in enumerate(cases)])
    em, out = SIZE * screen.scale, {}
    for i, (name, _) in enumerate(cases):
        x, y = place(i)
        frame = (x, y, WIDTH - 8, HEIGHT - 2)
        red = screen.part(screen.red, *frame)
        foot, rows = screen.ends(screen.part(screen.blue, *frame).max(1))[1], screen.ends(red.max(1))
        apart = screen.stretches(red.max(0))
        ink = screen.ends(red.max(0))
        out[name] = {"distance": round((apart[-1][0] - apart[0][0]) / 2 / em, 3) if len(apart) == 3 else None,
                     "ink": [round(sum(b - a for a, b in apart) / len(apart) / em, 3), round((rows[1] - rows[0]) / em, 3)],
                     "left": round(ink[0] / em - H, 3), "foot": round((foot - rows[1]) / em, 3),
                     "top": round((foot - rows[0]) / em, 3)}
    return out


def counts(ppt) -> dict[str, dict]:
    boxes = [box(k, x, 14 + k % 4 * 30, run(chr(0xF06E), size, "Calibri", RED, "Wingdings") * n + run("H", size), 280, 26)
             for k, (size, x, n) in enumerate(COUNTS)]
    screen, out = shown(ppt, "counts", boxes), {}
    for k, (size, x, n) in enumerate(COUNTS):
        frame = (x, 14 + k % 4 * 30, 280, 26)
        squares = screen.stretches(screen.part(screen.red, *frame).max(0))
        letter = screen.ends(screen.part(screen.blue, *frame).max(0))[0]
        points = [round(v / screen.scale, 2) for v in (squares[0][1] - squares[0][0], squares[-1][1], letter)]
        out[f"{n} at {size} pt"] = {"squares": len(squares), "distance": round(
            (squares[-1][0] - squares[0][0]) / max(1, n - 1) / screen.scale, 3), "width": points[0], "last_ends": points[1],
            "letter_begins": points[2]}
    return out


def meeting(ppt) -> dict[str, dict]:
    out = {}
    for face in FACES:
        boxes = [box(i, *place(i), run("H", 24) + run(ch * 5, 24, face, RED)) for i, ch in enumerate(MEETING)]
        screen = shown(ppt, f"meeting-{face.replace(' ', '')}", boxes)
        found = {ch: len(screen.stretches(screen.part(screen.red, *place(i), WIDTH - 8, HEIGHT - 2).max(0)))
                 for i, ch in enumerate(MEETING)}
        out[face] = {"one": "".join(c for c, n in found.items() if n == 1), "apart": "".join(
            c for c, n in found.items() if n != 1)}
    return out


def unknown_font(ppt) -> dict[str, dict[str, float]]:
    cases = [(face, text) for text in TEXTS for face in UNKNOWN]
    h = run("H", 24)
    boxes = [box(i, *place(i), h + run(text, 24, face, RED) + h) for i, (face, text) in enumerate(cases)]
    screen, out = shown(ppt, "unknown-font", boxes), {}
    for i, (face, text) in enumerate(cases):
        letters = screen.stretches(screen.part(screen.blue, *place(i), WIDTH - 8, HEIGHT - 2).max(0))
        # from the one H to the other: the first's advance, then the text's
        assert len(letters) == 2, (face, text, letters)
        out.setdefault(text, {})[face] = round((letters[1][0] - letters[0][0]) / screen.scale / 24 - H, 3)
    return out


def shown(ppt, name: str, boxes: list[str]) -> Screen:
    shot = ppt.capture_window(WINDOW, slide(boxes), name=f"symbol-widths-{name}")
    if not shot:
        raise SystemExit(f"{name}: {shot.outcome}: {shot.detail}")
    return Screen(shot.path)


def main() -> int:
    with oracle.session() as ppt:
        ppt.launch("en_US", "en-US")
        found = {"symbols": symbols(ppt), "counts": counts(ppt), "meeting": meeting(ppt),
                 "unknown_font": unknown_font(ppt)}
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    record = {"_about": " ".join(__doc__.split()) + " Regenerate with the probe.", "decision": "symbol-widths-2026-12-29",
              "platform": "PowerPoint for the Mac; Windows PowerPoint is not measured", "powerpoint": version,
              "date": date.today().isoformat(), **found}
    (tp.OBSERVATIONS / "symbol-widths.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    print(json.dumps(found, indent=0, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
