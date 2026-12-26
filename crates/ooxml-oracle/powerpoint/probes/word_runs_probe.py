#!/usr/bin/env python3
"""Where PowerPoint ends a line in a word that changes run (round 79, decision
text-word-across-runs-2026-12-26).

Made-up decks from the frozen ``sample.pptx``: a case is one text in boxes of many widths, once
in the runs given (``cut``) and, where the runs differ in nothing that has a width (their colour
alone, or an empty run), once more in one run (``whole``). PowerPoint's object model answers each
box's lines (``text_probe.DUMP``, a table's cell as well). ``steps`` are the widths, points, at
which the lines change; ``same`` says whether ``cut`` and ``whole`` have the same lines in every
box, and ``differs`` where they do not.

``kerning`` exports letters that kern, in one run and in several, as PDF: each letter's place.

    python crates/ooxml-oracle/powerpoint/probes/word_runs_probe.py [CASE ...]

writes crates/ooxml-oracle/powerpoint/observations/text-word-across-runs.json.
"""

from __future__ import annotations

import json
import re
import sys
import time
from datetime import date
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import justify_probe as jp  # noqa: E402
import oracle  # noqa: E402
import spacing_probe as sp  # noqa: E402
import text_probe as tp  # noqa: E402

SIZE = 20
#: what a run's letters stand for: (attributes of a:rPr, size, script); ``c`` is another colour alone
LOOKS = {"": ("", SIZE, jp.LATIN), "c": ("", SIZE, jp.LATIN), "b": (' b="1"', SIZE, jp.LATIN),
         "big": ("", 32, jp.LATIN), "small": ("", 12, jp.LATIN), "up": (' baseline="30000"', SIZE, jp.LATIN),
         "wide": (' spc="600"', SIZE, jp.LATIN), "ja": ("", SIZE, ("Yu Gothic", "Yu Gothic", "ja-JP")),
         "ja-c": ("", SIZE, ("Yu Gothic", "Yu Gothic", "ja-JP")),
         "ko": ("", SIZE, ("Malgun Gothic", "Malgun Gothic", "ko-KR")),
         "ko-c": ("", SIZE, ("Malgun Gothic", "Malgun Gothic", "ko-KR")),
         "th": ("", SIZE, jp.THAI), "th-c": ("", SIZE, jp.THAI)}
BR, FIELD = "<br>", "<field>"


def made(text: str, look: str) -> str:
    extra, size, script = LOOKS[look]
    if text == BR:
        return '<a:br><a:rPr lang="en-US" sz="2000" dirty="0"/></a:br>'
    if text == FIELD:
        run = jp.run("1", script, size, extra)
        return run.replace("<a:r>", '<a:fld id="{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}" type="slidenum">').replace(
            "</a:r>", "</a:fld>")
    run = jp.run(text, script, size, extra)
    return run.replace("000000", "C00000", 1) if look.endswith("c") else run


