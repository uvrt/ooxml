#!/usr/bin/env python3
"""Measure how Word lays out hidden paragraphs (``w:vanish`` on a paragraph's mark, its runs or
both) when hidden text is not printed (lane p5-w3, Phase 5 F1 cause 3).  Lane p5-w1's
page-count study found a document whose 49 hidden paragraphs each still took a line and its
spacing in our layout, two pages more than Word.

Each case is one made-up document (``cases/wf_cases.py``'s A4 page, 72 pt margins) whose
visible paragraphs are marked ``P01``, ``P02``...; some paragraphs are hidden: the mark and
every run (``all``), the runs only (``runs``), the mark only (``mark``), an empty paragraph's
mark (``mark_empty``), through a paragraph style or a character style, or a mark under
``w:specVanish``.  The case is written once as it is (``hidden``) and once per candidate
rule, each a twin with nothing hidden where every hidden paragraph is written out as the rule
lays it out (:data:`RULES`).  Word -- through ``oracle.py``'s machine-wide lock, started in
``en_US`` -- exports each to PDF; every character's box on every page is read off the PDF
(pypdfium2).  The rules whose twin Word draws like the ``hidden`` document (to 0.01 pt) are
how Word laid it out.  Word's own settings that decide whether hidden text prints (``print
hidden text`` of its options, ``show hidden text`` of the window's view) are read and
recorded beside the cases.

    python crates/ooxml-oracle/word/probes/hidden_paragraphs_probe.py
    # writes crates/ooxml-oracle/word/observations/hidden-paragraphs-word.json
    python crates/ooxml-oracle/word/probes/hidden_paragraphs_probe.py --freeze
    # writes each case's hidden document and its matched rule's twin (no Word) to
    # crates/ooxml-oracle/tests/data/word-probes/hidden_paragraphs_probe/, which the layout's
    # test (tests/integration/word_observed/hidden.rs) lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import io
import json
import sys
import zipfile
from dataclasses import dataclass, field, replace
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402
from make_fixtures import DECL, NS, REL, W, WML, content_types, relationships, styles  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "hidden-paragraphs-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "hidden_paragraphs_probe"
#: Within this, in points, two characters' boxes are drawn alike.
SAME = 0.01

#: The candidate rules.  ``printed``: hidden text drawn as if not hidden.  ``empty``: hidden
#: runs drop out, every mark stays (a paragraph of hidden runs is an empty line with its
#: spacing: the layout's reading before this lane).  ``gone``: hidden runs drop out; a hidden
#: mark joins what is left of its paragraph to the next paragraph (which keeps its own
#: properties), and a paragraph with nothing left takes no room at all.  The ``gone_*`` rules
#: are ``gone`` but for one thing a vanished paragraph keeps: its spacing (added to the next
#: paragraph's space before), its breaks (page break before, page break in a run: the next
#: paragraph starts a page; section break: the previous paragraph ends the section), its place
#: in its list (the list counts it), its own properties for the paragraph it joins
#: (``gone_own``), a row of a table whose cells were all hidden (``gone_rows``: the row is
#: not drawn), its place as a cell's last paragraph (``gone_cell_last``: there it is laid out
#: as ``empty``), or its place beside the paragraphs around it for their contextual spacing
#: (``gone_beside``: a paragraph's ``w:contextualSpacing`` is read against the paragraph
#: next to it in the document, hidden or not).  ``word`` is ``gone`` with the last three of
#: these and the list counting it.
RULES = ("printed", "empty", "gone", "gone_own", "gone_spacing", "gone_breaks", "gone_counted",
         "gone_rows", "gone_cell_last", "gone_beside", "word")
#: The rules under which a list counts a vanished paragraph, a cell's last paragraph stays,
#: and contextual spacing reads the paragraphs beside, hidden or not.
COUNTED = ("gone_counted", "word")
CELL_LAST = ("gone_cell_last", "word")
BESIDE = ("gone_beside", "word")


@dataclass
class P:
    """A paragraph: its runs (``("t", text)``, ``("br", "page")``, ``("field", "PAGE")``),
    what of it is hidden and how."""
    runs: list = field(default_factory=list)
    hidden: str = ""          # "", "all", "runs", "mark"
    via: str = "direct"       # "direct", "style" (paragraph style), "charstyle" (runs' style)
    spec: bool = False        # the mark's w:specVanish
    before: int = 0
    after: int = 0
    line: int = 240
    rule: str = "auto"
    extra: str = ""           # more pPr (jc, contextualSpacing...)
    style: str = ""
    num: bool = False
    break_before: bool = False
    sect: bool = False


@dataclass
class Table:
    rows: list                # rows of cells, each a list of P


SECTION_BREAK = ('<w:sectPr><w:type w:val="nextPage"/><w:pgSz w:w="11906" w:h="16838"/>'
                 '<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" '
                 'w:footer="708" w:gutter="0"/></w:sectPr>')


class Writer:
    """A case's blocks written under one mode: ``hidden`` (as they are) or a rule."""

    def __init__(self, mode: str, cell: bool = False) -> None:
        self.mode = mode
        self.cell = cell
        self.counted = False

    def run(self, kind: str, value: str, hidden: bool, via: str) -> str:
        rpr = ""
        if hidden and self.mode == "hidden":
            rpr = '<w:rStyle w:val="HiddenChar"/>' if via == "charstyle" else ("" if via == "style" else "<w:vanish/>")
        props = f"<w:rPr>{rpr}</w:rPr>"
        if kind == "t":
            return f'<w:r>{props}<w:t xml:space="preserve">{value}</w:t></w:r>'
        if kind == "br":
            return f'<w:r>{props}<w:br w:type="{value}"/></w:r>'
        return (f'<w:r>{props}<w:fldChar w:fldCharType="begin"/></w:r>'
                f'<w:r>{props}<w:instrText xml:space="preserve"> {value} </w:instrText></w:r>'
                f'<w:r>{props}<w:fldChar w:fldCharType="separate"/></w:r>'
                f'<w:r>{props}<w:t>1</w:t></w:r><w:r>{props}<w:fldChar w:fldCharType="end"/></w:r>')

    def para(self, p: P, runs: list | None = None, mark_hidden: bool = False, before_extra: int = 0,
             break_before: bool = False, sect: bool = False) -> str:
        """``p`` written with ``runs`` (``(kind, value, hidden)``) and the marks given."""
        runs = [(k, v, p.hidden in ("all", "runs")) for k, v in p.runs] if runs is None else runs
        style = p.style
        if p.via == "style" and p.hidden == "all":
            style = "Hidden" if self.mode == "hidden" else "Shown"
        ppr = f'<w:pStyle w:val="{style}"/>' if style else ""
        if p.break_before or break_before:
            ppr += "<w:pageBreakBefore/>"
        if p.num:
            ppr += f'<w:numPr><w:ilvl w:val="0"/><w:numId w:val="{2 if self.counted else 1}"/></w:numPr>'
        ppr += (f'<w:spacing w:before="{p.before + before_extra}" w:after="{p.after}" w:line="{p.line}" '
                f'w:lineRule="{p.rule}"/>') + p.extra
        mark = ""
        if mark_hidden and p.via != "style":
            mark = "<w:vanish/>" + ("<w:specVanish/>" if p.spec else "")
        if mark:
            ppr += f"<w:rPr>{mark}</w:rPr>"
        if p.sect or sect:
            ppr += SECTION_BREAK
        body = "".join(self.run(k, v, h, p.via) for k, v, h in runs)
        return f"<w:p><w:pPr>{ppr}</w:pPr>{body}</w:p>"


