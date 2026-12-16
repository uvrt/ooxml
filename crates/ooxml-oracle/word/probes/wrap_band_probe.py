#!/usr/bin/env python3
"""Measure where Word puts the lines around a drawing text wraps top and bottom of
(``wp:wrapTopAndBottom``) anchored in a paragraph and positioned from it
(``positionV relativeFrom="paragraph"``) -- lane p5-w9, Phase 5 F1.  A benchmark document
separates its blocks with thin rules anchored so in empty paragraphs (space before 70 and 42
twips); Word leaves about 18 pt more room there than the layout does.

Each case is one made-up document (``cases/wf_cases.py``'s A4 page, 72 pt margins, Calibri
10 pt, single line spacing, no space after) whose text paragraphs are marked ``P01``,
``P02``...: two paragraphs, the anchor paragraph (empty, or with text) holding a rectangle
``height`` pt tall at ``offset`` pt below its paragraph, an empty paragraph (space before 42
twips) or none, and two paragraphs after.  Word -- through ``oracle.py``'s machine-wide lock,
started in ``en_US`` -- exports each to PDF; every mark's baseline is read off the PDF
(pypdfium2), and the rectangle's top and bottom off its drawn path.

    python crates/ooxml-oracle/word/probes/wrap_band_probe.py
    # writes crates/ooxml-oracle/word/observations/wrap-band-word.json
    python crates/ooxml-oracle/word/probes/wrap_band_probe.py --freeze
    # writes each case's document (no Word) to
    # crates/ooxml-oracle/tests/data/word-probes/wrap_band_probe/, which the layout's test
    # (tests/integration/word_observed/wrap_band.rs) lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "wrap-band-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "wrap_band_probe"
EMU = 12700

#: Each case: the anchor paragraph's space before (twips) and whether it has text, the
#: rectangle's offset below the paragraph and height (pt), the empty paragraph after it
#: (``None``: none; else its space before, twips), the compatibility mode (``None``: none
#: written), the rectangle's distT/distB (pt) and whether it is written as the benchmark's
#: rule (``mc:AlternateContent``, a custom-geometry line) rather than a plain rectangle.
CASES: dict[str, dict] = {}


def case(name: str, *, before: int = 0, text: bool = False, offset: float = 17.0, height: float = 1.0,
         empty: int | None = 42, mode: int | None = 15, dist: float = 0.0, rule: bool = False,
         line: int = 240, rule_kind: str = "auto", size: int = 20, after: int = 0, long: int = 0,
         stack: bool = False, columns: bool = False) -> None:
    CASES[name] = dict(before=before, text=text, offset=offset, height=height, empty=empty, mode=mode,
                       dist=dist, rule=rule, line=line, rule_kind=rule_kind, size=size, after=after, long=long,
                       stack=stack, columns=columns)


# The benchmark's shape, then one thing changed at a time.
case("bench", before=70, rule=True)
case("bench_plain", before=70)
case("before0", before=0)
case("before0_off0", offset=0)
case("before0_off6", offset=6)
case("before0_off12", offset=12)
case("before0_off30", offset=30)
case("before0_off60", offset=60)
case("before140_off0", before=140, offset=0)
case("before140_off30", before=140, offset=30)
case("text_off17", text=True)
case("text_off0", text=True, offset=0)
case("text_off30", text=True, offset=30)
case("text70_off17", text=True, before=70)
case("no_empty", before=70, empty=None)
case("no_empty_off30", before=70, offset=30, empty=None)
case("tall", before=70, height=20)
case("dist", before=70, dist=6)
case("mode14", before=70, mode=14)
case("mode_none", before=70, mode=None)
case("exact", before=70, line=300, rule_kind="exact")
case("big_mark", before=70, size=40)
# Only the space before of the paragraph after reaches into the band.
case("before_only", offset=15, empty=240)
case("before_only14", offset=15, empty=240, mode=14)
# The band in the anchor paragraph's space after.
case("after_only", offset=14, after=240, empty=None)
case("after_only14", offset=14, after=240, empty=None, mode=14)
# The band in the space before of the paragraph after one with space after: what of the two
# goes below it.
case("prev_after", offset=19, after=120)
# The band across the second line of a paragraph of several, which has space before.
case("mid_para", offset=36, empty=None, long=120)
case("first_line", offset=24, empty=None, long=120)
# A drawing higher on the page pushes the text down; the benchmark's drawing below it is
# positioned from where its paragraph then is; with a section of two columns after or not.
case("stacked", before=70, stack=True)
case("stacked_columns", before=70, stack=True, columns=True)


def drawing(c: dict, number: int = 5) -> str:
    """The rectangle (or the benchmark's rule), wrapped top and bottom, ``offset`` pt below its
    paragraph and 7 pt right of its column."""
    cx, cy = round(400 * EMU), round(c["height"] * EMU)
    dist = round(c["dist"] * EMU)
    if c["rule"]:
        geometry = (f'<a:custGeom><a:rect b="b" l="l" r="r" t="t"/><a:pathLst><a:path w="{cx}" h="120000">'
                    f'<a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="{cx}" y="0"/></a:lnTo></a:path>'
                    '</a:pathLst></a:custGeom><a:noFill/><a:ln w="11175"><a:solidFill><a:srgbClr val="000000"/>'
                    '</a:solidFill><a:prstDash val="dash"/></a:ln>')
    else:
        geometry = ('<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="C00000"/>'
                    '</a:solidFill><a:ln><a:noFill/></a:ln>')
    graphic = (f'<a:graphic><a:graphicData uri="{wf.WPS_URI}"><wps:wsp><wps:cNvSpPr/><wps:spPr>'
               f'<a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm>{geometry}</wps:spPr>'
               '<wps:bodyPr anchor="ctr"><a:noAutofit/></wps:bodyPr></wps:wsp></a:graphicData></a:graphic>')
    frame = (f'<wp:anchor distT="{dist}" distB="{dist}" distL="0" distR="0" simplePos="0" relativeHeight="2" '
             'behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>'
             f'<wp:positionH relativeFrom="column"><wp:posOffset>88900</wp:posOffset></wp:positionH>'
             f'<wp:positionV relativeFrom="paragraph"><wp:posOffset>{round(c["offset"] * EMU)}</wp:posOffset>'
             f'</wp:positionV><wp:extent cx="{cx}" cy="{cy}"/><wp:effectExtent l="0" t="0" r="0" b="0"/>'
             f'<wp:wrapTopAndBottom distT="{dist}" distB="{dist}"/><wp:docPr id="{number}" name="Rule {number}"/>'
             f'<wp:cNvGraphicFramePr/>{graphic}</wp:anchor>')
    if c["rule"]:
        return ('<w:r><mc:AlternateContent><mc:Choice Requires="wps"><w:drawing>' + frame
                + '</w:drawing></mc:Choice><mc:Fallback/></mc:AlternateContent></w:r>')
    return f"<w:r><w:drawing>{frame}</w:drawing></w:r>"


LONG = ("P04 " + "words of a long paragraph that runs over several lines of the column " * 4).strip()
TWO_COLUMNS = ('<w:p><w:pPr><w:sectPr><w:type w:val="nextPage"/><w:pgSz w:w="11906" w:h="16838"/>'
               '<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" '
               'w:footer="708" w:gutter="0"/></w:sectPr></w:pPr></w:p>')
COLUMNS_SECTION = ('<w:sectPr><w:type w:val="nextPage"/><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" '
                   'w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/>'
                   '<w:cols w:num="2" w:space="708"/></w:sectPr>')


def body(c: dict) -> str:
    rpr = f'<w:sz w:val="{c["size"]}"/><w:szCs w:val="{c["size"]}"/>'
    base = '<w:rPr><w:sz w:val="20"/><w:szCs w:val="20"/></w:rPr>'

    def ppr(before: int, mark: str = base) -> str:
        return (f'<w:spacing w:before="{before}" w:after="0" w:line="{c["line"]}" w:lineRule="{c["rule_kind"]}"/>'
                + mark)

    def text(mark: str, before: int = 0) -> str:
        return (f'<w:p><w:pPr>{ppr(before)}</w:pPr><w:r>{base}<w:t xml:space="preserve">{mark} '
                'text of the paragraph</w:t></w:r></w:p>')

    anchor_text = (f'<w:r>{base}<w:t xml:space="preserve">P03 anchor paragraph</w:t></w:r>' if c["text"] else "")
    anchor_ppr = ppr(c["before"], f"<w:rPr>{rpr}</w:rPr>")
    if c["after"]:
        anchor_ppr = anchor_ppr.replace('w:after="0"', f'w:after="{c["after"]}"')
    anchor = f'<w:p><w:pPr>{anchor_ppr}</w:pPr>{anchor_text}{drawing(c)}</w:p>'
    empty = "" if c["empty"] is None else f'<w:p><w:pPr>{ppr(c["empty"], f"<w:rPr>{rpr}</w:rPr>")}</w:pPr></w:p>'
    if c["long"]:
        after = (f'<w:p><w:pPr>{ppr(c["long"])}</w:pPr><w:r>{base}<w:t xml:space="preserve">{LONG}</w:t></w:r></w:p>'
                 + text("P05"))
    else:
        after = text("P04", 1) + text("P05")
    head = text("P01") + text("P02")
    if c["stack"]:
        # A first drawing, 20 pt tall, 6 pt below an empty paragraph's top: the text after it
        # goes below it.
        first = dict(c, offset=6.0, height=20.0, rule=False)
        head += (f'<w:p><w:pPr>{ppr(0, f"<w:rPr>{rpr}</w:rPr>")}</w:pPr>{drawing(first, 6)}</w:p>'
                 + text("P11") + text("P12") + text("P13"))
    tail = (TWO_COLUMNS + text("P21") + text("P22")) if c["columns"] else ""
    return head + anchor + empty + after + tail


def document(c: dict) -> bytes:
    data = wf.package(body(c))
    source = zipfile.ZipFile(io.BytesIO(data))
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as out:
        for info in source.infolist():
            part = source.read(info.filename)
            if info.filename == "word/document.xml" and c["columns"]:
                part = part.replace(wf.SECTION.encode(), COLUMNS_SECTION.encode())
            if info.filename == "word/settings.xml":
                if c["mode"] is None:
                    start, end = part.index(b"<w:compat>"), part.index(b"</w:compat>") + len(b"</w:compat>")
                    part = part[:start] + part[end:]
                else:
                    part = part.replace(b'w:val="15"', f'w:val="{c["mode"]}"'.encode())
            out.writestr(info, part)
    return buffer.getvalue()


def measure(pdf: Path) -> dict:
    """Each mark's baseline (pt from the page's top, ``Pnn``: [page, baseline]) and every filled
    or stroked path's top and bottom on page 1."""
    import pypdfium2
    import pypdfium2.raw as raw
    import ctypes

    doc = pypdfium2.PdfDocument(str(pdf))
    marks: dict = {}
    paths: list = []
    lines: list = []
    try:
        for index, page in enumerate(doc):
            height = page.get_height()
            text = page.get_textpage()
            n = text.count_chars()
            chars = [text.get_text_range(i, 1) for i in range(n)]
            baselines = set()
            for i in range(n):
                if chars[i].strip():
                    x, y = ctypes.c_double(), ctypes.c_double()
                    raw.FPDFText_GetCharOrigin(text.raw, i, x, y)
                    baselines.add(round(height - y.value, 2))
            lines.extend([index, b] for b in sorted(baselines))
            for i in range(n - 2):
                if chars[i] == "P" and chars[i + 1].isdigit() and chars[i + 2].isdigit():
                    x, y = ctypes.c_double(), ctypes.c_double()
                    raw.FPDFText_GetCharOrigin(text.raw, i, x, y)
                    marks[chars[i] + chars[i + 1] + chars[i + 2]] = [index, round(height - y.value, 3)]
            if index == 0:
                for obj in page.get_objects():
                    if obj.type == raw.FPDF_PAGEOBJ_PATH:
                        left, bottom, right, top = obj.get_bounds()
                        paths.append([round(height - top, 3), round(height - bottom, 3), round(right - left, 3)])
    finally:
        doc.close()
    return {"marks": marks, "paths": paths, "lines": lines}


