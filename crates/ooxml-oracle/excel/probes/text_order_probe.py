#!/usr/bin/env python3
"""How Excel orders and matches texts (cleanup C1): the same made-up texts compared by formulas
(``<``, ``=``, ``COUNTIF``), by an AutoFilter's criteria and by Excel's own sort, in en_US and nl_BE
(and sv_SE, whose alphabet ends in å ä ö, for whether the region moves the order).

    caffeinate -d -i -u python crates/ooxml-oracle/excel/probes/text_order_probe.py

writes crates/ooxml-oracle/excel/observations/text-order-excel.json. A row of marks holds one mark
per text of its list, in the list's order: ``<``, ``=`` or ``>`` for that text against the row's own
(formulas), ``1`` or ``0`` for a row shown or hidden (filters) or counted (``COUNTIF``).
"""

from __future__ import annotations

import hashlib
import io
import json
import sys
import zipfile
from pathlib import Path
from xml.etree import ElementTree
from xml.sax.saxutils import escape, quoteattr

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
sys.path.insert(0, str(HERE))

import oracle  # noqa: E402
from filter_probe import book as filter_book  # noqa: E402
from number_text_probe import oracle_version  # noqa: E402

OUT = HERE.parent / "observations" / "text-order-excel.json"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
LOCALES = (("en_US", "en-US"), ("nl_BE", "nl-BE"), ("sv_SE", "sv-SE"))

#: Texts of several letters: what a name, a word or a code in a filtered column looks like.
WORDS = (
    "e", "é", "É", "è", "ê", "ë", "e\u0301", "f", "ea", "éa", "eb", "éb", "ez", "éz", "Ez", "Éa",
    "cote", "coté", "côte", "côté", "Côte", "COTE", "Émile", "emile", "Emile", "emil", "Emma", "émigré",
    "n", "N", "nul", "ñ", "nz", "ña", "o", "Öl", "ol", "oz", "ö", "Ö", "ø", "øa", "p", "z", "zebra", "Zoë", "zoe", "zoé", "zof",
    "a", "aa", "å", "ä", "äb", "ab", "az", "ae", "æ", "af", "d", "ð", "e1", "þ", "th", "ti", "đ", "dz",
    "ß", "ss", "SS", "st", "Straße", "Strasse", "STRASSE", "Strasze", "Strast", "Straz",
    "l", "ł", "łz", "lz", "m", "œ", "oe", "of", "ĳ", "ij", "ik", "ı", "i", "İ", "I",
    "č", "c", "cz", "ča", "š", "s", "sz", "ž", "ő", "ű", "ą", "ę", "ż",
    "1", "10", "2", "1a", "a1", "a10", "a2", "A 1", "é1", "1é",
    "a-b", "a b", "a_b", "a'b", "a.b", "a,b", "a/b", "a&b", "a(b)", "a\u00a0b", "a–b", "a’b", "a+b",
    "_x", "x", "-x", "'x", " x", "x ", "x-", "#x", "\u00a0x", "x\u00a0", "xa",
    "co-op", "coop", "co op", "coöp", "co-opa", "coopa", "co-oz", "Jean-Luc", "Jean Luc", "Jeanluc", "Jean-Lua",
    "O'Brien", "OBrien", "O’Brien", "O'Bria", "OBria", "é-b", "e-b", "é b", "e b", "")
#: Single characters: printable ASCII, Latin-1 and Latin Extended-A, some typographic marks.
SINGLES = tuple(chr(c) for c in [*range(0x20, 0x7F), *range(0xA0, 0x180), *map(ord, "–—‘’“”„…•€™ȘșȚț")])
#: Patterns, for ``COUNTIF`` and the filter.
PATTERNS = (
    "e*", "é*", "É*", "*e", "*é", "*é*", "*e*", "stra?e", "stra??e", "straß*", "strass*", "*ß*", "*ss*", "*s*", "?", "??",
    "???", "ß", "?s", "s?", "c?te", "cot?", "co?p", "co-op", "co?op", "a?b", "a b", "a-b", "a'b", "a’b", "*-*", "*'*", "*’*", "*_*", "* *",
    "*\u00a0*", "a*b", "æ*", "a*e", "*æ*", "ae*", "œ*", "oe*", "*o", "ö*", "o*", "zo?", "i*", "ij", "ĳ", "ı", "İ", "e\u0301", "é",
    "x*", "* x", "x ", "_*", "~?", "1*", "ø*", "ł*", "l*", "đ*", "d*", "strasse", "straße", "jean?luc", "jean*luc", "o?brien")