#: name -> (parts, lowest width, highest, step[, how]): how: "table", "just", "fit", "bullet", "indent"
CASES = {
    # the runs differ in colour alone: one run is the control
    "plain": ([("Several climbers", ""), ("house", "c"), (" and more", "")], 60, 240, 6),
    "bracket": ([("Several climb(", ""), ("ers)", "c"), (" and more", "")], 60, 240, 6),
    "three": ([("Some un", ""), ("break", "c"), ("able words", "")], 60, 190, 5),
    "empty-between": ([("Several climbers", ""), ("", "c"), ("house and more", "")], 60, 240, 6),
    "word-first": ([("climbers", ""), ("house and more", "c")], 60, 190, 5),
    "space-ends-run": ([("Several ", ""), ("climbers", "c"), (" house", "")], 60, 200, 6),
    "space-alone": ([("Several climbers", ""), (" ", "c"), ("house", "")], 60, 200, 6),
    "spaces-cut": ([("Several climbers ", ""), (" house", "c")], 60, 210, 6),
    "nbsp": ([("Several climbers\u00a0", ""), ("house", "c")], 60, 210, 6),
    "too-wide": ([("Incomprehen", ""), ("sibilities", "c"), (" now", "")], 12, 200, 6),
    "too-wide-three": ([("Incom", ""), ("prehen", "c"), ("sibilities", ""), (" now", "")], 12, 200, 6),
    "too-wide-after": ([("An incomprehen", ""), ("sibilities", "c"), (" now", "")], 12, 220, 6),
    "too-wide-letters": ([("a", ""), ("b", "c"), ("cdefghijkl", ""), ("m", "c"), ("n", "")], 8, 130, 4),
    "dash-ends": ([("Some well-", ""), ("known", "c"), (" words", "")], 40, 190, 5),
    "dash-starts": ([("Some well", ""), ("-known", "c"), (" words", "")], 40, 190, 5),
    "dash-alone": ([("Some well", ""), ("-", "c"), ("known words", "")], 40, 190, 5),
    "dash-en": ([("pages 1914", ""), ("\u2013", "c"), ("1918", ""), (" on", "")], 40, 180, 5),
    "dash-em-starts": ([("Some well", ""), ("\u2014known", "c"), (" words", "")], 40, 200, 5),
    "dash-first": ([("costs -", ""), ("12000", "c"), (" euro", "")], 30, 160, 5),
    "dashes": ([("Some well-", ""), ("-known", "c"), (" words", "")], 40, 190, 5),
    "hyphen-2010": ([("Some well\u2010", ""), ("known", "c"), (" words", "")], 40, 190, 5),
    "comma-alone": ([("Several climbers", ""), (",", "c"), (" and", "")], 60, 190, 4),
    "stop-alone": ([("Several climbers", ""), (".", "c")], 60, 160, 3),
    "number": ([("about 1,234", ""), (",567", "c"), (" units", "")], 40, 180, 5),
    "url": ([("see https://www.example", ""), (".com/path/page", "c"), (" now", "")], 40, 340, 10),
    "email": ([("to first.last", ""), ("@example", "c"), (".com", ""), (" now", "")], 40, 260, 8),
    "slash": ([("this and", ""), ("/or", "c"), (" that", "")], 40, 160, 4),
    "quote": ([("the \u201c", ""), ("climbers", "c"), ("\u201d", ""), (" are", "")], 40, 180, 5),
    "field": ([("Slides No", ""), (FIELD, "c"), ("th", ""), (" here", "")], 40, 180, 5),
    "break": ([("Several climbers", ""), (BR, ""), ("house and", "c")], 60, 200, 6),
    "tab": ([("Several", ""), ("\tclimbers", "c"), (" and", "")], 60, 240, 6),
    "table": ([("Several climbers", ""), ("house", "c"), (" and more", "")], 60, 240, 9, "table"),
    "just": ([("Several climbers", ""), ("house", "c"), (" and more", "")], 60, 240, 6, "just"),
    "fit": ([("Several climbers", ""), ("house", "c"), (" and more", "")], 40, 180, 6, "fit"),
    # other scripts
    "ja-ja": ([("日本語の文章", "ja"), ("を配置する", "ja-c")], 20, 230, 10),
    "ja-close": ([("日本語の文章", "ja"), ("。次の文", "ja-c")], 20, 210, 7),
    "ja-open": ([("日本語の「", "ja"), ("文章」を", "ja-c")], 20, 190, 7),
    "latin-ja": ([("Several words", ""), ("日本語", "ja-c"), ("more", "")], 40, 240, 6),
    "latin-ja-one": ([("abcd", "ja"), ("efgh", "ja-c"), ("日本", "ja"), ("ijkl", "ja-c")], 20, 190, 5),
    "ja-mark": ([("Several climbers", "ja"), ("。", "ja-c"), ("文", "ja")], 60, 220, 4),
    "ko": ([("한국어문장", "ko"), ("입니다", "ko-c"), (" 그리고", "ko")], 20, 240, 7),
    "ko-latin": ([("가나 Excel", "ko"), ("에서", "ko-c"), (" 그리고", "ko")], 20, 200, 6),
    "th": ([("ภาษาไทย", "th"), ("เป็นภาษา", "th-c")], 20, 170, 5),
    # hanging marks: the mark alone in its run
    "hang-ko": ([("aa abcde fghij", "ko"), (")", "ko-c"), (" end", "ko")], 100, 150, 1.5),
    "hang-ja": ([("aa abcde fghij", "ja"), (",", "ja-c"), (" end", "ja")], 100, 180, 2),
    "hang-en-ko": ([("aa abcde fghij", ""), (")", "ko"), (" end", "")], 100, 150, 1.5),
    "hang-ko-en": ([("aa abcde fghij", "ko"), (")", ""), (" end", "")], 100, 150, 1.5),
    # runs that differ in width: what the layout is compared with
    "bold": ([("Several climbers", ""), ("house", "b"), (" and more words here", "")], 60, 240, 5),
    "bold-bracket": ([("Several climb(", ""), ("ers)", "b"), (" and more words here", "")], 60, 240, 5),
    "bold-too-wide": ([("Incomprehen", ""), ("sibilities", "b"), (" now", "")], 12, 200, 5),
    "bold-dash": ([("Some well", ""), ("-known", "b"), (" words", "")], 40, 190, 5),
    "sizes": ([("Several climbers", ""), ("house", "big"), (" and more", "")], 60, 290, 7),
    "sizes-small": ([("Several climbers", "big"), ("house", "small"), (" and more", "")], 60, 330, 8),
    "sizes-too-wide": ([("Incomprehen", ""), ("sibilities", "big"), (" now", "")], 20, 240, 6),
    "raised": ([("Several climbers", ""), ("4,5,6", "up"), (";", ""), (" and more", "")], 60, 240, 5),
    "spaced": ([("Several climbers", ""), ("house", "wide"), (" and more", "")], 60, 280, 6),
    # superscripts, as in lecture slides
    "raised-note": ([("as every climber finds out", ""), ("4,5,6,7", "up"), (" when making tea.", "")], 80, 300, 5),
    "raised-energy": ([("E = mc", ""), ("2", "up"), ("; x", "")], 20, 110, 3),
    "raised-root": ([("so f(x", ""), ("n", "up"), (")/f'(x", ""), ("n", "up"), ("); then", "")], 30, 190, 5),
    # one run: a word too wide for the box
    "one-after": ([("An incomprehensibilities now", "")], 12, 220, 4),
    "one-first": ([("Incomprehensibilities now", "")], 12, 220, 4),
    "one-bullet": ([("An incomprehensibilities now", "")], 40, 250, 6, "bullet"),
    "one-bullet-first": ([("Incomprehensibilities now", "")], 40, 250, 6, "bullet"),
    "one-indent": ([("An incomprehensibilities now", "")], 50, 250, 6, "indent"),
    "one-indent-first": ([("Incomprehensibilities now", "")], 50, 250, 6, "indent"),
    "one-table": ([("An incomprehensibilities now", "")], 30, 200, 10, "table"),
    "one-fit": ([("An incomprehensibilities now", "")], 12, 150, 4, "fit"),
    "one-dash": ([("An incomprehensible-incomprehensibility now", "")], 30, 200, 6),
    "one-dash-short": ([("An in-comprehensibilities now", "")], 20, 200, 6),
    "one-dash-ends": ([("An incomprehensibili-ties now", "")], 20, 200, 6),
    "one-twice": ([("An incomprehensibilities incomprehensibilities", "")], 60, 190, 6),
    "one-break": ([("An", ""), (BR, ""), ("incomprehensibilities now", "")], 40, 190, 10),
    "one-ja": ([("日本 incomprehensibilities 語", "ja")], 40, 240, 8),
    "one-hang": ([("An incomprehensibilities) now", "ko")], 40, 240, 5),
    "spaced-first": ([("Several ", ""), ("climbers", "wide"), ("house", ""), (" and more", "")], 60, 320, 6),
}
#: (parts) whose letters kern where they meet
KERNED = {"one run": [("AVAVATo", "")], "colour": [("A", ""), ("V", "c"), ("AV", ""), ("A", "c"), ("T", ""), ("o", "c")],
          "bold": [("A", ""), ("V", "b"), ("A", "")], "bold, alone": [("A", ""), (" ", ""), ("V", "b"), (" ", ""), ("A", "")]}

