#!/usr/bin/env python3
"""Measure whether Word shows a tinted SVG picture as tinted (lane word-tint).

``word_drawings insert_picture`` with ``color`` recolours an SVG as PowerPoint's Graphics Fill
does (``ooxml_drawingml::svg_recolour``): every shape filled, a theme colour with its class
(``MsftOfcThm_Accent2_Fill_v2``), and the PNG fallback drawn from the tinted SVG.  Word --
through ``crates/ooxml-oracle/word/oracle.py``'s machine-wide lock -- is given:

* ``tinted``: a blank document made through docx-agent's Toolbox with a blue circle icon three
  times, 72 pt wide: tinted ``accent2`` (a theme colour), tinted ``00B050`` and as given;
* ``red_fallbacks``: the same document with every PNG fallback solid red.

Each is opened in Word, shown in print layout at 100 %, and its window captured on screen
(``Session.capture_window``).  The capture's coloured pixels, each counted for the colour it is
nearest to (the screen shows colours through the display's profile), say what Word draws: the
theme's accent 2 and 00B050 for the tinted icons and blue for the other, and no red in the
second: Word draws the recoloured SVG, not its fallback.  ``resaved``: whether Word, saving the
document again, keeps the tinted SVG and its class.

    python crates/ooxml-oracle/word/probes/svg_tint_probe.py   # writes crates/ooxml-oracle/word/observations/svg-tint-word.json

Only the facts read from Word's answers are recorded.  Made-up documents and icons.
"""

from __future__ import annotations

import io
import json
import re
import struct
import subprocess
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
from svg_pictures_probe import parts, png, rgb_rows  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "svg-tint-word.json"
ICON = (b'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">'
        b'<circle cx="12" cy="12" r="10" fill="#0000FF"/></svg>')
#: The icons, in the document's order: the tint given, or None.
TINTS = ("accent2", "00B050", None)
#: A pixel is coloured (counted) where its channels spread by more than this: the page's white,
#: the text's black and the window's greys are not.
SATURATED = 80

#: Shows the document in print layout at 100 % and writes its window's bounds,
#: ``left|top|width|height`` in points, to the output file (``Session.capture_window``).
SHOW = '''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  with timeout of 170 seconds
    tell application "Microsoft Word"
      activate
      open (POSIX file inputPath)
      delay 2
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


def ours() -> tuple[bytes, dict]:
    """The made-up document through docx-agent's Toolbox, and what each insert said."""
    import probe_tools
    import word_docs

    session = probe_tools.Session(word_docs.blank(), "tint.docx")
    session.call("word_insert_markdown", at="end", markdown="Accent 2\n\nRGB 00B050\n\nAs given")
    paragraphs = session.paragraph_ids()
    blob = session.session.add_blob(ICON, "icon.svg")
    said = {}
    for tint, paragraph in zip(TINTS, paragraphs[-3:]):
        arguments = {"action": "insert_picture", "image": blob, "at": f"after:{paragraph}", "width": 72,
                     "alt_text": f"A circle, {tint or 'as given'}"}
        if tint is not None:
            arguments["color"] = tint
        result = session.call("word_drawings", **arguments)
        said[tint or "as given"] = result.data
    return session.data(), said


def accent2(data: bytes) -> str:
    """The document theme's accent 2, RRGGBB."""
    theme = parts(data)["word/theme/theme1.xml"].decode()
    return re.search(r'<a:accent2><a:srgbClr val="([0-9A-Fa-f]{6})"', theme)[1].upper()


def counted(capture: Path, wanted: dict[str, str]) -> dict[str, dict]:
    """The capture's coloured pixels (a channel spread of more than :data:`SATURATED`), each
    counted for the colour of ``wanted`` (RRGGBB) it is nearest to, with their mean as drawn: the
    screen shows colours through the display's profile, so a drawn colour is near its value,
    not equal to it."""
    targets = {name: tuple(int(value[k:k + 2], 16) for k in (0, 2, 4)) for name, value in wanted.items()}
    sums = {name: [0, 0, 0, 0] for name in wanted}
    for row in rgb_rows(capture.read_bytes()):
        for pixel in row:
            if max(pixel) - min(pixel) <= SATURATED:
                continue
            name = min(targets, key=lambda n: sum((a - b) ** 2 for a, b in zip(pixel, targets[n])))
            total = sums[name]
            total[0] += 1
            for k in range(3):
                total[k + 1] += pixel[k]
    return {name: {"pixels": n, "mean": "".join(f"{round(c / n):02X}" for c in (r, g, b)) if n else None}
            for name, (n, r, g, b) in sums.items()}


def red_fallbacks(data: bytes) -> bytes:
    """``data`` with every PNG fallback solid red, at its own size."""
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, body in parts(data).items():
            if name.startswith("word/media/") and body.startswith(b"\x89PNG"):
                body = png(*struct.unpack(">II", body[16:24]), (255, 0, 0))
            # a fixed date: the same document every run, so Word's answer is the kept one
            archive.writestr(zipfile.ZipInfo(name, date_time=(2026, 1, 1, 0, 0, 0)), body,
                             compress_type=zipfile.ZIP_DEFLATED)
    return buffer.getvalue()


def main() -> None:
    data, said = ours()
    wanted = {"accent2": accent2(data), "00B050": "00B050", "as given (blue)": "0000FF", "red": "FF0000"}
    red = red_fallbacks(data)
    with oracle.session() as word:
        shown = word.capture_window(SHOW, data, name="svg-tint")
        shown_red = word.capture_window(SHOW, red, name="svg-tint-red")
        resaved = word.resave(data, name="svg-tint")
    back = parts(resaved.path.read_bytes()) if resaved.ok else {}
    svgs = [body.decode() for name, body in back.items() if name.endswith(".svg")]
    observed = {
        "word": subprocess.run(["defaults", "read", str(oracle.WORD_APP / "Contents" / "Info.plist"),
                                "CFBundleShortVersionString"], capture_output=True, text=True).stdout.strip(),
        "_about": "lane word-tint: a tinted SVG picture (word_drawings insert_picture color) as Word shows it",
        "icon": ICON.decode(),
        "colours": wanted,
        "saturated": SATURATED,
        "said": said,
        "tinted": {"outcome": shown.outcome, "detail": shown.detail[:300],
                   "colours": counted(shown.path, wanted) if shown.ok else None},
        "red_fallbacks": {"outcome": shown_red.outcome, "detail": shown_red.detail[:300],
                          "colours": counted(shown_red.path, wanted) if shown_red.ok else None},
        "resaved": {"outcome": resaved.outcome, "svg_parts": len(svgs),
                    "accent2_class_kept": any("MsftOfcThm_Accent2_Fill_v2" in svg for svg in svgs),
                    "rgb_kept": any('fill="#00B050"' in svg for svg in svgs)},
    }
    OBSERVATIONS.write_text(json.dumps(observed, indent=1, sort_keys=True) + "\n")
    print(json.dumps(observed, indent=1, sort_keys=True))
    # the captures stay in the oracle's folder (not recorded: they name this machine's paths)
    print("captures:", shown.path, shown_red.path)


if __name__ == "__main__":
    main()
