#!/usr/bin/env python3
"""Which punctuation PowerPoint lets hang past a line's right edge, and when (Phase 4 R2b,
``a:pPr/@hangingPunct``): smart-mailbox's bold "(적외선 모션 센서)" stays on one line 2.4 pt
wider than its box.

Per case one no-wrap-free text box (``wrap="square"``, no insets, 32 pt) whose width is the
advance of its text up to the case's punctuation mark plus half that mark's advance (hmtx of
the face PowerPoint draws it in): the mark stays on the first line only if it may hang past
the edge. Cases cross the mark (ASCII and full-width closing punctuation, opening ones as
controls), the line's script (Korean, Japanese, Chinese, Latin only), the run's language and
``hangingPunct`` (absent, ``1``, ``0``). PowerPoint's lines are read through its object model
(``text_probe.DUMP``; ``oracle.py``, its lock, the deck staged in ~). Writes
``observations/hanging-punct.json``.

    python crates/ooxml-oracle/powerpoint/probes/hanging_punct_probe.py
"""

from __future__ import annotations

import json
import sys
from datetime import date
from pathlib import Path
from xml.sax.saxutils import escape

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))
import oracle  # noqa: E402
import text_probe as tp  # noqa: E402

FONTS = Path("/Applications/Microsoft PowerPoint.app/Contents/Resources/DFonts")
#: Face -> its file in PowerPoint's fonts.
FILES = {"Calibri": "Calibri.ttf", "Malgun Gothic": "malgun.ttf", "MS Gothic": "msgothic.ttc",
         "Microsoft YaHei": "msyh.ttc", "MingLiU": "mingliu.ttc"}
SIZE = 32
EMU = 12700

#: A line's script: (Latin face, East Asian face, text before the mark, language). The
#: language is a run's ``lang``; ``"a alt b"`` adds ``altLang="b"``; ``"a then b"`` puts the
#: mark and what follows in a run of its own in ``b`` (smart-mailbox's ``)`` runs: ``en-US``
#: with ``altLang="ko-KR"``, after a ``ko-KR`` run).
LINES = {
    "korean": ("Calibri", "Malgun Gothic", "가 abcde fghij", "ko-KR"),
    "korean-hangul": ("Calibri", "Malgun Gothic", "적외선 모션 센서", "ko-KR"),
    "japanese": ("MS Gothic", "MS Gothic", "漢字漢字漢字漢字", "ja-JP"),
    "chinese-hans": ("Microsoft YaHei", "Microsoft YaHei", "汉字汉字汉字汉字", "zh-CN"),
    "chinese-hant": ("MingLiU", "MingLiU", "漢字漢字漢字漢字", "zh-TW"),
    "latin-zh-cn": ("Calibri", "Microsoft YaHei", "aa abcde fghij", "zh-CN"),
    "latin-ja": ("Calibri", "MS Gothic", "aa abcde fghij", "ja-JP"),
    "latin-en-alt-ko": ("Calibri", "Malgun Gothic", "aa abcde fghij", "en-US alt ko-KR"),
    "latin-en-alt-ja": ("Calibri", "MS Gothic", "aa abcde fghij", "en-US alt ja-JP"),
    "korean-then-en": ("Calibri", "Malgun Gothic", "적외선 모션 센서", "ko-KR then en-US"),
    "korean-then-en-alt-ko": ("Calibri", "Malgun Gothic", "적외선 모션 센서", "ko-KR then en-US alt ko-KR"),
    "latin-en-then-ko": ("Calibri", "Malgun Gothic", "aa abcde fghij", "en-US then ko-KR"),
    "latin-en": ("Calibri", "Malgun Gothic", "aa abcde fghij", "en-US"),
    "latin-ko": ("Calibri", "Malgun Gothic", "aa abcde fghij", "ko-KR"),
}
#: The marks tried at a line's edge; ``(`` and ``「`` are opening controls.
MARKS = [")", ",", ".", ":", ";", "!", "?", "'", "\"", "(",
         "）", "，", "、", "。", "」", "』", "！", "？", "「"]
HANGING = [None, "1", "0"]