#: how -> (children, attributes) of a:pPr
PARAGRAPHS = {"bullet": ('<a:buFont typeface="Arial"/><a:buChar char="•"/>', 'marL="342900" indent="-342900"'),
              "indent": ("", 'marL="127000" indent="254000"')}

DUMP = tp.DUMP.replace("set tf to text frame of sh", """if (name of sh) contains "table" then
          set tf to text frame of shape of (get cell from (table object of sh) row 1 column 1)
        else
          set tf to text frame of sh
        end if""")
WIDTHLESS = {"", "c", "ja", "ja-c", "ko", "ko-c", "th", "th-c"}


def controlled(name: str) -> bool:
    """Whether the runs of a case differ in nothing that has a width."""
    looks = {look.removesuffix("-c") if look != "c" else "" for text, look in CASES[name][0] if text != BR}
    return len(CASES[name][0]) > 1 and looks <= WIDTHLESS and len(looks) == 1 and all(t != FIELD for t, _ in CASES[name][0])


def whole(parts: list) -> list:
    out: list = []
    for text, _ in parts:
        if out and BR not in (text, out[-1][0]):
            out[-1] = (out[-1][0] + text, parts[0][1])
        else:
            out.append((text, parts[0][1]))
    return out


def widths(name: str) -> list[float]:
    low, high, step = CASES[name][1:4]
    return [round(low + k * step, 2) for k in range(int((high - low) / step + 1.001))]


