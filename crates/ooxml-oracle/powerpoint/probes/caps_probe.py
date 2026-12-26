#!/usr/bin/env python3
"""How PowerPoint draws ``a:rPr/@cap`` (``all``, ``small``; round 79, decision
text-caps-2026-12-26): which letters it draws, small capitals' size and how that is rounded (under a
stored ``fontScale`` and as superscript too), kerning, spacing, marks and line height, where a line
ends, and which layers' ``cap`` reaches a run.

Made-up decks from the frozen ``sample.pptx``, one text box a case, exported as PDF (each letter
drawn, its place, and each text show's size) and shown in PowerPoint's window: ``rows`` are the
captured window's ink over each letter, points from the box's top (the screen is the reference).
``wrap`` asks the object model for the lines of a text in boxes of many widths: it answers with the
text as typed.

    python crates/ooxml-oracle/powerpoint/probes/caps_probe.py [CASE ...]

writes crates/ooxml-oracle/powerpoint/observations/text-caps.json.
"""

from __future__ import annotations

import io
import json
import re
import statistics
import sys
import time
import zipfile
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import justify_probe as jp  # noqa: E402
import oracle  # noqa: E402
import spacing_probe as sp  # noqa: E402
import superscript_probe as su  # noqa: E402
import text_probe as tp  # noqa: E402
import word_runs_probe as wr  # noqa: E402

SIZES = [*range(1, 33), 36, 40, 44, 54, 60, 10.5, 11.5, 12.7, 14.4, 15.6, 18.7, 20.5]
SCALED = [(24, 92.5), (20, 92.5), (18, 70), (28, 62.5), (32, 77.5), (16, 85), (40, 47.5), (11, 90), (44, 25), (13, 55)]
ARIAL = ("Arial", "Yu Gothic", "en-US")
TURKISH = ("Arial", "Yu Gothic", "tr-TR")
#: letters whose capital is another count, none, or told by the language
LETTERS = {
    "sharp-s": ("stra\u00dfe", ARIAL), "sharp-s-de": ("stra\u00dfe", ("Arial", "Yu Gothic", "de-DE")),
    "n-apostrophe": ("a\u0149b", ARIAL), "ligature-fi": ("a\ufb01b", jp.LATIN), "ligature-ffi": ("a\ufb03b", jp.LATIN),
    "j-caron": ("a\u01f0b", ARIAL), "dz": ("a\u01c6b", ARIAL), "dz-title": ("a\u01c5b", ARIAL), "ij": ("a\u0133b", ARIAL),
    "greek": ("\u03bf\u03b4\u03cc\u03c2 \u03ac\u03ad\u03ae\u03af\u03c9", ARIAL),
    "greek-el": ("\u03bf\u03b4\u03cc\u03c2 \u03ac\u03ad\u03ae\u03af\u03c9", ("Arial", "Yu Gothic", "el-GR")),
    "greek-dialytika": ("\u0390\u03b0\u03ca", ARIAL), "greek-iota": ("a\u1fb3\u1f80b", ARIAL),
    "turkish": ("i\u0131 \u0130I", TURKISH), "dotless-en": ("i\u0131 \u0130I", ARIAL),
    "azeri": ("i\u0131", ("Arial", "Yu Gothic", "az-Latn-AZ")), "lithuanian": ("i\u0307\u0301", ("Arial", "Yu Gothic", "lt-LT")),
    "latin-1": ("\u00e0\u00e9\u00ee\u00f5\u00fc\u00ff\u00f1\u00e7\u00f8\u00e5\u00e6\u00f0\u00fe", ARIAL), "micro": ("5\u00b5m", ARIAL),
    "combining": ("e\u0301a\u0308o", ARIAL), "long-s": ("a\u017fb", ARIAL), "ordinals": ("1\u00aa 2\u00ba", ARIAL),
    "roman": ("a\u2173b", ARIAL), "circled": ("a\u24d0b", jp.JAPANESE), "cyrillic": ("\u043f\u0440\u0438\u0432\u0451\u0442", ARIAL),
    "georgian": ("\u10e5\u10d0\u10e0", ARIAL), "armenian": ("\u0561\u0587\u0562", ARIAL),
    "full-width": ("a\uff41\uff42", jp.JAPANESE), "japanese": ("\u65e5\u672cab\u8a9e", jp.JAPANESE), "arabic": ("\u0645\u0631 ab", sp.ARABIC),
    "marks": ("a1.b,(c)&d-e/f%", ARIAL), "typed": ("McDonald iPad", ARIAL),
}