def write_blocks(blocks: list, mode: str) -> str | None:
    """The body of ``blocks`` in ``mode``: hidden paragraphs as they are, or laid out by a
    rule (the joins, spacing, breaks and counting carried to the paragraph that follows)."""
    return _write(Writer(mode), blocks)


CONTEXTUAL = "<w:contextualSpacing/>"


def style_of(block) -> str | None:
    """A paragraph's style as contextual spacing compares it (``None``: a table)."""
    if isinstance(block, Table):
        return None
    if block.via == "style" and block.hidden == "all":
        return "Hidden"
    return block.style or "Normal"


def beside(blocks: list, k: int) -> P:
    """Paragraph ``k`` with its contextual spacing written out against the blocks next to it
    in the document, hidden or not (``gone_beside``)."""
    p = blocks[k]
    if CONTEXTUAL not in p.extra:
        return p
    near = lambda j: style_of(blocks[j]) if 0 <= j < len(blocks) else None  # noqa: E731
    own = style_of(p)
    return replace(p, extra=p.extra.replace(CONTEXTUAL, ""), before=0 if near(k - 1) == own else p.before,
                   after=0 if near(k + 1) == own else p.after)


def _write(w: Writer, blocks: list) -> str | None:
    parts: list = []   # ["p", P, kwargs] or ["xml", str]
    carry: list = []
    carry_own: P | None = None
    pending = {"before_extra": 0, "break_before": False}

    def land(p: P, kwargs: dict) -> None:
        nonlocal carry, carry_own, pending
        kw = dict(kwargs)
        if carry:
            runs = kw.get("runs")
            if runs is None:
                runs = [(k, v, False) for k, v in p.runs]
            kw["runs"] = carry + runs
            if w.mode == "gone_own" and carry_own is not None:
                p = replace(carry_own, runs=p.runs, hidden="")
            carry, carry_own = [], None
        if pending["before_extra"]:
            kw["before_extra"] = kw.get("before_extra", 0) + pending["before_extra"]
        if pending["break_before"]:
            kw["break_before"] = True
        pending = {"before_extra": 0, "break_before": False}
        parts.append(["p", p, kw, w.counted])

    for k, b in enumerate(blocks):
        if isinstance(b, Table):
            if carry or pending["break_before"] or pending["before_extra"]:
                return None
            rows = []
            for row in b.rows:
                cells = [_write(Writer(w.mode, cell=True), cell) for cell in row]
                if any(c is None for c in cells):
                    return None
                if w.mode == "gone_rows" and all(c == "" for c in cells):
                    continue
                rows.append([c or "<w:p/>" for c in cells])
            if not rows:
                return None
            widths = [9000 // len(b.rows[0])] * len(b.rows[0])
            parts.append(["xml", wf.table(rows, widths)])
            continue
        p = beside(blocks, k) if w.mode in BESIDE else b
        if not p.hidden or w.mode in ("hidden", "printed"):
            if w.mode == "hidden":
                land(p, {"mark_hidden": p.hidden in ("all", "mark")})
            else:
                land(replace(p, hidden=""), {})
            continue
        visible = [] if p.hidden in ("all", "runs") else [(k, v, False) for k, v in p.runs]
        last_in_cell = w.cell and k == len(blocks) - 1 and w.mode in CELL_LAST
        if w.mode == "empty" or p.hidden == "runs" or (last_in_cell and not visible):
            land(p, {"runs": visible})
            continue
        if visible:                              # a hidden mark: joins the next paragraph
            carry += visible
            carry_own = carry_own or p
            continue
        if w.mode == "gone_spacing":             # the paragraph vanishes
            pending["before_extra"] += p.before + p.after
        if w.mode == "gone_breaks":
            if p.break_before or any(k == "br" for k, _ in p.runs):
                pending["break_before"] = True
            if p.sect:
                previous = next((k for k in range(len(parts) - 1, -1, -1) if parts[k][0] == "p"), None)
                if previous is None:
                    return None
                parts[previous][2] = {**parts[previous][2], "sect": True}
        if w.mode in COUNTED and p.num:
            w.counted = True
    if carry:
        return None
    out = []
    for part in parts:
        if part[0] == "xml":
            out.append(part[1])
        else:
            w.counted = part[3]
            out.append(w.para(part[1], **part[2]))
    return "".join(out)


# --- the cases -------------------------------------------------------------------------

class Marks:
    """Numbers the visible paragraphs' marks ``P01``..."""

    def __init__(self) -> None:
        self.count = 0

    def text(self, words: str = "text of the paragraph") -> list:
        self.count += 1
        return [("t", f"P{self.count:02d} {words}")]


def visible(m: Marks, **kw) -> P:
    return P(runs=m.text(), before=120, after=120, **kw)


def hidden(how: str = "all", **kw) -> P:
    """A hidden paragraph; its text is never a mark, so a twin that drops it is told apart."""
    kw.setdefault("before", 240)
    kw.setdefault("after", 360)
    runs = kw.pop("runs", [("t", "hidden words of a hidden paragraph")])
    return P(runs=runs, hidden=how, **kw)


def fillers(n: int) -> list:
    """``n`` paragraphs of exactly 20 pt and no spacing: 34 fill the page's 697.9 pt."""
    return [P(runs=[("t", f"F{k:02d} filler line")], line=400, rule="exact") for k in range(n)]


def between() -> list:
    m = Marks()
    return [visible(m), visible(m), hidden(), visible(m), visible(m)]


def several() -> list:
    m = Marks()
    return [visible(m), hidden(), hidden(), hidden(), visible(m)]


def runs_only() -> list:
    m = Marks()
    return [visible(m), hidden("runs"), visible(m)]


def mark_only() -> list:
    m = Marks()
    joined = P(runs=m.text("runs of a paragraph whose mark is hidden"), hidden="mark", before=240,
               after=360, extra='<w:ind w:left="720"/>')
    return [visible(m), joined, visible(m, extra='<w:jc w:val="right"/>'), visible(m)]


def mark_empty() -> list:
    m = Marks()
    return [visible(m), hidden("mark", runs=[]), visible(m), hidden("mark", runs=[]), hidden("mark", runs=[]),
            visible(m)]


def spec_vanish() -> list:
    m = Marks()
    joined = P(runs=m.text("before a style separator"), hidden="mark", spec=True, before=240, after=360,
               extra='<w:ind w:left="720"/>')
    return [visible(m), joined, visible(m, extra='<w:jc w:val="right"/>'), visible(m)]


def contextual() -> list:
    m = Marks()
    ctx = "<w:contextualSpacing/>"
    return [visible(m, extra=ctx), hidden(extra=ctx), visible(m, extra=ctx),
            hidden(extra=ctx, style="Other"), visible(m, extra=ctx)]


def contextual_plain() -> list:
    """A hidden paragraph of another style, itself not contextual, between contextual ones."""
    m = Marks()
    ctx = "<w:contextualSpacing/>"
    return [visible(m, extra=ctx), hidden(style="Other"), visible(m, extra=ctx), visible(m, extra=ctx)]


def contextual_same() -> list:
    """A hidden paragraph of the visible paragraphs' style between paragraphs of two styles."""
    m = Marks()
    ctx = "<w:contextualSpacing/>"
    return [visible(m, extra=ctx, style="Other"), hidden(extra=ctx), visible(m, extra=ctx), visible(m, extra=ctx)]


def page_top() -> list:
    m = Marks()
    return [*fillers(34), hidden(), visible(m), visible(m)]


def doc_start() -> list:
    m = Marks()
    return [hidden(), visible(m), visible(m)]


def doc_end_page() -> list:
    return [*fillers(34), hidden()]


def break_before() -> list:
    m = Marks()
    return [visible(m), hidden(break_before=True), visible(m), visible(m)]


def break_run() -> list:
    m = Marks()
    return [visible(m), hidden(runs=[("t", "hidden words"), ("br", "page"), ("t", "more hidden")]), visible(m)]


def section_break() -> list:
    m = Marks()
    return [visible(m), visible(m), hidden(sect=True), visible(m)]


def section_landscape() -> list:
    """A hidden paragraph holding the break of a section whose next section is landscape."""
    m = Marks()
    landscape = ('<w:sectPr><w:pgSz w:w="16838" w:h="11906" w:orient="landscape"/><w:pgMar w:top="1440" '
                 'w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/>'
                 '</w:sectPr>')
    return [visible(m), visible(m), hidden(sect=True), visible(m), ("final", landscape)]


def field_run() -> list:
    m = Marks()
    return [visible(m), hidden(runs=[("t", "page "), ("field", "PAGE")]), visible(m)]


def numbered() -> list:
    m = Marks()
    return [visible(m, num=True), visible(m, num=True), hidden(num=True), visible(m, num=True),
            visible(m, num=True)]


def numbered_runs() -> list:
    m = Marks()
    return [visible(m, num=True), hidden("runs", num=True), visible(m, num=True)]


def cell_middle() -> list:
    m = Marks()
    return [visible(m), Table([[[visible(m), hidden(), visible(m)], [visible(m)]]]), visible(m)]


def cell_last() -> list:
    m = Marks()
    return [visible(m), Table([[[visible(m), hidden()], [visible(m)]], [[visible(m)], [visible(m)]]]), visible(m)]


def cell_first() -> list:
    m = Marks()
    return [visible(m), Table([[[hidden(), visible(m)], [visible(m)]]]), visible(m)]


def before_table() -> list:
    m = Marks()
    return [visible(m), hidden(), Table([[[visible(m)], [visible(m)]]]), visible(m)]


def cell_only() -> list:
    m = Marks()
    return [visible(m), Table([[[visible(m)], [visible(m)]], [[hidden()], [hidden()]], [[visible(m)], [visible(m)]]]),
            visible(m)]


def cell_one_hidden() -> list:
    """A row whose one cell holds only a hidden paragraph, the other a visible one."""
    m = Marks()
    return [visible(m), Table([[[hidden()], [visible(m)]], [[visible(m)], [visible(m)]]]), visible(m)]


def via_style() -> list:
    m = Marks()
    return [visible(m), hidden(via="style"), visible(m)]


def via_charstyle() -> list:
    m = Marks()
    return [visible(m), hidden(via="charstyle"), visible(m)]


CASES = {
    "between": between, "several": several, "runs_only": runs_only, "mark_only": mark_only,
    "mark_empty": mark_empty, "spec_vanish": spec_vanish, "contextual": contextual, "page_top": page_top,
    "doc_start": doc_start, "doc_end_page": doc_end_page, "break_before": break_before, "break_run": break_run,
    "section_break": section_break, "field_run": field_run, "numbered": numbered, "numbered_runs": numbered_runs,
    "cell_middle": cell_middle, "cell_last": cell_last, "cell_only": cell_only, "cell_one_hidden": cell_one_hidden,
    "via_style": via_style, "via_charstyle": via_charstyle, "contextual_plain": contextual_plain,
    "contextual_same": contextual_same, "section_landscape": section_landscape, "cell_first": cell_first,
    "before_table": before_table,
}

EXTRA_STYLES = (
    '<w:style w:type="paragraph" w:styleId="Hidden"><w:name w:val="Hidden Para"/><w:basedOn w:val="Normal"/>'
    '<w:rPr><w:vanish/></w:rPr></w:style>'
    '<w:style w:type="paragraph" w:styleId="Shown"><w:name w:val="Shown Para"/><w:basedOn w:val="Normal"/>'
    '</w:style>'
    '<w:style w:type="paragraph" w:styleId="Other"><w:name w:val="Other Para"/><w:basedOn w:val="Normal"/>'
    '</w:style>'
    '<w:style w:type="character" w:styleId="HiddenChar"><w:name w:val="Hidden Char"/>'
    '<w:basedOn w:val="DefaultParagraphFont"/><w:rPr><w:vanish/></w:rPr></w:style>')

NUMBERING = (
    f'{DECL}<w:numbering xmlns:w="{W}"><w:abstractNum w:abstractNumId="0"><w:multiLevelType w:val="singleLevel"/>'
    '<w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/>'
    '<w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum>'
    '<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num>'
    '<w:num w:numId="2"><w:abstractNumId w:val="0"/><w:lvlOverride w:ilvl="0"><w:startOverride w:val="4"/>'
    '</w:lvlOverride></w:num></w:numbering>')


def document(name: str, mode: str) -> bytes | None:
    blocks = CASES[name]()
    final = wf.SECTION
    if blocks and isinstance(blocks[-1], tuple):
        final = blocks.pop()[1]
    body = write_blocks(blocks, mode)
    if body is None:
        return None
    settings = (f'{DECL}<w:settings xmlns:w="{W}"><w:defaultTabStop w:val="708"/><w:compat>'
                '<w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" '
                'w:val="15"/></w:compat></w:settings>')
    parts = {
        "[Content_Types].xml": content_types({"word/document.xml": WML + ".document.main+xml",
                                              "word/styles.xml": WML + ".styles+xml",
                                              "word/settings.xml": WML + ".settings+xml",
                                              "word/numbering.xml": WML + ".numbering+xml"}),
        "_rels/.rels": relationships([("rId1", REL + "officeDocument", "word/document.xml", False)]),
        "word/_rels/document.xml.rels": relationships([("rId1", REL + "styles", "styles.xml", False),
                                                       ("rId2", REL + "settings", "settings.xml", False),
                                                       ("rId3", REL + "numbering", "numbering.xml", False)]),
        "word/document.xml": f"{DECL}<w:document {NS}><w:body>{body}{final}</w:body></w:document>",
        "word/styles.xml": styles().replace("</w:styles>", EXTRA_STYLES + "</w:styles>"),
        "word/settings.xml": settings,
        "word/numbering.xml": NUMBERING,
    }
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for part, data in parts.items():
            archive.writestr(zipfile.ZipInfo(part, date_time=(2026, 12, 15, 12, 0, 0)), data)
    return buffer.getvalue()


# --- reading Word's answers ------------------------------------------------------------

def boxes(pdf: Path) -> list[list[tuple[str, float, float, float, float]]]:
    """Every character not white space on every page: what it is and its box in pt."""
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
    """Each visible paragraph's mark ``Pnn``: [mark, page, left, bottom] in pt."""
    out = []
    for page, chars in enumerate(drawn):
        for k in range(len(chars) - 2):
            if chars[k][0] == "P" and chars[k + 1][0].isdigit() and chars[k + 2][0].isdigit():
                out.append([chars[k][0] + chars[k + 1][0] + chars[k + 2][0], page,
                            chars[k][1], chars[k][2]])
    return out


OPTIONS_SCRIPT = '''
on run argv
  set inputPath to item 1 of argv
  set outputPath to item 2 of argv
  with timeout of 170 seconds
    tell application "Microsoft Word"
      activate
      open (POSIX file inputPath)
      set d to active document
      set printed to print hidden text of settings
      set shown to show hidden text of view of active window
      set everything to show all of view of active window
      close d saving no
      quit saving no
    end tell
  end timeout
  set f to open for access (POSIX file outputPath) with write permission
  write ("print_hidden_text=" & printed & " show_hidden_text=" & shown & " show_all=" & everything) to f
  close access f
end run
'''

#: The rule a case's twin is frozen for: the first of these Word matched.
FROZEN_RULES = ("word",)


def frozen_rule(read_as: list[str]) -> str | None:
    return next((rule for rule in FROZEN_RULES if rule in read_as), None)


def freeze(observed: dict) -> int:
    FROZEN.mkdir(parents=True, exist_ok=True)
    for name in CASES:
        rule = frozen_rule(observed["cases"][name].get("read_as", []))
        if rule is None:
            continue
        (FROZEN / f"{name}-hidden.docx").write_bytes(document(name, "hidden"))
        (FROZEN / f"{name}-{rule}.docx").write_bytes(document(name, rule))
    print("froze", FROZEN)
    return 0


def main() -> int:
    args = sys.argv[1:]
    if "--freeze" in args:
        return freeze(json.loads(OBSERVATIONS.read_text()))
    only = [a for a in args if not a.startswith("-")]
    observed: dict = {
        "_about": "How Word lays out hidden paragraphs (w:vanish on the mark, the runs or both) in its PDF: per "
                  "case, the candidate rules (each a twin with nothing hidden, every hidden paragraph written out "
                  "as the rule lays it out) whose PDF Word draws like the hidden document's (every character's box "
                  "to 0.01 pt), and each visible paragraph's mark [mark, page, left, bottom] in pt. Regenerate with "
                  "crates/ooxml-oracle/word/probes/hidden_paragraphs_probe.py.",
        "rules": list(RULES),
        "cases": {},
    }
    if OBSERVATIONS.exists() and only:
        observed = json.loads(OBSERVATIONS.read_text())
    with oracle.session(locale="en_US") as word:
        observed["word"] = "Word for Mac, en_US"
        settings = word.run_script(OPTIONS_SCRIPT, document("between", "hidden"), name="hidden-options",
                                   tag="options")
        if settings:
            observed["settings"] = settings.path.read_text().strip()
            print("settings:", observed["settings"], flush=True)
        for name in CASES:
            if only and name not in only:
                continue
            by_bytes: dict[bytes, list] = {}
            drawn: dict[str, list] = {}
            failed = False
            for mode in ["hidden", *RULES]:
                data = document(name, mode)
                if data is None:
                    continue
                if data in by_bytes:
                    drawn[mode] = by_bytes[data]
                    continue
                result = word.export_pdf(data, name=f"hidden-{name}-{mode}")
                if not result:
                    print(name, mode, "failed:", result.outcome, result.detail, flush=True)
                    failed = True
                    break
                drawn[mode] = by_bytes[data] = boxes(result.path)
            if failed:
                observed["cases"][name] = {"failed": True}
                continue
            matches = [r for r in RULES if r in drawn and alike(drawn["hidden"], drawn[r])]
            observed["cases"][name] = {
                "read_as": matches,
                "pages": len(drawn["hidden"]),
                "marks": markers(drawn["hidden"]),
                "empty_marks": markers(drawn["empty"]) if "empty" in drawn else None,
            }
            print(name, "->", matches, flush=True)
    OBSERVATIONS.write_text(wf.compact_json(observed) + "\n")
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
