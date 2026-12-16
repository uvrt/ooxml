#!/usr/bin/env python3
"""Measure which complex fields' cached results Word draws (lane p5-w10, Phase 5 F1 cause 7).
Lane p5-w1's page-count study found two documents whose fields Word drew nothing of -- a
table of contents of 179 paragraphs, citations, a footer's fields -- where the layout drew
their cached results: their instructions were ``0``.

Each case is one made-up document (``cases/wf_cases.py``'s A4 page, 72 pt margins) holding
fields with a cached result between visible text marked ``P01``, ``B0``, ``A0``...: one field
in a paragraph's middle under an instruction of each kind (a digit, nothing, punctuation, a
switch, a word Word knows or not, a formula), a ``w:fldSimple``, nested fields, and a field
whose result spans paragraphs (their properties, a section break, a table cell).  The case is
written once as it is (``field``) and once per candidate reading, each a twin with no field
at all (:data:`TWINS`): ``drawn`` keeps every result as plain text; ``undrawn`` drops the
result of the fields the case asks about -- a paragraph mark inside it with it, so the text
before the field joins the text after it under the last paragraph's properties
(``undrawn_begin``: under the first's; ``undrawn_mixed``: under the first's but for its space
after, the last's).  Word -- through ``oracle.py``'s machine-wide lock,
started in ``en_US`` -- exports each to PDF; every character's box on every page is read off
the PDF (pypdfium2).  The twins Word draws like the ``field`` document (to 0.05 pt) are how
Word drew it.

    python crates/ooxml-oracle/word/probes/field_results_probe.py [case...]
    # writes crates/ooxml-oracle/word/observations/field-results-word.json
    python crates/ooxml-oracle/word/probes/field_results_probe.py --freeze
    # writes each case's field document and its matched twin (no Word) to
    # crates/ooxml-oracle/tests/data/word-probes/field_results_probe/, which the layout's
    # test (tests/integration/word_observed/field_results.rs) lays out

Only facts read from Word's answers are recorded.
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path
from xml.sax.saxutils import escape

sys.path.insert(0, str(Path(__file__).resolve().parent))
import probe_paths  # noqa: E402

import oracle  # noqa: E402
import wf_cases as wf  # noqa: E402

OBSERVATIONS = probe_paths.OBSERVATIONS / "field-results-word.json"
FROZEN = probe_paths.ORACLE / "tests" / "data" / "word-probes" / "field_results_probe"
#: Within this, in points, two characters' boxes are drawn alike: Word places text after a
#: field's end up to 0.02 pt from where it places the same text after a plain run; a result
#: kept or dropped moves it by a word or more.
SAME = 0.05
#: The candidate readings, each a twin without fields.
TWINS = ("drawn", "undrawn", "undrawn_begin", "undrawn_mixed")
#: Every paragraph's spacing unless a case says otherwise.
SPACING = '<w:spacing w:before="0" w:after="120" w:line="240" w:lineRule="auto"/>'
SECTION = ('<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" '
           'w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr>')

# A case is a list of tokens, in document order:
#   ("t", text)                   text in a run
#   ("b", instruction, drop, lock) a complex field's begin and instruction (``None``: no
#                                 w:instrText); ``drop``: the ``undrawn`` twins drop its result
#   ("s",)                        its separator
#   ("e",)                        its end
#   ("simple", instruction, text, drop)  a w:fldSimple with one run of text
#   ("p", ppr)                    the end of a paragraph, its properties
#   ("table", [tokens of the one cell's paragraphs])


def run(text: str) -> str:
    return f'<w:r><w:t xml:space="preserve">{escape(text)}</w:t></w:r>'


def write_field(tokens: list) -> str:
    """The tokens written as they are."""
    out, current = [], []
    for token in tokens:
        kind = token[0]
        if kind == "t":
            current.append(run(token[1]))
        elif kind == "b":
            lock = ' w:fldLock="1"' if token[3] else ""
            current.append(f'<w:r><w:fldChar w:fldCharType="begin"{lock}/></w:r>')
            if token[1] is not None:
                current.append(f'<w:r><w:instrText xml:space="preserve">{escape(token[1])}</w:instrText></w:r>')
        elif kind == "s":
            current.append('<w:r><w:fldChar w:fldCharType="separate"/></w:r>')
        elif kind == "e":
            current.append('<w:r><w:fldChar w:fldCharType="end"/></w:r>')
        elif kind == "simple":
            current.append(f'<w:fldSimple w:instr="{escape(token[1], {chr(34): "&quot;"})}">{run(token[2])}'
                           '</w:fldSimple>')
        elif kind == "p":
            out.append(f'<w:p><w:pPr>{token[1]}</w:pPr>{"".join(current)}</w:p>')
            current = []
        elif kind == "table":
            out.append(wf.table([[write_field(token[1])]], [9000]))
    assert not current, "text after the last paragraph mark"
    return "".join(out)


def write_twin(tokens: list, twin: str) -> str:
    """The tokens with no field: every result kept (``drawn``), or the dropped fields'
    results gone with the paragraph marks inside them (``undrawn``, ``undrawn_begin``)."""
    out, current = [], []
    stack: list = []           # per open field: [drop, in_result]
    joined_ppr = None          # undrawn_begin: the first removed mark's properties

    def hidden() -> bool:
        return twin != "drawn" and any(drop and in_result for drop, in_result in stack)

    for token in tokens:
        kind = token[0]
        if kind == "b":
            stack.append([token[2], False])
        elif kind == "s":
            stack[-1][1] = True
        elif kind == "e":
            stack.pop()
        elif any(not in_result for _, in_result in stack) or hidden():
            if kind == "p" and hidden() and joined_ppr is None:
                joined_ppr = token[1]
            continue
        elif kind == "t":
            current.append(run(token[1]))
        elif kind == "simple":
            if not (token[3] and twin != "drawn"):
                current.append(run(token[2]))
        elif kind == "p":
            ppr = token[1]
            if joined_ppr is not None and twin in ("undrawn_begin", "undrawn_mixed"):
                # The section break stays with the paragraph that held it.
                section = ppr[ppr.find("<w:sectPr"):] if "<w:sectPr" in ppr else ""
                first = joined_ppr.split("<w:sectPr")[0]
                if twin == "undrawn_mixed":
                    after = re.search(r'w:after="(\d+)"', ppr)
                    first = re.sub(r'w:after="\d+"', f'w:after="{after.group(1) if after else 0}"', first)
                ppr = first + section
            joined_ppr = None
            out.append(f'<w:p><w:pPr>{ppr}</w:pPr>{"".join(current)}</w:p>')
            current = []
        elif kind == "table":
            out.append(wf.table([[write_twin(token[1], twin)]], [9000]))
    return "".join(out)


def p(ppr: str = SPACING) -> tuple:
    return ("p", ppr)


def inline(instruction: str | None, *, lock: bool = False) -> list:
    """A field of ``instruction`` in a paragraph's middle, its result ``R1 cached``."""
    return [("t", "P01 first paragraph"), p(),
            ("t", "P02 before "), ("b", instruction, True, lock), ("s",), ("t", "R1 cached"), ("e",),
            ("t", " after"), p(),
            ("t", "P03 last paragraph"), p()]