#: those whose capital is more letters than one: PowerPoint for Mac draws nothing of such a run nor of any
#: shape above it, so each has a slide of its own
LONGER = ("n-apostrophe", "ligature-fi", "ligature-ffi", "j-caron", "greek-dialytika", "greek-iota")


def run(text: str, cap: str | None, size: float = 36, script=ARIAL, extra: str = "", inside: str = "", spc=None) -> str:
    return sp.run(text, spc, script, size, extra + ("" if cap is None else f' cap="{cap}"'), inside)


def cases() -> dict:
    """name -> (width, height, body, paragraphs)."""
    found = {}
    for size in SIZES:
        found[f"size-{size}"] = (max(30, size * 3), size * 1.3 + 2, jp.body(), sp.p(run("Hxx", "small", size)))
    for size, scale in SCALED:
        fit = f'<a:normAutofit fontScale="{round(scale * 1000)}" lnSpcReduction="10000"/>'
        found[f"scaled-{size}@{scale}"] = (110, size * 1.3, jp.body(fit), sp.p(run("Hxx", "small", size)))
    for name, (text, script) in LETTERS.items():
        for cap in (None, "all", "small"):
            found[f"letters-{name}-{cap}"] = (215, 36, jp.body(), sp.p(run(text, cap, 24, script)))
    marks = {"underline": {"extra": ' u="sng"'}, "strike": {"extra": ' strike="sngStrike"'}, "highlight": {"inside": sp.YELLOW}}
    for name, how in marks.items():
        for cap in ("all", "small"):
            found[f"mark-{name}-{cap}"] = (300, 85, jp.body(), sp.p(run("H", None, 60) + run("H h h H", cap, 60, **how)))
        found[f"mark-{name}-small-only"] = (300, 85, jp.body(), sp.p(run("H", None, 60) + run("h h", "small", 60, **how)))
    for name, text in {"kern": "AVAva", "kern-lower": "avato", "kern-edge": "Avatar To", "kern-upper": "AVATO"}.items():
        for cap in (None, "all", "small"):
            found[f"{name}-{cap}"] = (230, 62, jp.body(), sp.p(run(text, cap, 48)))
            found[f"{name}-calibri-{cap}"] = (230, 62, jp.body(), sp.p(run(text, cap, 48, jp.LATIN)))
    for spc in (600, -300):
        for cap in (None, "all", "small"):
            found[f"spaced-{spc}-{cap}"] = (230, 50, jp.body(), sp.p(run("Hixih", cap, 36, spc=spc)))
    for base in (30000, -25000):
        for size in (36, 30, 20, 17):
            for cap in ("all", "small"):
                found[f"raised-{base}-{size}-{cap}"] = (150, 50, jp.body(), sp.p(
                    run("H", None, size) + run("Hx", cap, size, extra=f' baseline="{base}"') + run("H", None, size)))
    for cap in (None, "all", "small"):
        found[f"alone-{cap}"] = (110, 115, jp.body(), sp.p(run("hxx", cap, 40)) * 2)
        found[f"mixed-lines-{cap}"] = (110, 115, jp.body(), sp.p(run("Hxx", cap, 40)) * 2)
        found[f"vert-{cap}"] = (60, 150, jp.body(attrs='vert="vert"'), sp.p(run("Hxh", cap, 36)))
        found[f"stacked-{cap}"] = (60, 170, jp.body(attrs='vert="wordArtVert"'), sp.p(run("Hxh", cap, 36)))
        found[f"dist-{cap}"] = (300, 40, jp.body(), sp.p(run("Ab cd ef", cap, 24), "dist"))
        found[f"right-{cap}"] = (230, 40, jp.body(), sp.p(run("Hamburg hill", cap, 24), "r"))
        found[f"tab-{cap}"] = (300, 40, jp.body(), sp.p(run("Hi\thi\tx", cap, 24)))
        found[f"symbol-{cap}"] = (200, 40, jp.body(), sp.p(run("abc", cap, 24, ("Wingdings", "Yu Gothic", "en-US"))))
        for name, bullet in {"number": '<a:buFont typeface="+mj-lt"/><a:buAutoNum type="alphaLcPeriod"/>',
                             "roman": '<a:buFont typeface="+mj-lt"/><a:buAutoNum type="romanLcPeriod"/>',
                             "char": '<a:buFont typeface="Arial"/><a:buChar char="o"/>'}.items():
            found[f"bullet-{name}-{cap}"] = (200, 50, jp.body(), sp.p(run("hh", cap, 36), "l", bullet, 'marL="457200" indent="-457200"'))
        date_ = run("26 december 2026", cap, 24).replace(
            "<a:r>", '<a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="footer">').replace("</a:r>", "</a:fld>")
        found[f"field-{cap}"] = (240, 40, jp.body(), sp.p(date_))
        for other in ("list", "paragraph"):
            text = sp.p(run("Hxx", cap, 36), "l", '<a:defRPr cap="all"/>' if other == "paragraph" else "")
            found[f"{other}-all-run-{cap}"] = (110, 50, jp.body(), text)
        found[f"list-all-run-{cap}-none"] = (110, 50, jp.body(), sp.p(run("Hxx", cap or "none", 36)))
    return found