#: Cells whose edges or kind decide: no value, a formula giving empty text, spaces around, a number, a logical value.
EDGES = (None, '=""', "", " ", "  ", "\u00a0", " n", "n ", "n", "m", "o", "  o", "o  ", "\u00a0o", "a n", "a  n", 5, True, "5", " 5", "-")
EDGE_STEPS = tuple(f"custom\t{c}" for c in (
    ">n", ">=n", "<n", "<=n", "=n", "<>n", "=", "<>", "<> ", "= ", "> n", ">=n ", "<n ", "<= n", "= n", "=n ", "<> n", "=*n", "=n*", "=?n", "=n?", "=??",
    "=?", "<>*n", "=* *", "=*  *", "= *", "=* ", "=a n", "=a  n", ">a n", ">5", "<6", "=5", "<>5", "=5*", ">=TRUE", "=TRUE", "=T*", "<z", ">-", "<\u00a0o")
    ) + tuple(f"values\t{v}" for v in ("n", " n", "n ", "5", " 5", "o", "=", " ", "a n"))

#: Texts with marks a cell also holds: line breaks, a tab, a zero-width space, signs.
MORE = ("a b", "ab", "aa", "ac", "a", "b", "a1", "a\nb", "a\tb", "a\u200bb", "a\n\nb", "a  b", "a™", "a®b", "a°b", "a€b",
        "a²", "a½", "a…b", "a•b", "a/b", "a (b)", "a, b", "a: b", "a - b", "a – b", "a & b", "a + b", "a_b", "a-b", "a'b", "a’b", "a.b",
        "ae", "æ", "aeb", "æb", "aea", "æa", "é a", "e a", "ëb", "éb", "éç", "èc", "eç", "čé", "ce", "cé", "če", "Ω", "a中", "中", "д")
#: Every small letter of Latin-1 and Latin Extended-A before a ``b``, among each plain letter before
#: ``a`` and ``c``: whether a letter stands for a plain one with an accent, or has a place of its own.
LETTERS = tuple([chr(c) + "b" for c in [*range(0xDF, 0x180), *map(ord, "șț")] if chr(c).islower()]
                + [chr(c) + end for c in range(ord("a"), ord("z") + 1) for end in "ac"])
#: Other alphabets and characters that stand for others: which of them are equal.
OTHERS = ("Δ", "δ", "Ά", "ά", "α", "Α", "A", "ς", "σ", "Σ", "Москва", "москва", "Мосва", "й", "и", "ё", "е", "e", "東京", "東亰", "大阪", "か", "カ",
          "ｶ", "が", "は", "ば", "Ａ", "ａ", "a", "ﬁ", "fi", "x²", "x2", "x₂", "①", "1", "№", "No", "ا", "أ", "א", "אָ", "한국", "한", "\u1112\u1161\u11ab\u1100\u116e\u11a8",
          "ไทย", "🙂", "🙃", "a🙂", "", "\u200b", "a\u200b", "a\u00ad", "Ⅳ", "IV", "½", "1⁄2", "ḿ", "m", "Ế", "ế", "Ê", "ệ", "e\u0323\u0302")
OTHER_PATTERNS = ("*東*", "東*", "*か*", "*カ*", "*は*", "*α*", "*ά*", "*σ*", "Москв*", "*е*", "*e*", "*2*", "*²*", "*1*", "*i*", "f*", "*v*", "*a*",
                  "*A*", "*ê*", "*n*", "*국*", "*א*", "*🙂*", "?", "??", "a?", "東?", "~*")