def simple(instruction: str) -> list:
    return [("t", "P01 first paragraph"), p(),
            ("t", "P02 before "), ("simple", instruction, "R1 cached", True), ("t", " after"), p(),
            ("t", "P03 last paragraph"), p()]


def nested(outer: str, inner: str, drop_outer: bool) -> list:
    return [("t", "P01 first paragraph"), p(),
            ("t", "P02 before "), ("b", outer, drop_outer, False), ("s",), ("t", "R1 outer "),
            ("b", inner, not drop_outer, False), ("s",), ("t", "R2 inner"), ("e",), ("t", " R3 outer"), ("e",),
            ("t", " after"), p(),
            ("t", "P03 last paragraph"), p()]


def spanning(instruction: str, *, count: int = 12, first_ppr: str = SPACING, last_ppr: str = SPACING,
             inside: dict | None = None, before: str = "B0 before", after: str = "A0 after") -> list:
    """A field whose result spans ``count`` paragraphs ``E01``... between ``before`` and
    ``after``; ``inside`` gives a paragraph of the result its own properties."""
    inside = inside or {}
    tokens = [("t", "P01 first paragraph"), p()]
    if before:
        tokens.append(("t", before + " "))
    tokens += [("b", instruction, True, False), ("s",), ("t", "E01 entry"), p(first_ppr)]
    for k in range(2, count):
        tokens += [("t", f"E{k:02d} entry"), p(inside.get(k, SPACING))]
    tokens += [("t", f"E{count:02d} entry"), ("e",)]
    if after:
        tokens.append(("t", " " + after))
    tokens += [p(last_ppr), ("t", "P03 last paragraph"), p()]
    return tokens


CENTRED = '<w:spacing w:before="480" w:after="120" w:line="240" w:lineRule="auto"/><w:jc w:val="center"/>'
RIGHT = '<w:spacing w:before="0" w:after="360" w:line="240" w:lineRule="auto"/><w:jc w:val="right"/>'


def section_end() -> list:
    """The pattern of a table of contents in a section of its own: the field's end in the
    paragraph that holds the section break, the next section starting with a page break
    before."""
    tokens = spanning("0", count=40, before="", after="", last_ppr=SPACING + SECTION)
    tokens[-2:] = [("t", "P03 next section"), p(SPACING + "<w:pageBreakBefore/>")]
    return tokens


def in_cell() -> list:
    cell = [("t", "C1 before "), ("b", "0", True, False), ("s",), ("t", "E01 entry"), p(),
            ("t", "E02 entry"), p(), ("t", "E03 entry"), ("e",), ("t", " C2 after"), p(),
            ("t", "C3 last in cell"), p()]
    return [("t", "P01 first paragraph"), p(), ("table", cell), ("t", "P03 last paragraph"), p()]