def freeze() -> int:
    FROZEN.mkdir(parents=True, exist_ok=True)
    for name, c in CASES.items():
        (FROZEN / f"{name}.docx").write_bytes(document(c))
    print("froze", FROZEN)
    return 0


def main() -> int:
    if "--freeze" in sys.argv[1:]:
        return freeze()
    observed: dict = {
        "_about": "Where Word puts the lines around a drawing wrapped top and bottom, anchored in a paragraph and "
                  "positioned from it: per case its settings and, from Word's PDF, each mark's [page, baseline] in pt "
                  "from the page's top and each drawn path's [top, bottom, width] on page 1, and every line's [page, baseline]. Regenerate with "
                  "crates/ooxml-oracle/word/probes/wrap_band_probe.py.",
        "cases": {},
    }
    with oracle.session(locale="en_US") as word:
        observed["word"] = "Word for Mac, en_US"
        for name, c in CASES.items():
            result = word.export_pdf(document(c), name=f"wrap-band-{name}")
            if not result:
                print(name, "failed:", result.outcome, result.detail, flush=True)
                observed["cases"][name] = {"case": c, "failed": True}
                continue
            observed["cases"][name] = {"case": c, **measure(result.path)}
            print(name, observed["cases"][name]["marks"], flush=True)
    OBSERVATIONS.write_text(wf.compact_json(observed) + "\n")
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
