#!/usr/bin/env python3
"""Which face PowerPoint draws a character with when the run's face lacks it (Phase 4 R2b,
per-glyph fallback), by script, run language, the run's stated faces and the theme's
per-script faces.

The cases are ``glyph_fallback_cases.json`` (shared with Word's probe). Per case character, one
no-wrap text box (no insets) holding the character ``repeat`` times at ``size_pt``, and one
holding it half as often (Arabic
copies separated by U+200C so each keeps its isolated form), in a run naming the script's
Latin face (``plain``), or that face as its East Asian and complex-script face as well
(``stated``). Two decks from the frozen ``sample.pptx``: its theme as it is (``scripts``: empty
``a:ea`` and ``a:cs``, per-script faces) and without its per-script faces (``bare``).
PowerPoint opens each (``oracle.py``, its lock, the deck staged in ~) and answers each box's
bounds (``text_probe.DUMP``). A character's advance is the difference of the two boxes'
widths over the difference of their counts (the bounds carry a fixed few points more); the
face is pinned among the faces installed on the oracle Mac (PowerPoint's DFonts, the Office
cloud fonts it has downloaded, the system's fonts and its downloaded font assets) as those
whose advances for all three of the script's characters match. Each face is recorded with
whether Office ships it (DFonts or cloud) or the Mac does. Each case is also exported to PDF
alone (its three characters in one box), and the fonts the PDF names are recorded: which faces
PowerPoint drew with, where widths cannot tell faces apart (Han, kana, Hangul: 1 em). Writes
``observations/glyph-fallback.json``.

    python crates/ooxml-oracle/powerpoint/probes/glyph_fallback_probe.py
"""

from __future__ import annotations

import io
import json
import logging
import re
import sys
import zipfile
from datetime import date
from pathlib import Path
from xml.sax.saxutils import escape

from fontTools.ttLib import TTCollection, TTFont

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import text_probe as tp  # noqa: E402

CASES = json.loads((HERE / "glyph_fallback_cases.json").read_text())
EMU = 12700
#: Where the faces PowerPoint can reach live, and whether Office ships them.
FOLDERS = {
    "office": [Path("/Applications/Microsoft PowerPoint.app/Contents/Resources/DFonts"),
               Path.home() / "Library/Group Containers/UBF8T346G9.Office/FontCache/4/CloudFonts"],
    "macos": [Path("/System/Library/Fonts"), Path("/System/Library/AssetsV2"), Path("/Library/Fonts")],
}
#: An advance matches when within this many ems (bounds in points, a difference of 10 copies).
TOLERANCE = 0.004
ZWNJ = "‌"


#: The decisions the observation sits under (recorded with it).
EMOJI = ("emoji-follows-windows-2026-12-03, fallback-follows-windows-2026-12-03: where this Mac "
         "observation and Windows PowerPoint (observations/windows/emoji-probe.json) differ, the "
         "tools follow Windows: emoji in Segoe UI Emoji at its measured advances (not Apple Color "
         "Emoji), Han and kana in Yu Gothic (not MS Gothic), Greek and Cyrillic in Aptos (not "
         "Cambria).")


