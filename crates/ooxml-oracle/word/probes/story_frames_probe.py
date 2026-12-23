#!/usr/bin/env python3
"""Measure where Word puts the frames (``w:framePr``) of headers and footers and the text around
them -- lane fid-pr1, Phase 5 F1.  Word positions such a frame by its anchors, gives it no height
in the story, and in compatibility mode 15 lays the story's own text beside or below it.

Each document of :data:`DOCUMENTS` is one compatibility mode's cases, a section and a page each
(A4, 72 pt margins, header and footer 36 pt from the edge, Calibri 10 pt, single line spacing, no
space after unless the case says so): its header or footer holds frames marked ``F1``, ``F2``... and
text marked ``G1``, ``G2``...  Word -- through ``oracle.py``'s machine-wide lock, started in
``en_US`` -- exports each to PDF; every line's baseline, its first and last characters' x and its
characters are read off the PDF (pypdfium2).

    python crates/ooxml-oracle/word/probes/story_frames_probe.py
    # writes crates/ooxml-oracle/word/observations/story-frames-word.json
    python crates/ooxml-oracle/word/probes/story_frames_probe.py --freeze
    # writes each document (no Word) to crates/ooxml-oracle/tests/data/word-probes/story_frames_probe/,
    # which the layout's test (tests/integration/word_observed/story_frames.rs) lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import sys
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402
from make_fixtures import DECL, NS, REL, W, WML, content_types, relationships, styles  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "story-frames-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "story_frames_probe"
SIZE = '<w:rPr><w:sz w:val="20"/><w:szCs w:val="20"/></w:rPr>'


def spacing(before: int = 0, after: int = 0, line: int = 240) -> str:
    return f'<w:spacing w:before="{before}" w:after="{after}" w:line="{line}" w:lineRule="auto"/>'


def text(words: str = "", *, style: str = "", frame: str = "", borders: str = "", tabs: str = "",
         space: str = spacing(), tail: str = "") -> str:
    """A paragraph; its properties' parts in the schema's order."""
    named = f'<w:pStyle w:val="{style}"/>' if style else ""
    run = f'<w:r>{SIZE}<w:t xml:space="preserve">{words}</w:t></w:r>' if words else ""
    return f"<w:p><w:pPr>{named}{frame}{borders}{tabs}{space}{tail}{SIZE}</w:pPr>{run}</w:p>"


def frame(words: str = "F1", **given) -> str:
    """A framed paragraph: 1 twip below the text and centred between the margins but for what
    is ``given`` (``None``: not stated); the names of :func:`text` go to it."""
    own = {k: given.pop(k) for k in ("style", "borders", "space", "tail") if k in given}
    return text(words, frame=frame_pr(**given), **own)


def frame_pr(**given) -> str:
    stated = {"wrap": "around", "vAnchor": "text", "hAnchor": "margin", "xAlign": "center", "y": 1, **given}
    return "<w:framePr " + " ".join(f'w:{k}="{v}"' for k, v in stated.items() if v is not None) + "/>"


def bare(words: str = "F1", **stated) -> str:
    """A paragraph whose frame states only ``stated``."""
    return text(words, frame="<w:framePr " + " ".join(f'w:{k}="{v}"' for k, v in stated.items()) + "/>")


def box(size: int, space: int, *sides: str) -> str:
    return "<w:pBdr>" + "".join(f'<w:{s} w:val="single" w:sz="{size}" w:space="{space}" w:color="auto"/>'
                                for s in sides or ("top", "left", "bottom", "right")) + "</w:pBdr>"


def table(widths: list[int]) -> str:
    cells = "".join(f'<w:tc><w:tcPr><w:tcW w:w="{w}" w:type="dxa"/></w:tcPr>{text(f"G{k}")}</w:tc>'
                    for k, w in enumerate(widths, 1))
    grid = "".join(f'<w:gridCol w:w="{w}"/>' for w in widths)
    return (f'<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="{sum(widths)}" w:type="dxa"/>'
            f'<w:tblLayout w:type="fixed"/><w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>'
            f"<w:tr>{cells}</w:tr></w:tbl>")


DROP = {"dropCap": "drop", "lines": 2, "hAnchor": "text", "xAlign": None, "y": None}
G = text("G1 text")
LONG = "G1 " + "words of a longer footer paragraph that runs over more than one line of the text column " * 2
RIGHT = {"xAlign": "right"}
LEFT = {"xAlign": "left"}


def header(xml: str) -> tuple[str, str]:
    return "header", xml


def footer(xml: str) -> tuple[str, str]:
    return "footer", xml


#: What makes a paragraph a frame, and what does not.
WHICH = {
    "reset": header(bare(w=0, hSpace=0, vSpace=0, wrap="auto", vAnchor="margin", hAnchor="text", xAlign="left",
                         yAlign="inline") + G),
    "only_vpage": header(bare(vAnchor="page") + G),
    "only_vtext": header(bare(vAnchor="text") + G),
    "only_hpage": header(bare(hAnchor="page") + G),
    "only_x1": header(bare(x=1) + G),
    "only_w": header(bare(w=2000) + G),
    "only_hspace": header(bare(hSpace=180) + G),
    "only_around": header(bare(wrap="around") + G),
    "style_frame": header(text("F1", style="Framed") + G),
    "style_frame_below": header(text("F1", style="FramedChild") + G),
    "style_frame_reset": header(text("F1", style="FramedReset") + G),
    "style_frame_own_reset": header(text("F1", style="Framed", frame="<w:framePr w:w=\"0\" w:wrap=\"auto\"/>") + G),
    "style_frame_full_reset": header(text("F1", style="Framed", frame='<w:framePr w:w="0" w:wrap="auto" '
                                          'w:vAnchor="margin" w:hAnchor="text" w:xAlign="left" w:y="0"/>') + G),
}
#: Of those, what mode 15 puts at the top margin, where it moves the body's text: not laid out yet.
MOVES_BODY = ("only_x1", "only_w", "only_around")
#: Where a frame goes and how wide and tall it is.
PLACES = {
    "center": footer(frame() + G),
    "right": footer(frame(**RIGHT) + G),
    "margin_x": footer(frame(xAlign=None, x=2000) + G),
    "x_over_align": header(frame(x=500) + G),
    "page_x": footer(frame(xAlign=None, x=2000, hAnchor="page") + G),
    "page_x_px": header(bare(wrap="around", vAnchor="page", hAnchor="page", x=1997, y=700) + G),
    "page_y": header(bare(wrap="around", vAnchor="page", hAnchor="page", x=6000, y=305) + G),
    "page_left": header(frame(hAnchor="page", hSpace=180, **LEFT) + G),
    "page_right": header(frame(hAnchor="page", hSpace=180, **RIGHT) + G),
    "page_center": footer(frame(hAnchor="page") + G),
    "x_neg_page": header(frame("F1 words", xAlign=None, x=-2000) + G),
    "x_over_page": header(frame("F1 words", xAlign=None, hAnchor="page", x=11800) + G),
    "y_neg": footer(frame(y=-300) + G),
    "y_neg_page": header(frame(y=-900) + G),
    "text_top": header(frame(y=None, yAlign="top") + G),
    "text_center": header(frame(y=None, yAlign="center") + G),
    "text_bottom": header(frame(y=None, yAlign="bottom") + G),
    "text_inside": header(frame(y=None, yAlign="inside") + G),
    "text_outside": header(frame(y=None, yAlign="outside") + G),
    "page_top": header(frame(vAnchor="page", y=None, yAlign="top") + G),
    "page_no_y": header(frame(vAnchor="page", y=None) + G),
    "page_bottom": footer(frame(vAnchor="page", y=None, yAlign="bottom") + G),
    "past_foot": footer(frame(vAnchor="page", y=16700) + G),
    "margin_y": header(frame(vAnchor="margin", y=-305) + G),
    "no_v_anchor": header(frame(vAnchor=None, y=-300) + G),
    "width": footer(frame(w=2000, tail='<w:jc w:val="right"/>', **RIGHT) + G),
    "auto_jc": header(frame("F1 ab", tail='<w:jc w:val="right"/>') + G),
    "auto_indent": header(frame("F1 ab", tail='<w:ind w:left="400" w:hanging="300"/>') + G),
    "two_paragraphs": header(frame("F1") + frame("F2 longer") + G),
    "two_frames": header(frame("F1 a", **RIGHT) + frame("F2 b", y=2, **LEFT) + G),
    "only_frame": header(frame()),
    "second": footer(text("G0 first", space=spacing(0, 100)) + frame(**RIGHT) + G),
    "last": footer(text("G1 text", space=spacing(0, 100)) + frame(y=100)),
}
#: The story's own text beside and below frames.
BESIDE = {
    "center_long": footer(frame() + text(LONG)),
    "right_long": footer(frame("F1 frame", **RIGHT) + text(LONG)),
    "left_text": footer(frame(**LEFT) + G),
    "left_indent": header(frame(**LEFT) + text("G1 a", tail='<w:ind w:left="400"/>') + text("G2")),
    "left_jc": header(frame(**LEFT) + text("G1 a", tail='<w:jc w:val="center"/>')),
    "hspace": footer(frame("F1 frame", hSpace=180, **LEFT) + text(LONG)),
    "vspace": footer(frame("F1 frame", vSpace=60, **RIGHT) + text(LONG)),
    "not_beside": footer(frame("F1 frame", wrap="notBeside", **RIGHT) + text(LONG)),
    "wrap_none": footer(frame("F1 frame", wrap="none", **RIGHT) + text(LONG)),
    "through": footer(frame("F1 frame", wrap="through", **RIGHT) + text(LONG)),
    "exact": footer(frame(h=600, hRule="exact") + text(LONG)),
    "at_least": footer(frame(h=600) + text(LONG)),
    "full": footer(frame("F1") + frame("F2") + G),
    "page_anchored": footer(frame("F1 frame", vAnchor="page", y=15800, **RIGHT) + text(LONG)),
    "page_anchored_full": footer(frame("F1", vAnchor="page", y=15800) + frame("F2", vAnchor="page", y=15800) + G),
    "lower": header(frame(y=300) + frame("F2", y=300) + text("G1 text", space=spacing(900)) + text("G2")),
    "empty_frame": header(frame("") + text(LONG)),
    "boxed": header(frame("F1 ab", borders=box(8, 4), **LEFT) + text(LONG)),
    "boxed_one_side": header(frame("F1 ab", borders=box(8, 4, "right"), **LEFT) + G),
    "boxed_wide": header(frame("F1", borders=box(8, 4, "top", "bottom")) +
                         frame("F2", borders=box(8, 4, "top", "bottom")) + G),
    "line_spacing": header(frame("F1 ab", space=spacing(line=360), **LEFT) + text(LONG)),
    "table_narrow": header(frame(**RIGHT) + table([1000, 1000]) + text("G9")),
    "table_wide": header(frame() + table([4500, 4500]) + text("G9")),
    "side_margin": header(bare(w=900, wrap="around", vAnchor="page", hAnchor="page", x=300, y=4000) + G),
    "over_body": header(bare(w=900, wrap="none", vAnchor="page", hAnchor="page", x=3000, y=4000) + G),
}
#: The space before of the paragraph after a frame.
SPACES = {
    "before200": header(frame(**RIGHT) + text("G1 text", space=spacing(200))),
    "before100": header(frame(**RIGHT) + text("G1 text", space=spacing(100))),
    "frame_after300": header(frame(space=spacing(0, 300), **RIGHT) + text("G1 text", space=spacing(400))),
    "two_frames400": header(frame(**RIGHT) + frame("F2", **LEFT) + text("G1 text", space=spacing(400))),
    "not_leading": header(text("G0", space=spacing(0, 200)) + frame(**RIGHT) + text("G1 text", space=spacing(400))),
    "contextual": header(frame(style="Contextual", **RIGHT) +
                         text("G1 text", style="Contextual", space=spacing(400))),
    "no_frame": header(text("G1 text", space=spacing(400))),
}
#: A drop cap in the body, which takes its style's attributes one by one too.
DROPS = {
    "drop_stated": ("body", text("D", frame=frame_pr(**DROP)) + text(LONG)),
    "drop_style": ("body", text("D", style="Dropped") + text(LONG)),
    "drop_style_and_own": ("body", text("D", style="Dropped", frame='<w:framePr w:hSpace="200"/>') + text(LONG)),
}
#: Each on an odd page, then on an even one.
SIDES = {
    f"{name}_{page}": case for name, case in {
        "margin_inside": footer(frame(xAlign="inside") + G),
        "margin_outside": footer(frame(xAlign="outside") + G),
        "page_inside": footer(frame(hAnchor="page", xAlign="inside") + G),
        "page_outside": footer(frame(hAnchor="page", xAlign="outside") + G),
        "y_page_inside": header(frame(vAnchor="page", y=None, yAlign="inside", wrap="none") + G),
        "y_page_outside": header(frame(vAnchor="page", y=None, yAlign="outside", wrap="none") + G),
    }.items() for page in ("odd", "even")
}
#: Each document: its compatibility mode (``None``: none stated) and its cases.
DOCUMENTS: dict[str, tuple[int | None, dict]] = {
    "which-15": (15, {name: case for name, case in WHICH.items() if name not in MOVES_BODY}),
    "which-14": (14, WHICH),
    "places-15": (15, PLACES),
    "places-14": (14, PLACES),
    "beside-15": (15, BESIDE),
    "beside-14": (14, BESIDE),
    "more-15": (15, {**SPACES, **SIDES}),
    "drops-15": (15, DROPS),
    **{f"refused-{name}": (15, {name: WHICH[name]}) for name in MOVES_BODY},
    "none": (None, {**{k: PLACES[k] for k in ("center", "page_no_y", "two_frames", "second")}, **SPACES,
                    **{k: BESIDE[k] for k in ("center_long", "hspace", "full", "boxed", "table_wide")}}),
}
STYLES = "".join(
    f'<w:style w:type="paragraph" w:customStyle="1" w:styleId="{key}"><w:name w:val="{key}"/>'
    f'<w:basedOn w:val="{base}"/><w:pPr>{ppr}</w:pPr></w:style>' for key, base, ppr in (
        ("Framed", "Normal", frame_pr(xAlign="right")),
        ("FramedChild", "Framed", '<w:keepNext w:val="0"/>'),
        ("FramedReset", "Framed", '<w:framePr w:w="0" w:wrap="auto"/>'),
        ("Dropped", "Normal", frame_pr(**DROP)),
        ("Contextual", "Normal", '<w:contextualSpacing/>')))


def document(mode: int | None, cases: dict) -> bytes:
    """A document of a section a case, each with its own header and footer (a ``body`` case's before its name)."""
    parts: dict[str, str] = {}
    rels = [("rId1", REL + "styles", "styles.xml", False), ("rId2", REL + "settings", "settings.xml", False)]
    types = {"word/document.xml": WML + ".document.main+xml", "word/styles.xml": WML + ".styles+xml",
             "word/settings.xml": WML + ".settings+xml"}
    body = ""
    for number, (name, (kind, xml)) in enumerate(cases.items()):
        references = ""
        for which, tag in (("header", "hdr"), ("footer", "ftr")):
            part, key = f"{which}{number}.xml", f"rId{which[0]}{number}"
            parts[f"word/{part}"] = f"{DECL}<w:{tag} {NS}>{xml if which == kind else text()}</w:{tag}>"
            types[f"word/{part}"] = WML + f".{which}+xml"
            rels.append((key, REL + which, part, False))
            references += f'<w:{which}Reference w:type="default" r:id="{key}"/>'
        section = (f'<w:sectPr>{references}<w:type w:val="nextPage"/><w:pgSz w:w="11906" w:h="16838"/>'
                   '<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" '
                   'w:footer="720" w:gutter="0"/></w:sectPr>')
        last = number + 1 == len(cases)
        body += (xml if kind == "body" else "") + text(f"Case {name}") + (section if last else f"<w:p><w:pPr>{spacing()}{section}</w:pPr></w:p>")
    compat = "" if mode is None else (
        '<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" '
        f'w:val="{mode}"/></w:compat>')
    parts["word/document.xml"] = f"{DECL}<w:document {NS}><w:body>{body}</w:body></w:document>"
    parts["word/styles.xml"] = styles().replace("</w:styles>", STYLES + "</w:styles>")
    parts["word/settings.xml"] = (f'{DECL}<w:settings xmlns:w="{W}"><w:defaultTabStop w:val="708"/>{compat}'
                                  "</w:settings>")
    parts["word/_rels/document.xml.rels"] = relationships(rels)
    parts["_rels/.rels"] = relationships([("rId1", REL + "officeDocument", "word/document.xml", False)])
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as archive:
        for name, data in {"[Content_Types].xml": content_types(types), **parts}.items():
            info = zipfile.ZipInfo(name, date_time=(2026, 12, 22, 12, 0, 0))
            archive.writestr(info, data, zipfile.ZIP_DEFLATED)
    return buffer.getvalue()


def measure(pdf: Path) -> list:
    """Per page its lines: baseline (px of 300 dpi from the page's top, Word's unit), the first
    and last characters' x (pt) and the characters, spaces left out."""
    import ctypes

    import pypdfium2
    import pypdfium2.raw as raw

    pages = []
    doc = pypdfium2.PdfDocument(str(pdf))
    try:
        for page in doc:
            height, words = page.get_height(), page.get_textpage()
            lines: dict[int, list] = {}
            for i in range(words.count_chars()):
                character = words.get_text_range(i, 1)
                if not character.strip() or character == "\ufffe":
                    continue
                x, y = ctypes.c_double(), ctypes.c_double()
                raw.FPDFText_GetCharOrigin(words.raw, i, x, y)
                lines.setdefault(round((height - y.value) * 300 / 72), []).append((round(x.value, 2), character))
            pages.append([[baseline, min(row)[0], max(row)[0], "".join(c for _, c in sorted(row))]
                          for baseline, row in sorted(lines.items())])
    finally:
        doc.close()
    return pages


def main() -> int:
    if "--freeze" in sys.argv[1:]:
        FROZEN.mkdir(parents=True, exist_ok=True)
        for name, (mode, cases) in DOCUMENTS.items():
            (FROZEN / f"{name}.docx").write_bytes(document(mode, cases))
        print("froze", FROZEN)
        return 0
    observed: dict = {
        "_about": "Where Word puts the frames (w:framePr) of headers and footers and the text around them: per "
                  "document its compatibility mode and, page by page, the case and, from Word's PDF, each line's "
                  "[baseline in px of 300 dpi from the page's top, first character's x, last character's x (pt), "
                  "characters without spaces]. Regenerate with crates/ooxml-oracle/word/probes/story_frames_probe.py.",
        "word": "Word for Mac, en_US",
        "documents": {},
    }
    with oracle.session(locale="en_US") as word:
        for name, (mode, cases) in DOCUMENTS.items():
            result = word.export_pdf(document(mode, cases), name=f"story-frames-{name}")
            if not result:
                print(name, "failed:", result.outcome, result.detail, flush=True)
                return 1
            pages = measure(result.path)
            if len(pages) != len(cases):
                print(name, f"{len(pages)} pages for {len(cases)} cases", flush=True)
                return 1
            observed["documents"][name] = {"mode": mode, "pages": dict(zip(cases, pages))}
            print(name, "ok", flush=True)
    OBSERVATIONS.write_text(wf.compact_json(observed) + "\n")
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