#: Regions whose alphabets put some letters elsewhere: the texts compared and sorted only.
REGIONS = (("de_DE", "de-DE"), ("fr_FR", "fr-FR"), ("es_ES", "es-ES"), ("da_DK", "da-DK"), ("pl_PL", "pl-PL"),
           ("it_IT", "it-IT"), ("pt_PT", "pt-PT"))

HEAD = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>'


def text_cell(ref: str, text: object) -> str:
    if text is None:
        return ""
    if isinstance(text, bool):
        return f'<c r="{ref}" t="b"><v>{int(text)}</v></c>'
    if isinstance(text, int):
        return f'<c r="{ref}"><v>{text}</v></c>'
    if text == '=""':
        return f'<c r="{ref}" t="str"><f>""</f><v></v></c>'
    return f'<c r="{ref}" t="inlineStr"><is><t xml:space="preserve">{escape(text)}</t></is></c>'


def array(ref: str, formula: str) -> str:
    return f'<c r="{ref}" t="str"><f t="array" ref="{ref}">{escape(formula)}</f><v></v></c>'


def book(texts, patterns=(), filtered: str | None = None, compare: bool = False) -> bytes:
    """Sheet T: A2 on the texts, B2 on 1, C2 on the text's number, D1 which rows are shown; E<n>
    the texts against text n, F<n> and G<n> those ``COUNTIF`` counts for ``>`` and ``<`` text n,
    H<n> pattern n and I<n> the texts it counts (E on where ``compare``). ``filtered`` the filterColumn's inside."""
    last = len(texts) + 1
    area = f"A$2:A${last}"
    each = f"OFFSET(A$2,ROW({area})-2,0)"
    shown = f"_xlfn.CONCAT(SUBTOTAL(103,OFFSET(B$2,ROW(B$2:B${last})-2,0)))"
    rows = [f'<row r="1">{text_cell("A1", "Text")}{text_cell("B1", "One")}{text_cell("C1", "At")}{array("D1", shown)}</row>']
    for n in range(2, max(last, len(patterns) + 1) + 1):
        cells = ""
        if n <= last:
            cells = (text_cell(f"A{n}", texts[n - 2]) + f'<c r="B{n}"><v>1</v></c><c r="C{n}"><v>{n - 2}</v></c>')
        if n <= last and compare:
            cells += (array(f"E{n}", f'_xlfn.CONCAT(IF({area}=A{n},"=",IF({area}<A{n},"<",">")))')
                     + array(f"F{n}", f'_xlfn.CONCAT(COUNTIF({each},">"&A{n}))')
                     + array(f"G{n}", f'_xlfn.CONCAT(COUNTIF({each},"<"&A{n}))'))
        if n - 2 < len(patterns):
            cells += text_cell(f"H{n}", patterns[n - 2]) + array(f"I{n}", f"_xlfn.CONCAT(COUNTIF({each},H{n}))")
        rows.append(f'<row r="{n}">{cells}</row>')
    criteria = f'<autoFilter ref="A1:C{last}"><filterColumn colId="0">{filtered}</filterColumn></autoFilter>' if filtered else ""
    sheet = f'{HEAD}<worksheet xmlns="{MAIN}"><sheetData>{"".join(rows)}</sheetData>{criteria}</worksheet>'
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(filter_book(False))) as old, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as new:
        for name in old.namelist():
            data = old.read(name).decode()
            if name == "xl/worksheets/sheet1.xml":
                data = sheet
            if name == "xl/workbook.xml":
                data = data.replace("</sheets>", '</sheets><calcPr calcId="0" fullCalcOnLoad="1"/>')
            new.writestr(zipfile.ZipInfo(name, (2026, 1, 1, 0, 0, 0)), data)  # the same bytes: answers kept
    return out.getvalue()