def advances():
    from fontTools.ttLib import TTFont
    out = {}
    for face, name in FILES.items():
        font = TTFont(FONTS / name, fontNumber=0, lazy=True)
        cmap, hmtx, upem = font.getBestCmap(), font["hmtx"].metrics, font["head"].unitsPerEm
        out[face] = lambda ch, c=cmap, h=hmtx, u=upem: (h[c[ord(ch)]][0] / u * SIZE) if ord(ch) in c else None
    return out


def cases() -> list[dict]:
    return [{"line": line, "mark": mark, "hanging": hanging}
            for line in LINES for mark in MARKS for hanging in HANGING]


def run_xml(text: str, lang: str, latin: str, ea: str) -> str:
    lang, _, alt = lang.partition(" alt ")
    alt = f' altLang="{alt}"' if alt else ""
    return (f'<a:r><a:rPr lang="{lang}"{alt} sz="{SIZE * 100}" dirty="0">'
            f'<a:latin typeface="{latin}"/><a:ea typeface="{ea}"/></a:rPr><a:t>{escape(text)}</a:t></a:r>')


def box(i: int, case: dict, width: float) -> str:
    latin, ea, before, lang = LINES[case["line"]]
    attr = f' hangingPunct="{case["hanging"]}"' if case["hanging"] else ""
    first, _, then = lang.partition(" then ")
    after = case["mark"] + " end"
    runs = (run_xml(before, first, latin, ea) + run_xml(after, then, latin, ea) if then
            else run_xml(before + after, first, latin, ea))
    row, column = divmod(i, 3)
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{i + 2}" name="c{i}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>'
            f'<p:spPr><a:xfrm><a:off x="{(10 + 310 * column) * EMU}" y="{(10 + 90 * row) * EMU}"/>'
            f'<a:ext cx="{round(width * EMU)}" cy="{80 * EMU}"/></a:xfrm>'
            '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>'
            '<p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0"><a:noAutofit/></a:bodyPr>'
            f'<a:lstStyle/><a:p><a:pPr{attr}/>{runs}</a:p></p:txBody></p:sp>')


def main() -> int:
    adv = advances()
    every = cases()
    widths = []
    for case in every:
        latin, ea, before, _ = LINES[case["line"]]
        width = lambda ch: adv[latin](ch) if adv[latin](ch) is not None else adv[ea](ch)  # noqa: E731
        widths.append(sum(width(ch) for ch in before) + width(case["mark"]) / 2)
    result = {}
    with oracle.session() as ppt:
        # one slide per 18 cases (a 3 x 6 grid), each slide its own deck
        for start in range(0, len(every), 18):
            chunk = range(start, min(start + 18, len(every)))
            boxes = "".join(box(i - start, every[i], widths[i]) for i in chunk)
            done = ppt.run_script(tp.DUMP, tp.deck(tp.slide(boxes)), name="hanging-punct", tag="lines",
                                  suffix=".txt", timeout=300)
            if not done:
                print(done.outcome, done.detail)
                return 1
            lines: dict[str, list[str]] = {}
            shape = None
            for row in done.path.read_text().split("\n"):
                cells = row.split("\t")
                if cells[0] == "shape":
                    shape = cells[1]
                    lines[shape] = []
                elif cells[0] == "line" and shape:
                    lines[shape].append("\t".join(cells[7:]))
            for i in chunk:
                case = every[i]
                got = lines.get(f"c{i - start}", [])
                first = got[0].rstrip() if got else ""
                key = f"{case['line']}/{case['mark']}/{case['hanging'] or 'absent'}"
                result[key] = {**case, "box_pt": round(widths[i], 3), "lines": got,
                               "hangs": first.endswith(case["mark"])}
                print(f"{key:28} hangs={result[key]['hangs']!s:5} {got}")
    version = __import__("plistlib").loads(tp.APP.read_bytes()).get("CFBundleShortVersionString")
    record = {"_about": __doc__.split("\n\n")[0] + " Generated by probes/hanging_punct_probe.py.",
              "powerpoint": version, "date": date.today().isoformat(), "size_pt": SIZE,
              "lines": {k: {"latin": v[0], "ea": v[1], "before": v[2], "lang": v[3]} for k, v in LINES.items()},
              "cases": result}
    (tp.OBSERVATIONS / "hanging-punct.json").write_text(json.dumps(record, indent=1, ensure_ascii=False) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