def cases() -> dict[str, dict]:
    """Every box: ``<script>/<lang>/<run>/<char index>`` → its script, character, language, run."""
    out = {}
    for script, spec in CASES["scripts"].items():
        for lang in spec["langs"]:
            for run in CASES["runs"]:
                for i, ch in enumerate(spec["chars"]):
                    for count in (CASES["repeat"], CASES["repeat"] // 2):
                        out[f"{script}/{lang}/{run}/{i}/{count}"] = {"script": script, "char": ch, "lang": lang,
                                                                     "run": run, "count": count}
    return out


def box(k: int, name: str, case: dict) -> str:
    spec = CASES["scripts"][case["script"]]
    joiner = ZWNJ if case["script"].startswith("arabic") else ""
    text = joiner.join([case["char"]] * case["count"])
    latin = escape(spec["latin"], {'"': "&quot;"})
    stated = f'<a:ea typeface="{latin}"/><a:cs typeface="{latin}"/>' if case["run"] == "stated" else ""
    x, y = 5 + (k % 4) * 240, 5 + (k // 4) * 7
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{k + 2}" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr><a:xfrm><a:off x="{x * EMU}" y="{y * EMU}"/><a:ext cx="{230 * EMU}" cy="{30 * EMU}"/></a:xfrm>'
            '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>'
            '<p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0"><a:noAutofit/></a:bodyPr>'
            f'<a:lstStyle/><a:p><a:r><a:rPr lang="{case["lang"]}" sz="{CASES["size_pt"] * 100}" dirty="0">'
            f'<a:latin typeface="{latin}"/>{stated}</a:rPr>'
            f'<a:t>{escape(text)}</a:t></a:r></a:p></p:txBody></p:sp>')


def bare(deck: bytes) -> bytes:
    """``deck`` with its theme's per-script faces removed."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(deck)) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            data = src.read(item.filename)
            if item.filename == "ppt/theme/theme1.xml":
                data, count = re.subn(rb'<a:font script="[^"]*" typeface="[^"]*"/>', b"", data)
                assert count > 0, "no per-script faces in the theme"
            dst.writestr(item, data)
    return out.getvalue()


def faces() -> list[dict]:
    """Each installed face: family, file, whether Office ships it, and its advances (ems) of
    every case character it has."""
    wanted = {ch for spec in CASES["scripts"].values() for ch in spec["chars"]}
    rows = []
    for shipped, folders in FOLDERS.items():
        for folder in folders:
            if not folder.exists():
                continue
            for path in sorted(folder.rglob("*")):
                if path.suffix.lower() not in (".ttf", ".otf", ".ttc", ".otc") or not path.is_file():
                    continue
                try:
                    fonts = (TTCollection(path, lazy=True).fonts if path.suffix.lower() in (".ttc", ".otc")
                             else [TTFont(path, lazy=True)])
                except Exception:  # noqa: BLE001 -- a face fontTools cannot read is no candidate
                    continue
                for font in fonts:
                    try:
                        cmap = font.getBestCmap() or {}
                        upem = font["head"].unitsPerEm
                        hmtx = font["hmtx"].metrics
                        name = font["name"]
                        family = str(name.getBestFamilyName())
                        postscript = str(name.getDebugName(6) or "")
                        sub = str(name.getBestSubFamilyName())
                    except Exception:  # noqa: BLE001
                        continue
                    if sub.lower() not in ("regular", "normal", "book", "roman", "w3", "light", "medium"):
                        continue
                    advances = {ch: hmtx[cmap[ord(ch)]][0] / upem for ch in wanted if ord(ch) in cmap}
                    if advances:
                        rows.append({"family": family, "style": sub, "file": str(path), "office": shipped == "office",
                                     "postscript": postscript, "advances": advances})
    return rows


def pinned(script: str, measured: list[float | None], installed: list[dict]) -> list[dict]:
    chars = CASES["scripts"][script]["chars"]
    if any(m is None for m in measured):
        return []
    found, seen = [], set()
    for face in installed:
        if all(ch in face["advances"] and abs(face["advances"][ch] - m) <= TOLERANCE for ch, m in zip(chars, measured)):
            key = (face["family"], face["office"])
            if key not in seen:
                seen.add(key)
                found.append({"family": face["family"], "office": face["office"]})
    return found


def drawn_with(pdf: Path, chars: str) -> list[str | None]:
    """Per character of ``chars``, the font the PDF draws it with (pdfium; subset tag dropped)."""
    import ctypes

    import pypdfium2
    import pypdfium2.raw as raw
    found: dict[str, str] = {}
    for page in pypdfium2.PdfDocument(str(pdf)):
        text = page.get_textpage()
        previous = None
        for i in range(text.count_chars()):
            code = raw.FPDFText_GetUnicode(text.raw, i)
            if 0xDC00 <= code <= 0xDFFF and previous is not None:
                code = 0x10000 + ((previous - 0xD800) << 10) + (code - 0xDC00)
            previous = code if 0xD800 <= code <= 0xDBFF else None
            ch = chr(code)
            if ch in chars and ch not in found:
                buffer = ctypes.create_string_buffer(256)
                flags = ctypes.c_int()
                raw.FPDFText_GetFontInfo(text.raw, i, buffer, 256, ctypes.byref(flags))
                found[ch] = buffer.value.decode("latin-1").split("+", 1)[-1]
        break  # the first page: the slide
    return [found.get(ch) for ch in chars]


def shipped_by(postscript: str | None, installed: list[dict]) -> dict | None:
    """The face a PDF font name stands for: its family and whether Office ships it (a face
    under PowerPoint's DFonts or the Office cloud fonts) or only the Mac does."""
    if postscript is None:
        return None
    found = [f for f in installed if f["postscript"].replace(" ", "") == postscript]
    if not found:
        return {"postscript": postscript, "family": None, "office": None}
    return {"postscript": postscript, "family": found[0]["family"], "office": any(f["office"] for f in found)}


def per_char(script: str, measured: list[float | None], installed: list[dict]) -> dict[str, list[dict]]:
    """Per character, the faces whose advance for it matches: where the three characters part,
    PowerPoint fell back character by character."""
    out = {}
    for ch, m in zip(CASES["scripts"][script]["chars"], measured):
        found, seen = [], set()
        for face in installed:
            if m is not None and ch in face["advances"] and abs(face["advances"][ch] - m) <= TOLERANCE:
                key = (face["family"], face["office"])
                if key not in seen:
                    seen.add(key)
                    found.append({"family": face["family"], "office": face["office"]})
        out[ch] = found
    return out


def main() -> int:
    logging.getLogger("fontTools").setLevel(logging.ERROR)
    every = cases()
    shapes = "".join(box(k, name, case) for k, (name, case) in enumerate(every.items()))
    deck = tp.deck(tp.slide(shapes))
    widths: dict[str, dict[str, tuple[float, float]]] = {}
    with oracle.session() as ppt:
        for theme, data in (("scripts", deck), ("bare", bare(deck))):
            done = ppt.run_script(tp.DUMP, data, name=f"glyph-fallback-{theme}", tag="model", suffix=".txt",
                                  timeout=600)
            if not done:
                print(theme, done.outcome, done.detail)
                return 1
            got = {}
            for row in done.path.read_text().splitlines():
                f = row.split("\t")
                if f[0] == "shape" and len(f) > 8:
                    try:
                        got[f[1]] = (float(f[-2].replace(",", ".")), float(f[-1].replace(",", ".")))
                    except ValueError:
                        got[f[1]] = None
            widths[theme] = got
        pdf_faces: dict[str, list[str] | str] = {}
        for theme in widths:
            for script, spec in CASES["scripts"].items():
                for lang in spec["langs"]:
                    for run in CASES["runs"]:
                        case = {"script": script, "char": spec["chars"], "lang": lang, "run": run, "count": 1}
                        data = tp.deck(tp.slide(box(0, "case", case)))
                        data = bare(data) if theme == "bare" else data
                        pdf = ppt.export_pdf(data, name=f"glyph-fallback-{theme}-{script}-{lang}-{run}")
                        pdf_faces[f"{theme}/{script}/{lang}/{run}"] = (
                            drawn_with(pdf.path, spec["chars"]) if pdf else f"{pdf.outcome}: {pdf.detail}")
    installed = faces()
    calibri = [f for f in installed if f["family"] == "Calibri"]
    result: dict[str, dict] = {}
    full, half = CASES["repeat"], CASES["repeat"] // 2
    for theme, got in widths.items():
        for name, case in every.items():
            script, lang, run, i, count = name.split("/")
            if int(count) != full:
                continue
            key = f"{theme}/{script}/{lang}/{run}"
            row = result.setdefault(key, {"theme": theme, "script": script, "lang": lang, "run": run,
                                          "chars": CASES["scripts"][script]["chars"], "advances_em": []})
            a, b = got.get(name), got.get(f"{script}/{lang}/{run}/{i}/{half}")
            if a is None or b is None:
                row["advances_em"].append(None)
                continue
            row["advances_em"].append(round((a[0] - b[0]) / (full - half) / CASES["size_pt"], 4))
    for row in result.values():
        row["pdf_faces"] = pdf_faces.get(f"{row['theme']}/{row['script']}/{row['lang']}/{row['run']}")
        row["drawn_with"] = [shipped_by(name, installed) for name in (row["pdf_faces"] or [])] \
            if isinstance(row["pdf_faces"], list) else row["pdf_faces"]
        row["faces"] = pinned(row["script"], row["advances_em"], installed)[:8]
        if not row["faces"]:
            row["per_char"] = {ch: fs[:5] for ch, fs in per_char(row["script"], row["advances_em"], installed).items()}
        latin = CASES["scripts"][row["script"]]["latin"]
        own = [f for f in installed if f["family"] == latin]
        row["latin_has"] = bool(own) and all(ch in own[0]["advances"] for ch in row["chars"])
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    record = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/glyph_fallback_probe.py.",
              "emoji": EMOJI,
              "powerpoint": version, "date": date.today().isoformat(), "tolerance_em": TOLERANCE,
              "calibri_files": sorted({f["file"] for f in calibri}), "cases": result}
    (tp.OBSERVATIONS / "glyph-fallback.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    for key, row in result.items():
        names = ", ".join(f"{f['family']}{'' if f['office'] else ' (macOS)'}" for f in row["faces"][:4]) or (
            "per char: " + " | ".join(f"{ch} " + ",".join(f["family"] for f in fs[:3])
                                      for ch, fs in row.get("per_char", {}).items()))
        print(f"{key:36} {row['advances_em']} -> {names}  PDF {row['pdf_faces']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