def drawn(name: str, shape: str) -> str:
    if name.startswith("list-all"):
        return shape.replace("<a:lstStyle/>", '<a:lstStyle><a:lvl1pPr><a:defRPr cap="all"/></a:lvl1pPr></a:lstStyle>')
    return shape


#: name -> (parts, lowest width, highest, step): parts are (text, cap[, look]) at 20 points
WRAPS = {
    "all": ([("Several climbers house and more", "all")], 60, 330, 2.5), "small": ([("Several climbers house and more", "small")], 60, 290, 2.5),
    "typed": ([("Several climbers house and more", None)], 60, 250, 2.5),
    "word-none-all": ([("Several climb", None), ("ers", "all"), (" house", None)], 60, 220, 4),
    "word-small-all": ([("Several climb", "small"), ("ers", "all"), (" house", "small")], 60, 240, 4),
    "small-capital": ([("aa bb McDonald iPad", "small")], 40, 220, 3), "small-kern": ([("Ava Tomato Wave", "small")], 40, 190, 3),
    "all-kern": ([("Ava Tomato Wave", "all")], 40, 210, 3),
    "all-wide": ([("An incomprehensibilities now", "all")], 20, 290, 5), "small-wide": ([("An Incomprehensibilities now", "small")], 20, 250, 5),
    "small-dash": ([("Some Well-known words", "small")], 40, 230, 4), "all-sharp-s": ([("die stra\u00dfen hier", "all")], 40, 210, 4),
    "all-ligature": ([("two \ufb01ve \ufb01sh", "all")], 20, 130, 3), "small-spaced": ([("Several Climbers house", "small", ' spc="300"')], 60, 290, 4),
    "raised-small": ([("Several climb", None), ("Ers", "small", ' baseline="30000"'), (" house", None)], 60, 220, 4),
}


