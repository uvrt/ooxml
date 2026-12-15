#!/usr/bin/env python3
"""Measure where Word keeps the space HTML-style autospacing makes (``w:beforeAutospacing``,
``w:afterAutospacing``: 14 pt), in table cells and beside them (lane p5-w2, Phase 5 F1
cause 2).  Lane p5-w1's page-count study found a document whose cells' paragraphs are all
autospaced laid out three pages long where Word lays out one: the layout kept the 14 pt at
every cell's edges.

Each case is one made-up document (``cases/wf_cases.py``'s page and styles) whose
paragraphs are marked ``P01``, ``P02``...: some autospaced on one side or both.  The case is
written once with the autospacing (``auto``) and once per candidate rule, each a twin with
no autospacing where every autospaced side is written out as the space the rule gives it:
14 pt (280 twips), nothing, or the space the paragraph states beside its autospacing
(``w:before``/``w:after``, 100 twips here).  Word -- through ``oracle.py``'s machine-wide
lock, started in ``en_US`` -- exports each to PDF; every character's box on every page is
read off the PDF (pypdfium2).  The rules whose twin Word draws like the ``auto`` document (to
0.01 pt) are how Word spaced it.  Each autospaced side is a site: in a cell or not, the
first or last block of its cell (or of the document) on that side, a table next to it on that
side.

    python crates/ooxml-oracle/word/probes/cell_autospacing_probe.py
    # writes crates/ooxml-oracle/word/observations/cell-autospacing-word.json
    python crates/ooxml-oracle/word/probes/cell_autospacing_probe.py --freeze
    # writes each case's auto document and its matched rule's twin (no Word) to
    # crates/ooxml-oracle/tests/data/word-probes/cell_autospacing_probe/, which the layout's
    # test (tests/integration/word_observed/autospacing.rs) lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from dataclasses import dataclass
from pathlib import Path
from typing import Callable

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "cell-autospacing-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "cell_autospacing_probe"
#: What an autospaced side makes, twips.
AUTO = 280
#: The space a paragraph states beside its autospacing, twips.
WRITTEN = 100
#: Within this, in points, two characters' boxes are drawn alike.
SAME = 0.01


@dataclass(frozen=True)
class Site:
    """One autospaced side of a paragraph."""
    side: str            # "before" or "after"
    cell: bool           # in a table cell
    edge: bool           # nothing before it (after it) in its cell, or in the document
    table: bool          # a table right next to it on that side


#: The candidate rules: the space each gives a site, twips.
RULES: dict[str, Callable[[Site], int]] = {
    "kept": lambda s: AUTO,
    "written": lambda s: WRITTEN,
    "cell_edges_none": lambda s: 0 if s.cell and s.edge else AUTO,
    "cell_edges_written": lambda s: WRITTEN if s.cell and s.edge else AUTO,
    "cell_first_none": lambda s: 0 if s.cell and s.edge and s.side == "before" else AUTO,
    "cell_last_none": lambda s: 0 if s.cell and s.edge and s.side == "after" else AUTO,
    "cell_all_none": lambda s: 0 if s.cell else AUTO,
    "cell_edges_tables_none": lambda s: 0 if (s.cell and s.edge) or s.table else AUTO,
    "tables_none": lambda s: 0 if s.table else AUTO,
    "table_before_none": lambda s: 0 if s.table and s.side == "after" else AUTO,
    "table_after_none": lambda s: 0 if s.table and s.side == "before" else AUTO,
    "doc_edges_none": lambda s: 0 if s.edge and not s.cell else AUTO,
    "doc_first_none": lambda s: 0 if s.edge and not s.cell and s.side == "before" else AUTO,
    "doc_first_cell_edges_none": lambda s: 0 if s.edge and (s.cell or s.side == "before") else AUTO,
}


class Doc:
    """A case's body written in one mode: ``auto`` or a rule's name."""

    def __init__(self, mode: str) -> None:
        self.mode = mode
        self.count = 0

    def p(self, *, before: bool = True, after: bool = True, cell: bool = False, first: bool = False,
          last: bool = False, table_before: bool = False, table_after: bool = False, extra: str = "",
          style: str | None = None, text: str = "text of the paragraph") -> str:
        """A paragraph ``Pnn``, autospaced on the sides asked; ``first``/``last``: nothing before
        (after) it in its cell or the document; ``table_before``/``table_after``: a table right
        before (after) it."""
        self.count += 1
        attrs = []
        for side, auto, edge, table in (("before", before, first, table_before),
                                        ("after", after, last, table_after)):
            if not auto:
                attrs.append(f'w:{side}="0"')
            elif self.mode == "auto":
                attrs.append(f'w:{side}="{WRITTEN}" w:{side}Autospacing="1"')
            else:
                value = RULES[self.mode](Site(side, cell, edge, table))
                attrs.append(f'w:{side}="{value}" w:{side}Autospacing="0"')
        pstyle = f'<w:pStyle w:val="{style}"/>' if style else ""
        spacing = f'<w:spacing {" ".join(attrs)} w:line="240" w:lineRule="auto"/>'
        return wf.para(f"P{self.count:02d} {text}", pstyle + spacing + extra)

    def styled(self, **kw) -> str:
        """A paragraph whose autospacing (both sides) its style ``Web`` holds."""
        self.count += 1
        kw.setdefault("cell", False)
        if self.mode != "auto":
            # the twin states what the rule gives, over the style's autospacing
            before = RULES[self.mode](Site("before", kw["cell"], kw.get("first", False), False))
            after = RULES[self.mode](Site("after", kw["cell"], kw.get("last", False), False))
            spacing = (f'<w:spacing w:before="{before}" w:beforeAutospacing="0" w:after="{after}" '
                       'w:afterAutospacing="0"/>')
        else:
            spacing = ""
        return wf.para(f"P{self.count:02d} styled paragraph", '<w:pStyle w:val="Web"/>' + spacing)

    def plain(self, text: str = "plain paragraph") -> str:
        return self.p(before=False, after=False, text=text)


def table(rows: list[list[str]], *, widths: int = 2, header: int = 0) -> str:
    """A table of ``rows`` (each cell's body XML), the first ``header`` rows repeated
    header rows."""
    width = 9000 // widths
    grid = "".join(f'<w:gridCol w:w="{width}"/>' for _ in range(widths))
    body = "".join(
        f"<w:tr><w:trPr>{'<w:tblHeader/>' if r < header else ''}</w:trPr>" + "".join(
            f'<w:tc><w:tcPr><w:tcW w:w="{width}" w:type="dxa"/></w:tcPr>{cell}</w:tc>' for cell in row)
        + "</w:tr>"
        for r, row in enumerate(rows))
    return (f'<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/>'
            f'<w:tblLook w:val="04A0"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{body}</w:tbl>')


def cell_paras(d: Doc, n: int, **kw) -> str:
    """``n`` autospaced paragraphs filling a cell."""
    return "".join(d.p(cell=True, first=k == 0, last=k == n - 1, **kw) for k in range(n))


def three_per_cell(d: Doc) -> str:
    return (d.plain() + table([[cell_paras(d, 3), cell_paras(d, 3)] for _ in range(2)])
            + d.plain() + d.plain())


def single_per_cell(d: Doc) -> str:
    return (d.plain() + table([[cell_paras(d, 1), cell_paras(d, 1)] for _ in range(4)])
            + d.plain() + d.plain())


def before_only(d: Doc) -> str:
    return d.plain() + table([[cell_paras(d, 3, after=False)]], widths=1) + d.plain() + d.plain()


def after_only(d: Doc) -> str:
    return d.plain() + table([[cell_paras(d, 3, before=False)]], widths=1) + d.plain() + d.plain()


def nested(d: Doc) -> str:
    outer_first = d.p(cell=True, first=True, table_after=True)
    inner = table([[cell_paras(d, 2)]], widths=1)
    outer_last = d.p(cell=True, last=True, table_before=True)
    return d.plain() + table([[outer_first + inner + outer_last]], widths=1) + d.plain() + d.plain()


def nested_only(d: Doc) -> str:
    """A cell holding only a nested table (and the paragraph mark Word needs after it)."""
    inner = table([[cell_paras(d, 2)], [cell_paras(d, 1)]], widths=1)
    return d.plain() + table([[inner + d.plain("mark")]], widths=1) + d.plain() + d.plain()


def contextual(d: Doc) -> str:
    return (d.plain() + table([[cell_paras(d, 3, extra="<w:contextualSpacing/>")]], widths=1)
            + d.plain() + d.plain())


def header_rows(d: Doc) -> str:
    return (d.plain() + table([[cell_paras(d, 2), cell_paras(d, 2)] for _ in range(3)], header=1)
            + d.plain() + d.plain())


def body_tables(d: Doc) -> str:
    plain_table = table([[d.plain("cell"), d.plain("cell")]])
    return (d.plain() + d.p() + d.p(table_after=True) + plain_table + d.p(table_before=True) + d.p()
            + d.plain())


def body_plain(d: Doc) -> str:
    return d.plain() + d.p() + d.p() + d.p() + d.plain()


def doc_edges(d: Doc) -> str:
    return d.p(first=True) + d.p() + d.p() + d.p(last=True)


def styled_cells(d: Doc) -> str:
    return (d.plain() + table([[d.styled(cell=True, first=True, last=True),
                                d.styled(cell=True, first=True, last=True)] for _ in range(4)])
            + d.plain() + d.plain())


def table_first(d: Doc) -> str:
    """The document opens with a table of autospaced cells."""
    return table([[cell_paras(d, 2), cell_paras(d, 2)] for _ in range(2)]) + d.plain() + d.plain()


WEB_STYLE = ('<w:style w:type="paragraph" w:styleId="Web"><w:name w:val="Normal (Web)"/>'
             '<w:basedOn w:val="Normal"/><w:pPr><w:spacing w:before="100" w:beforeAutospacing="1" '
             'w:after="100" w:afterAutospacing="1" w:line="240" w:lineRule="auto"/></w:pPr></w:style>')
NO_HTML = "<w:doNotUseHTMLParagraphAutoSpacing/>"

#: Each case: its body, and whether the settings turn HTML autospacing off.
CASES: dict[str, dict] = {
    "three_per_cell": {"body": three_per_cell},
    "single_per_cell": {"body": single_per_cell},
    "before_only": {"body": before_only},
    "after_only": {"body": after_only},
    "nested": {"body": nested},
    "nested_only": {"body": nested_only},
    "contextual": {"body": contextual},
    "header_rows": {"body": header_rows},
    "table_first": {"body": table_first},
    "styled_cells": {"body": styled_cells},
    "body_tables": {"body": body_tables},
    "body_plain": {"body": body_plain},
    "doc_edges": {"body": doc_edges},
    "no_html_cells": {"body": three_per_cell, "no_html": True},
    "no_html_body": {"body": body_tables, "no_html": True},
}


def document(case: dict, mode: str) -> bytes:
    data = wf.package(case["body"](Doc(mode)))
    source = zipfile.ZipFile(io.BytesIO(data))
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as out:
        for info in source.infolist():
            part = source.read(info.filename)
            if info.filename == "word/styles.xml":
                part = part.replace(b"</w:styles>", WEB_STYLE.encode() + b"</w:styles>")
            if info.filename == "word/settings.xml" and case.get("no_html"):
                part = part.replace(b"<w:compat>", b"<w:compat>" + NO_HTML.encode())
            out.writestr(info, part)
    return buffer.getvalue()


def boxes(pdf: Path) -> list[list[tuple[str, float, float, float, float]]]:
    """Every character not white space on every page: what it is and its box in pt (left,
    bottom, right, top)."""
    import pypdfium2

    pdfdoc = pypdfium2.PdfDocument(str(pdf))
    pages = []
    try:
        for page in pdfdoc:
            text = page.get_textpage()
            chars = []
            for index in range(text.count_chars()):
                ch = text.get_text_range(index, 1)
                if not ch.strip():
                    continue
                left, bottom, right, top = text.get_charbox(index)
                chars.append((ch, round(left, 3), round(bottom, 3), round(right, 3), round(top, 3)))
            pages.append(chars)
    finally:
        pdfdoc.close()
    return pages


def alike(a, b) -> bool:
    return len(a) == len(b) and all(
        len(p) == len(q) and all(x[0] == y[0] and all(abs(u - w) <= SAME for u, w in zip(x[1:], y[1:]))
                                 for x, y in zip(p, q))
        for p, q in zip(a, b))


def markers(drawn) -> list[list]:
    """Each paragraph's mark ``Pnn``: [mark, page, left, bottom] in pt, in drawing order."""
    out = []
    for page, chars in enumerate(drawn):
        for k in range(len(chars) - 2):
            if chars[k][0] == "P" and chars[k + 1][0].isdigit() and chars[k + 2][0].isdigit():
                out.append([chars[k][0] + chars[k + 1][0] + chars[k + 2][0], page,
                            chars[k][1], chars[k][2]])
    return out


#: The rule a case's twin is frozen for: the first of these Word matched.
FROZEN_RULES = ("cell_edges_none", "written", "doc_first_none")


def frozen_rule(read_as: list[str]) -> str | None:
    return next((rule for rule in FROZEN_RULES if rule in read_as), None)


def freeze(observed: dict) -> int:
    """Each case's auto document and its twin of the rule Word matched (:data:`FROZEN_RULES`)."""
    FROZEN.mkdir(parents=True, exist_ok=True)
    for name, case in CASES.items():
        rule = frozen_rule(observed["cases"][name]["read_as"])
        if rule is None:
            continue
        (FROZEN / f"{name}-auto.docx").write_bytes(document(case, "auto"))
        (FROZEN / f"{name}-{rule}.docx").write_bytes(document(case, rule))
    print("froze", FROZEN)
    return 0


def main() -> int:
    if "--freeze" in sys.argv[1:]:
        return freeze(json.loads(OBSERVATIONS.read_text()))
    observed: dict = {
        "_about": "Where Word keeps the 14 pt HTML-style autospacing makes (w:beforeAutospacing, "
                  "w:afterAutospacing), in table cells and beside them: per case, the candidate rules (each a "
                  "twin with every autospaced side written out as the space the rule gives it: 280 twips, 0, or "
                  f"the {WRITTEN} twips the paragraph states) whose PDF Word draws like the autospaced "
                  "document's (every character's box to 0.01 pt), and each paragraph's mark [mark, page, left, "
                  "bottom] in pt in the autospaced document. Regenerate with "
                  "crates/ooxml-oracle/word/probes/cell_autospacing_probe.py.",
        "rules": sorted(RULES),
        "cases": {},
    }
    with oracle.session(locale="en_US") as word:
        observed["word"] = "Word for Mac, en_US"
        for name, case in CASES.items():
            by_bytes: dict[bytes, list] = {}
            drawn: dict[str, list] = {}
            failed = False
            for mode in ["auto", *RULES]:
                data = document(case, mode)
                if data in by_bytes:
                    drawn[mode] = by_bytes[data]
                    continue
                result = word.export_pdf(data, name=f"autospacing-{name}-{mode}")
                if not result:
                    print(name, mode, "failed:", result.outcome, result.detail, flush=True)
                    failed = True
                    break
                drawn[mode] = by_bytes[data] = boxes(result.path)
            if failed:
                observed["cases"][name] = {"failed": True}
                continue
            matches = [r for r in RULES if alike(drawn["auto"], drawn[r])]
            observed["cases"][name] = {
                "read_as": matches,
                "pages": len(drawn["auto"]),
                "marks": markers(drawn["auto"]),
                "kept_marks": markers(drawn["kept"]),
            }
            print(name, "->", matches, flush=True)
    OBSERVATIONS.write_text(wf.compact_json(observed) + "\n")
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