INSTRUCTIONS = {
    "zero": "0", "zero_spaced": " 0 ", "digits": "12", "empty": "", "blank": " ", "none": None,
    "dash": "-", "switch": " \\* MERGEFORMAT ", "quoted": ' "x" ', "underscore": "_x", "accented": " Éx ",
    "hash": "#x", "word": " FOO ", "lower": " foo ", "addin": " ADDIN ZOTERO_ITEM CSL_CITATION {} ",
    "formula": " = 1+1 ", "docproperty": " DOCPROPERTY Title ", "toc": ' TOC \\o "1-3" ',
    "dot": ".x", "paren": "(x)", "plus": "+1", "star": "*x", "slash": "/x", "bang": "!x", "bracket": "[x]",
    "brace": "{x}", "at": "@x", "dollar": "$x", "apostrophe": "'x'", "comma": ",x", "tab": "\tFOO ",
    "letter_digit": " A1 ", "digit_letter": " 1A ",
}

CASES: dict = {name: (lambda i=i: inline(i)) for name, i in INSTRUCTIONS.items()}
CASES.update({
    "zero_locked": lambda: inline("0", lock=True),
    "simple_zero": lambda: simple("0"),
    "simple_word": lambda: simple(" FOO "),
    "nested_zero_outer": lambda: nested("0", " FOO ", True),
    "nested_zero_inner": lambda: nested(" FOO ", "0", False),
    "paragraphs": lambda: spanning("0"),
    "paragraphs_word": lambda: spanning(" FOO "),
    "paragraphs_bare": lambda: spanning("0", before="", after=""),
    "paragraphs_props": lambda: spanning("0", first_ppr=CENTRED, last_ppr=RIGHT),
    "paragraphs_section_end": section_end,
    "paragraphs_section_inside": lambda: spanning("0", inside={6: SPACING + SECTION}),
    "cell": in_cell,
})


def document(name: str, mode: str) -> bytes:
    tokens = CASES[name]()
    body = write_field(tokens) if mode == "field" else write_twin(tokens, mode)
    return wf.package(body)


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


def text_of(drawn) -> list[str]:
    return ["".join(c[0] for c in page) for page in drawn]


#: The twin a case is frozen with: the first of these Word matched.
FROZEN_TWINS = ("undrawn", "undrawn_begin", "undrawn_mixed", "drawn")


def frozen_twin(read_as: list[str]) -> str | None:
    return next((twin for twin in FROZEN_TWINS if twin in read_as), None)


def freeze(observed: dict) -> int:
    FROZEN.mkdir(parents=True, exist_ok=True)
    for name in CASES:
        twin = frozen_twin(observed["cases"][name].get("read_as", []))
        if twin is None:
            continue
        (FROZEN / f"{name}-field.docx").write_bytes(document(name, "field"))
        (FROZEN / f"{name}-{twin}.docx").write_bytes(document(name, twin))
    print("froze", FROZEN)
    return 0


def main() -> int:
    args = sys.argv[1:]
    if "--freeze" in args:
        return freeze(json.loads(OBSERVATIONS.read_text()))
    only = [a for a in args if not a.startswith("-")]
    observed: dict = {
        "_about": "Which complex fields' cached results Word draws in its PDF: per case, the twins (no field at "
                  "all: every result kept as text, or the asked-about results dropped with the paragraph marks in "
                  "them, the joined paragraph under the last or the first paragraph's properties) whose PDF Word "
                  "draws like the field document's (every character's box to 0.05 pt), and the text of each page. "
                  "Regenerate with crates/ooxml-oracle/word/probes/field_results_probe.py.",
        "twins": list(TWINS),
        "cases": {},
    }
    if OBSERVATIONS.exists() and only:
        observed = json.loads(OBSERVATIONS.read_text())
    with oracle.session(locale="en_US") as word:
        observed["word"] = "Word for Mac, en_US"
        for name in CASES:
            if only and name not in only:
                continue
            by_bytes: dict[bytes, list] = {}
            drawn: dict[str, list] = {}
            failed = False
            for mode in ["field", *TWINS]:
                data = document(name, mode)
                if data in by_bytes:
                    drawn[mode] = by_bytes[data]
                    continue
                result = word.export_pdf(data, name=f"fields-{name}-{mode}")
                if not result:
                    print(name, mode, "failed:", result.outcome, result.detail, flush=True)
                    failed = True
                    break
                drawn[mode] = by_bytes[data] = boxes(result.path)
            if failed:
                observed["cases"][name] = {"failed": True}
                continue
            matches = [t for t in TWINS if alike(drawn["field"], drawn[t])]
            observed["cases"][name] = {
                "read_as": matches,
                "pages": len(drawn["field"]),
                "text": text_of(drawn["field"]),
            }
            print(name, "->", matches, flush=True)
    OBSERVATIONS.write_text(wf.compact_json(observed) + "\n")
    print("wrote", OBSERVATIONS)
    return 0


if __name__ == "__main__":
    sys.exit(main())