def wraps(ppt, names) -> dict:
    out = {}
    for name in names:
        parts, low, high, step = WRAPS[name]
        text = sp.p("".join(run(t, cap, 20, jp.LATIN, *more) for t, cap, *more in parts))
        widths = [round(low + k * step, 2) for k in range(int((high - low) / step + 1.001))]
        shapes = "".join(tp.box(k + 2, str(w), 5 + (k % 9) * 78, 5 + (k // 9) * 40, w, 36, jp.body(), text)
                         for k, w in enumerate(widths))
        done = ppt.run_script(tp.DUMP, tp.deck(tp.slide(shapes)), name=f"caps-wrap-{name}", tag="model", suffix=".txt", timeout=400)
        if not done:
            out[name] = {"error": done.detail}
            continue
        rows = [(float(s["name"]), [line["text"] for line in s["lines"]]) for s in tp.model(done.path.read_text())]
        out[name] = {"runs": [list(part) for part in parts], "steps": wr.steps(rows)}
    return out


CAP = {"sample": {}, "master": {"master": "all"}, "layout": {"layout": "all"}, "layout small": {"layout": "small"},
       "default": {"default": "all"}, "other": {"other": "all"}, "master all, layout none": {"master": "all", "layout": "none"},
       "master small, layout all": {"master": "small", "layout": "all"}}


def layered(slide: str, master=None, layout=None, default=None, other=None) -> bytes:
    """``text_probe.deck`` with ``cap`` stated by the master's title or other style, the layout's title or
    the presentation's default text style."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(tp.deck(slide))) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as dst:
        for item in src.infolist():
            text = src.read(item.filename)
            if item.filename == "ppt/slideMasters/slideMaster1.xml":
                for style, cap in (("titleStyle", master), ("otherStyle", other)):
                    if cap:
                        text = sp.stated(text, rf"(<p:{style}>.*?<a:lvl1pPr.*?<a:defRPr)", rf'\g<1> cap="{cap}"')
            if item.filename == "ppt/presentation.xml" and default:
                text = sp.stated(text, r"(<p:defaultTextStyle>.*?<a:lvl1pPr.*?<a:defRPr)", rf'\g<1> cap="{default}"')
            if item.filename == "ppt/slideLayouts/slideLayout2.xml" and layout:
                text = sp.stated(text, r'(type="title".*?)<a:lstStyle\s*/>',
                                 rf'\g<1><a:lstStyle><a:lvl1pPr><a:defRPr cap="{layout}"/></a:lvl1pPr></a:lstStyle>')
            dst.writestr(item, text)
    return out.getvalue()


def layers(ppt) -> dict:
    """The letters drawn of a title, a text box and table cells (plain; cap on the run; on the cell's own
    list style), all typed ``Hxh``, by where ``cap`` is stated."""
    text = sp.p(sp.run("Hxh", None, ARIAL, 24))
    listed = sp.table(text).replace("<a:lstStyle/>", '<a:lstStyle><a:lvl1pPr><a:defRPr cap="all"/></a:lvl1pPr></a:lstStyle>')
    cells = [sp.table(text), sp.table(sp.p(run("Hxh", "small", 24))), listed]
    tables = "".join(t.replace('id="91"', f'id="{91 + k}"').replace('y="5080000"', f'y="{(250 + 60 * k) * 12700}"')
                     for k, t in enumerate(cells))
    out = {}
    for name, how in CAP.items():
        pdf = ppt.export_pdf(layered(tp.slide(sp.title(text) + tp.box(2, "box", 20, 200, 300, 34, jp.body(), text) + tables), **how),
                             name="caps-layers")
        rows = ["".join(c["ch"] for c in line) for line in jp.lines_of(jp.chars(pdf.path))] if pdf else [pdf.detail]
        out[name] = dict(zip(["title", "box", "cell", "cell small", "cell list style all"], rows))
    return out


def others(ppt) -> dict:
    """SmartArt laid out by PowerPoint, and a chart's title and axis, whose runs state ``cap``."""
    import chart_rules_probe as cr
    import diagram_text_styles_probe as dt

    out = {}
    for cap in ("all", "small"):
        data, new = dt.cases()[0][1], io.BytesIO()
        with zipfile.ZipFile(io.BytesIO(data)) as src, zipfile.ZipFile(new, "w", zipfile.ZIP_DEFLATED) as dst:
            for item in src.infolist():
                b = src.read(item.filename)
                if "diagrams/data" in item.filename and item.filename.endswith(".xml"):
                    b = b.replace(b"<a:rPr ", f'<a:rPr cap="{cap}" '.encode())
                dst.writestr(item, b)
        pdf = ppt.export_pdf(new.getvalue(), name="caps-smartart")
        out[f"smartart {cap}"] = {"text": tp.page_text(pdf.path), "sizes": [s["size"] for s in tp.shows(pdf.path.read_bytes())]} if pdf else pdf.detail
        part = cr.chart(cr.bar(), title="Hxh").replace('<a:r><a:rPr lang="en-US"/><a:t>Hxh', f'<a:r><a:rPr lang="en-US" sz="2400" cap="{cap}"/><a:t>Hxh')
        axis = f'<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz="2000" cap="{cap}"/></a:pPr><a:endParaRPr lang="en-US"/></a:p></c:txPr>'
        part = part.replace("<c:crossAx", axis + "<c:crossAx")
        pdf = ppt.export_pdf(cr.variant(cr.DECK.read_bytes(), part, None), name="caps-chart")
        out[f"chart {cap}"] = {"text": tp.page_text(pdf.path), "sizes": [s["size"] for s in tp.shows(pdf.path.read_bytes())]} if pdf else pdf.detail
    return out


def slides(wanted: dict) -> list[list[dict]]:
    alone = [k for k in wanted if k.startswith(tuple(f"letters-{name}-" for name in LONGER))]
    shared = {k: v for k, v in wanted.items() if k not in alone}
    return (su.slides(shared) if shared else []) + [su.slides({k: wanted[k]})[0] for k in alone]


def boxes(ppt, wanted: dict, name: str, frames: list[dict]):
    shapes = "".join(drawn(f["case"], tp.box(n + 2, f["case"], f["left"], f["top"], f["width"], f["height"], *wanted[f["case"]][2:]))
                     for n, f in enumerate(frames)).replace("BFBFBF", "F4F4F4")
    data = tp.deck(tp.slide(shapes))
    pdf = ppt.export_pdf(data, name=name)
    shot = ppt.capture_window(su.SHOW, data, name=name)
    print(name, pdf.path or pdf.detail, shot.path or shot.detail, flush=True)
    return (pdf.path, shot.path if shot else None, frames) if pdf else None


def main() -> int:
    every, asked = cases(), sys.argv[1:]
    wanted = {k: v for k, v in every.items() if not asked or any(k.startswith(a) for a in asked)}
    path = tp.OBSERVATIONS / "text-caps.json"
    kept = json.loads(path.read_text()) if path.exists() else {"cases": {}, "wrap": {}, "layers": {}, "others": {}}
    made: list = []
    # The Office lock is given back between batches.
    jobs = [lambda ppt, k=k, f=f: made.append(boxes(ppt, wanted, f"caps-{k}", f)) for k, f in enumerate(slides(wanted))]
    names = [n for n in WRAPS if not asked or "wrap" in asked or f"wrap-{n}" in asked]
    jobs += [lambda ppt, b=names[k:k + 4]: kept["wrap"].update(wraps(ppt, b)) for k in range(0, len(names), 4)]
    if not asked or "layers" in asked:
        jobs.append(lambda ppt: kept.update(layers=layers(ppt)))
    if not asked or "others" in asked:
        jobs.append(lambda ppt: kept.update(others=others(ppt)))
    for job in jobs:
        for _ in range(90):
            try:
                with oracle.session() as ppt:
                    ppt.launch("en_US", "en-US")
                    job(ppt)
                break
            except oracle.PowerPointBusy as busy:
                print(busy, flush=True)
                time.sleep(20)
        time.sleep(3)
    made = [m for m in made if m]
    origins = [sp.slide_origin(sp.blue(shot)) for _, shot, _ in made if shot]
    origin = tuple(statistics.median(v) for v in zip(*origins)) if origins else None
    for pdf, shot, frames in made:
        kept["cases"].update(su.read(pdf, shot, frames, origin))
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": " ".join(__doc__.split("\n\n")[:2]).replace("\n", " ") + " Generated by probes/caps_probe.py.",
           "decision": "text-caps-2026-12-26", "powerpoint": version, "date": date.today().isoformat(),
           "cases": {k: kept["cases"][k] for k in every if k in kept["cases"]}, "wrap": {k: kept["wrap"][k] for k in WRAPS if k in kept["wrap"]},
           "layers": kept["layers"], "others": kept["others"]}
    text = json.dumps(out, indent=1, ensure_ascii=False)
    text = re.sub(r"\[([^\[\]{}]*)\]", lambda m: "[" + re.sub(r"\s+", " ", m.group(1)).strip() + "]", text)
    path.write_text(text + "\n")
    for name in wanted:
        seen = kept["cases"].get(name, {})
        print(name, "".join(c[0] for c in seen.get("letters", [])), [s[0] for s in seen.get("shows", [])])
    print(json.dumps(out["layers"], indent=1), json.dumps(out["others"], ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