def cells(path: Path) -> dict[str, str]:
    with zipfile.ZipFile(path) as archive:
        root = ElementTree.fromstring(archive.read("xl/worksheets/sheet1.xml"))
        strings = ["".join(t.text or "" for t in item.iter(f"{{{MAIN}}}t"))
                   for item in ElementTree.fromstring(archive.read("xl/sharedStrings.xml"))]
    out = {}
    for cell in root.iter(f"{{{MAIN}}}c"):
        value = cell.findtext(f"{{{MAIN}}}v") or ""
        out[cell.get("r")] = strings[int(value)] if cell.get("t") == "s" else value
    return out


def operated(excel, data: bytes, area: str, steps: list[str], name: str) -> tuple[list[str], dict[str, str]]:
    """D1 after each step, and the cells of the workbook saved."""
    key = hashlib.sha256("\n".join([area, *steps]).encode() + data + excel.locale.encode()).hexdigest()[:16]
    wanted, report = (oracle.ORACLE_DIR / f"{name}-{key}-{kind}.txt" for kind in ("steps", "read"))
    wanted.write_text("\n".join([f"{area}\tD1\t{report}", *steps]), encoding="utf-8")
    try:
        done = excel.operate(data, [str(wanted)], name=name, script=oracle.TEXT_ORDER_SCRIPT)
        if done.outcome == "hang" and len(steps) > 1:  # a slow machine: in halves
            print(name, "in halves", flush=True)
            half = len(steps) // 2
            before, _ = operated(excel, data, area, steps[:half], name)
            after, saved = operated(excel, data, area, steps[half:], name)
            return before + after, saved
        if not done.ok:
            raise SystemExit(f"{name} {excel.locale}: {done.outcome} {done.detail}")
        return report.read_text(encoding="utf-8").splitlines(), cells(done.saved)
    finally:
        wanted.unlink(missing_ok=True)  # the report stays beside the saved workbook


def filters(excel, texts, criteria: list[str], name: str) -> dict[str, str]:
    """The rows each criterion (``custom`` or ``values``, a tab, its text) leaves shown."""
    out, size = {}, 40
    data = book(texts)
    for start in range(0, len(criteria), size):
        part = criteria[start:start + size]
        read, _ = operated(excel, data, f"A1:C{len(texts) + 1}", part, name)
        out |= {c.replace("\t", " ", 1): r for c, r in zip(part, read, strict=True)}
        print(excel.locale, name, start + len(part), "of", len(criteria), flush=True)
    return out


def measured(excel, texts, patterns, filter_ops: str, name: str) -> dict:
    data = book(texts, patterns, compare=True)
    count = len(texts)
    done = excel.resave(data, name=name)
    if not done.ok:
        raise SystemExit(f"{name}: {done.outcome} {done.detail}")
    got = cells(done.saved)
    kept = (("compared", "E"), ("countif_gt", "F"), ("countif_lt", "G"))[:3 if patterns else 1]
    out = {column: [got[f"{letter}{n + 2}"] for n in range(count)] for column, letter in kept}
    out["countif_patterns"] = {p: got[f"I{n + 2}"] for n, p in enumerate(patterns)}
    orders = []
    for given in (list(texts), list(reversed(texts))):
        _, after = operated(excel, book(given), f"A1:C{count + 1}", [f"sort\tA1:C{count + 1}"], name + "-sort")
        orders.append([after.get(f"A{n + 2}", "") for n in range(count)])
    out["sorted"], out["sorted_from_reversed"] = orders
    # `>` and `=` with every word, else with one text in seven
    ops = [(op, t) for op in filter_ops.split() for n, t in enumerate(texts) if t and t not in "<=>" and not set(t) & set("\r\n\t") and (op in ">=" and patterns or n % 7 == 0)]
    out["filters"] = filters(excel, texts, [f"custom\t{op}{t}" for op, t in ops]
                             + [f"custom\t{op}{p}" for op in ("=", "<>") for p in patterns]
                             + ([f"values\t{t}" for t in texts if t] if patterns else []), name)
    return out