def shape(number: int, name: str, parts: list, width: float, how: str) -> str:
    children, attrs = PARAGRAPHS.get(how, ("", ""))
    text = sp.p("".join(made(*part) for part in parts), "just" if how == "just" else "l", children, attrs)
    x, y = 5 + (number % 9) * 78, 5 + (number // 9) * 40
    if how == "table":
        table = sp.table(text).replace("5080000", str(round(width * 12700))).replace('x="254000"', f'x="{x * 12700}"')
        table = re.sub(r'y="\d+"', f'y="{y * 12700}"', table, count=1).replace("<a:tcPr/>", '<a:tcPr marL="0" marR="0"/>')
        return table.replace('id="91" name="table"', f'id="{number + 2}" name="{name}"')
    fit = '<a:normAutofit fontScale="70000" lnSpcReduction="10000"/>' if how == "fit" else "<a:noAutofit/>"
    return tp.box(number + 2, name, x, y, width, 36, jp.body(fit), text)


def steps(rows: list[tuple[float, list[str]]]) -> list[dict]:
    out: list[dict] = []
    for width, lines in rows:
        if not out or out[-1]["lines"] != lines:
            out.append({"from": width, "lines": lines})
        out[-1]["to"] = width
    return out


def lines(ppt, names: list[str]) -> dict:
    boxes = []
    for name in names:
        parts, how = CASES[name][0], (*CASES[name], "")[4]
        for kind, runs in [("cut", parts), *([("whole", whole(parts))] if controlled(name) else [])]:
            boxes += [(f"{name}|{kind}|{width}", runs, width, how) for width in widths(name)]
    found: dict = {}
    for start in range(0, len(boxes), 110):
        shapes = "".join(shape(k, *box) for k, box in enumerate(boxes[start:start + 110]))
        done = ppt.run_script(DUMP, tp.deck(tp.slide(shapes)), name="word-runs", tag="model", suffix=".txt", timeout=400)
        if not done:
            print(start, done.outcome, done.detail, flush=True)
            continue
        for seen in tp.model(done.path.read_text()):
            name, kind, width = seen["name"].split("|")
            found.setdefault(name, {}).setdefault(kind, []).append(
                (float(width), [line["text"].replace("\v", "\n") for line in seen["lines"]]))
        print(start, "of", len(boxes), f"{done.seconds:.0f} s", flush=True)
    out = {}
    for name, kinds in found.items():
        row = {"runs": [list(part) for part in CASES[name][0]], "how": (*CASES[name], "")[4]}
        row["steps"] = steps(kinds["cut"])
        if "whole" in kinds:
            differs = [[w, a, b] for (w, a), (_, b) in zip(kinds["cut"], kinds["whole"]) if a != b]
            row |= {"same": not differs and len(kinds["cut"]) == len(kinds["whole"]), "differs": differs}
        out[name] = row
    return out


def kerning(ppt) -> dict:
    boxes = "".join(tp.box(k + 2, name, 20, 20 + 90 * k, 600, 80, jp.body(),
                           sp.p("".join(made(*part) for part in parts)).replace('sz="2000"', 'sz="6000"'))
                    for k, (name, parts) in enumerate(KERNED.items()))
    pdf = ppt.export_pdf(tp.deck(tp.slide(boxes)), name="word-runs-kerning")
    if not pdf:
        return {"error": pdf.detail}
    rows = jp.lines_of(jp.chars(pdf.path))
    return {name: [[c["ch"], round(c["x"] - row[0]["x"], 2)] for c in row] for name, row in zip(KERNED, rows)}


def batches(names: list[str]) -> list[list[str]]:
    return [names[k:k + 6] for k in range(0, len(names), 6)]


def main() -> int:
    asked = sys.argv[1:]
    names = [name for name in CASES if not asked or name in asked]
    path = tp.OBSERVATIONS / "text-word-across-runs.json"
    kept = json.loads(path.read_text()) if path.exists() else {"cases": {}, "kerning": {}}
    # The Office lock is given back between batches.
    jobs = [lambda ppt, b=b: kept["cases"].update(lines(ppt, b)) for b in batches(names)]
    if not asked or "kerning" in asked:
        jobs.append(lambda ppt: kept.update(kerning=kerning(ppt)))
    for job in jobs:
        for _ in range(60):
            try:
                with oracle.session() as ppt:
                    ppt.launch("en_US", "en-US")
                    job(ppt)
                break
            except oracle.PowerPointBusy as busy:
                print(busy, flush=True)
                time.sleep(20)
        time.sleep(5)
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    out = {"_about": " ".join(__doc__.split("\n\n")[:2]).replace("\n", " ") + " Generated by probes/word_runs_probe.py.",
           "decision": "text-word-across-runs-2026-12-26", "powerpoint": version, "date": date.today().isoformat(),
           "size": SIZE, "cases": {k: kept["cases"][k] for k in CASES if k in kept["cases"]}, "kerning": kept["kerning"]}
    text = json.dumps(out, indent=1, ensure_ascii=False)
    text = re.sub(r"\[([^\[\]{}]*)\]", lambda m: "[" + re.sub(r"\n *", " ", m.group(1)).strip() + "]", text)
    path.write_text(text + "\n")
    for name in names:
        row = out["cases"].get(name, {})
        print(name, "same" if row.get("same") else row.get("differs", "no control"))
    print(json.dumps(out["kerning"], ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