def reapplied(excel) -> dict[str, dict]:
    """A file that holds the criteria: the rows shown as opened, and after Data > Reapply."""
    out = {}
    for op, val in (("greaterThan", "n"), ("greaterThan", "Émile"), ("lessThanOrEqual", "Straße"), ("equal", "stra?e"),
                    ("equal", "stra??e"), ("greaterThan", "co-op"), ("lessThan", "o'brien"), ("equal", "*\u00a0*")):
        inside = f'<customFilters><customFilter operator="{op}" val={quoteattr(val)}/></customFilters>'
        data = book(WORDS, filtered=inside)
        opened = cells(excel.resave(data, name="text-order-opened").saved)["D1"]
        read, _ = operated(excel, data, "A1:C2", ["reapply"], "text-order-reapply")
        out[f"{op} {val}"] = {"opened": opened, "reapplied": read[0]}
    return out


def edges(excel) -> dict:
    """The rows shown for each step over the cells of EDGES."""
    read, _ = operated(excel, book(EDGES), f"A1:C{len(EDGES) + 1}", list(EDGE_STEPS), f"text-order-edges-{excel.locale}")
    return {c.replace("\t", " ", 1): r for c, r in zip(EDGE_STEPS, read, strict=True)}


def more(excel, runs: dict) -> None:
    runs["edges"] = edges(excel)
    runs["more"] = measured(excel, MORE, (), ">", f"text-order-more-{excel.locale}")
    runs["others"] = measured(excel, OTHERS, OTHER_PATTERNS, "=", f"text-order-others-{excel.locale}")
    runs["letters"] = region(excel, LETTERS)


def region(excel, texts=WORDS) -> dict:
    """The texts by formulas and as Excel sorts them."""
    got = cells(excel.resave(book(texts, compare=True), name=f"text-order-region-{excel.locale}").saved)
    count = len(texts)
    _, after = operated(excel, book(texts), f"A1:C{count + 1}", [f"sort\tA1:C{count + 1}"], f"text-order-region-{excel.locale}")
    return {"compared": [got[f"E{n + 2}"] for n in range(count)], "sorted": [after.get(f"A{n + 2}", "") for n in range(count)]}


def beside(found, first):
    """``found`` without what it has in common with ``first``, the same in en_US."""
    if found == first:
        return "as en_US"
    if isinstance(found, dict) and isinstance(first, dict):
        return {k: beside(v, first.get(k)) for k, v in found.items()}
    return found


def main() -> int:
    runs = {}
    for locale, language in LOCALES:
        full = locale != "sv_SE"
        with oracle.session() as excel:
            excel.launch(locale, language)
            runs[locale] = {
                "words": measured(excel, WORDS, PATTERNS, "> >= < <= = <>" if full else ">", f"text-order-words-{locale}"),
                "singles": measured(excel, SINGLES, (), ">" if full else "", f"text-order-singles-{locale}"),
            }
            if full:
                runs[locale]["reapplied"] = reapplied(excel)
                more(excel, runs[locale])
    regions = {}
    for locale, language in REGIONS:
        with oracle.session() as excel:
            excel.launch(locale, language)
            regions[locale] = region(excel)
            print(locale, flush=True)
    first = runs["en_US"]
    runs = {locale: run if run is first else beside(run, first) for locale, run in runs.items()}
    regions = {locale: beside(run, first["words"]) for locale, run in regions.items()}
    observed = {
        "_about": __doc__.split("\n\n")[0].replace("\n", " ") + " Marks: see the probe; `as en_US` stands for what is the same there. Regenerate with python "
                  "crates/ooxml-oracle/excel/probes/text_order_probe.py.",
        "excel": oracle_version(), "words": list(WORDS), "singles": list(SINGLES), "patterns": list(PATTERNS),
        "edges": list(EDGES), "more": list(MORE), "letters": list(LETTERS), "others": list(OTHERS), "other_patterns": list(OTHER_PATTERNS), "locales": runs, "regions": regions}
    OUT.write_text(json.dumps(observed, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    print(f"wrote {OUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
