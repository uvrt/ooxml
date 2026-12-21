#!/usr/bin/env python3
"""The nightly efficiency budgets (.github/workflows/budgets.yml): the gains of the efficiency
audit (E1-E6, rounds 69-70) held by measured floors.

    python3 tools/budgets.py run [--work DIR] [--json FILE] [--summary FILE] [--small] [--counts]
                                 [--reuse-inputs]
        Makes the made-up inputs (MADE_UP, below) in DIR, runs each case (CASES) in a child
        process of its own, and compares every metric with its floor in tools/budgets.toml.
        Prints the table (and writes it as Markdown to FILE, the job summary); --json keeps the
        raw measurements.  Exit 1 when a probe fails or a `memory` or `alloc` floor is exceeded;
        a `time` floor exceeded is a warning only (an `::warning::` annotation), as the user
        decided (2026-12-20): runner speed varies, memory does not.  --small makes inputs a tenth
        of the size and compares nothing (a quick look at the probes, locally).
        Without --counts it needs the ordinary ooxml-core and judges the `memory` and `time`
        rows; with --counts it needs ooxml-core built with the feature alloc-count (its Rust
        allocations counted, `ooxml_core._alloc_stats`) and judges the `alloc` rows alone: the
        counters slow every thread, so no time is taken from that build.  --reuse-inputs keeps
        the inputs a run before made in DIR (the job's second run).
    python3 tools/budgets.py probe CASE INPUT
        One case, in this process: one JSON line of its metrics (run starts these).

Memory is Linux's: VmRSS, and VmHWM (peak) reset before each step (`/proc/self/clear_refs`, 5),
so a step's peak is its own; elsewhere the peak is ru_maxrss, never reset (locally only).
Times are CPU seconds (user + system) of the probe's process.  Every input is made up and made
in the job (never a committed file): the Word report and the workbook are written here as XML;
the deck starts from new_document's deck (its theme, master and layouts) and gets its slides here.
Allocation counts are the Rust heap's (the counting build's): bytes allocated over the open and
the bytes live after it, from the count just before the open; the bytes live after close, from
the count before the toolbox was made (the modules imported).

tools/budgets.toml: one [[budget]] per metric: `case`, `metric`, `kind` (memory | time), `floor`
(the most allowed), `unit`, `measured` (what the floor was set from), `source` (the run that
measured it), and `target` (the efficiency plan's goal, shown, not checked) where there is one.
Standard library only, Python 3.11+ (tomllib); the probes need the packages installed.
"""

from __future__ import annotations

import argparse
import gc
import io
import json
import os
import random
import resource
import struct
import subprocess
import sys
import time
import tomllib
import zipfile
import zlib
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABLE = ROOT / "tools" / "budgets.toml"
LINUX = sys.platform.startswith("linux")
KINDS = ("memory", "time", "alloc")
#: The kinds each run judges: the ordinary build's, and the counting build's (--counts).
JUDGED = {False: ("memory", "time"), True: ("alloc",)}
#: A probe's own deadline (a hang fails the case, not the job's 30 minutes).
PROBE_SECONDS = 600
#: The made-up inputs at full size: paragraphs, cells (10 columns), slides.
MADE_UP = {"report": 50_000, "book": 1_000_000, "deck": 200}
WORDS = "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu".split()
MB = 2**20


# ---- the table ---------------------------------------------------------------------------------
@dataclass(frozen=True)
class Budget:
    case: str
    metric: str
    kind: str
    floor: float
    unit: str
    measured: float
    source: str
    target: str = ""

    @property
    def name(self) -> str:
        return f"{self.case}.{self.metric}"


def load(path: Path = TABLE) -> list[Budget]:
    """The budgets of ``path``; refuses a row with a field missing or unknown, a kind not in
    KINDS, a floor below its measured value, or a metric listed twice."""
    rows = tomllib.loads(path.read_text(encoding="utf-8")).get("budget", [])
    fields = set(Budget.__dataclass_fields__)
    required = fields - {"target"}
    budgets, seen = [], set()
    for row in rows:
        if set(row) - fields or required - set(row):
            raise ValueError(f"{path.name}: {row.get('case')}.{row.get('metric')}: fields "
                             f"{sorted(required)} (and target) only, got {sorted(row)}")
        budget = Budget(**row)
        if budget.kind not in KINDS:
            raise ValueError(f"{budget.name}: kind {budget.kind!r} is not one of {KINDS}")
        if budget.floor < budget.measured:
            raise ValueError(f"{budget.name}: floor {budget.floor} is below its measured {budget.measured}")
        if budget.name in seen:
            raise ValueError(f"{budget.name} is listed twice")
        seen.add(budget.name)
        budgets.append(budget)
    return budgets


@dataclass(frozen=True)
class Verdict:
    budget: Budget
    value: float | None  # None: the case failed or did not give the metric
    result: str  # "ok", "over" (a time floor: a warning), "FAIL"


def judge(budgets: list[Budget], measured: dict[str, dict]) -> list[Verdict]:
    """Each budget against its case's measurements: ``FAIL`` past a memory or alloc floor or
    with no value, ``over`` past a time floor."""
    out = []
    for b in budgets:
        value = measured.get(b.case, {}).get(b.metric)
        if value is None:
            result = "FAIL"
        elif value <= b.floor:
            result = "ok"
        else:
            result = "over" if b.kind == "time" else "FAIL"
        out.append(Verdict(b, value, result))
    return out


def table(verdicts: list[Verdict]) -> str:
    """The Markdown table of the verdicts."""
    lines = ["| budget | kind | measured | floor | unit | plan's target | result |",
             "|---|---|---:|---:|---|---|---|"]
    for v in verdicts:
        b = v.budget
        shown = "-" if v.value is None else f"{v.value:,.3f}".rstrip("0").rstrip(".")
        lines.append(f"| {b.name} | {b.kind} | {shown} | {b.floor:g} | {b.unit} | {b.target or '-'} | {v.result} |")
    return "\n".join(lines)


# ---- memory and time -----------------------------------------------------------------------------
def _status(key: str) -> float:
    for line in open("/proc/self/status", encoding="ascii"):
        if line.startswith(key):
            return int(line.split()[1]) / 1024
    raise KeyError(key)


def rss_mb() -> float:
    if LINUX:
        return _status("VmRSS:")
    out = subprocess.run(["ps", "-o", "rss=", "-p", str(os.getpid())], capture_output=True, text=True).stdout
    return int(out.strip()) / 1024


def reset_peak() -> None:
    if LINUX:
        with open("/proc/self/clear_refs", "w", encoding="ascii") as f:
            f.write("5")


def peak_mb() -> float:
    if LINUX:
        return _status("VmHWM:")
    return resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / MB


def cpu_s() -> float:
    r = resource.getrusage(resource.RUSAGE_SELF)
    return r.ru_utime + r.ru_stime


def alloc_stats() -> tuple[int, int] | None:
    """The Rust heap's bytes allocated and bytes live so far, from the counting build of
    ooxml-core; None from an ordinary build."""
    import ooxml_core
    stats = getattr(ooxml_core, "_alloc_stats", None)
    if stats is None:
        return None
    _allocs, _frees, _reallocs, allocated, freed = stats()
    return allocated, allocated - freed


class Step:
    """One step's CPU seconds, and its RSS before, after and at its peak (MB)."""

    def __enter__(self) -> Step:
        gc.collect()
        reset_peak()
        self.before = rss_mb()
        self.cpu = cpu_s()
        return self

    def __exit__(self, *exc: object) -> None:
        self.cpu = cpu_s() - self.cpu
        gc.collect()
        self.after = rss_mb()
        self.peak = max(peak_mb(), self.after) - self.before


# ---- the made-up inputs --------------------------------------------------------------------------
def _new_document(kind: str) -> bytes:
    from ooxml_edit.tools import Toolbox
    tools = __import__(f"{kind}_agent.tools", fromlist=["TOOLS"])
    with Toolbox(tools.TOOLS, formats=[tools.FORMAT], groups=tools.GROUPS, workers=0) as box:
        session = box.session()
        made = box.dispatch(session, "new_document", {"kind": kind, "name": f"made-up.{kind}"})
        assert made.ok, made.to_json()
        return session.save(made.doc).data


def _repack(base: bytes, replace: dict[str, str | bytes], add: dict[str, str | bytes]) -> bytes:
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(base)) as src, zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for info in src.infolist():
            z.writestr(info.filename, replace.get(info.filename, src.read(info.filename)))
        for name, data in add.items():
            z.writestr(name, data)
    return out.getvalue()


def _override(types: str, parts: list[tuple[str, str]]) -> str:
    extra = "".join(f'<Override PartName="{p}" ContentType="{t}"/>' for p, t in parts)
    return types.replace("</Types>", extra + "</Types>")


def _rels(rels: str, items: list[tuple[str, str, str]]) -> str:
    extra = "".join(f'<Relationship Id="{i}" Type="http://schemas.openxmlformats.org/officeDocument/2006/'
                    f'relationships/{k}" Target="{t}"/>' for i, k, t in items)
    return rels.replace("</Relationships>", extra + "</Relationships>")


def _words(rnd: random.Random, n: int) -> str:
    return " ".join(rnd.choice(WORDS) for _ in range(n))


WML = "application/vnd.openxmlformats-officedocument.wordprocessingml."
NUMBERING = (
    '<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">'
    + "".join(f'<w:abstractNum w:abstractNumId="{i}"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/>'
              f'<w:lvlText w:val="{text}"/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr>'
              '</w:lvl></w:abstractNum>' for i, (fmt, text) in enumerate((("bullet", "•"), ("decimal", "%1."))))
    + '<w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num>'
    "</w:numbering>")


GRID = '<w:gridCol w:w="1440"/>' * 6


def report(n: int) -> bytes:
    """A made-up report of ``n`` paragraphs: chapters and sections (Heading 1, 2), bullet and
    numbered lists, runs bold and italic, a 25 x 6 table after every 125 paragraphs, a header
    and a footer."""
    base = _new_document("docx")
    with zipfile.ZipFile(io.BytesIO(base)) as z:
        document, rels, types = (z.read(p).decode() for p in
                                 ("word/document.xml", "word/_rels/document.xml.rels", "[Content_Types].xml"))
    rnd = random.Random(n)
    out = []
    for i in range(n):
        if i % 200 == 0:
            out.append(f'<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Chapter {i // 200 + 1}</w:t></w:r></w:p>')
        elif i % 40 == 0:
            out.append(f'<w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Section {i // 40 + 1}</w:t></w:r></w:p>')
        num = 1 if i % 7 == 3 else 2 if i % 11 == 5 else 0
        ppr = f'<w:pPr><w:numPr><w:ilvl w:val="0"/><w:numId w:val="{num}"/></w:numPr></w:pPr>' if num else ""
        runs = "".join(f'<w:r>{rpr}<w:t xml:space="preserve">{_words(rnd, 6)} </w:t></w:r>'
                       for rpr in ("", "<w:rPr><w:b/></w:rPr>", "<w:rPr><w:i/></w:rPr>"))
        out.append(f"<w:p>{ppr}{runs}</w:p>")
        if i % 125 == 124:
            border = "".join(f'<w:{e} w:val="single" w:sz="4" w:space="0" w:color="auto"/>'
                             for e in ("top", "left", "bottom", "right", "insideH", "insideV"))
            cells = lambda: "".join(f'<w:tc><w:tcPr><w:tcW w:w="1440" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>'
                                    f'{rnd.choice(WORDS)}</w:t></w:r></w:p></w:tc>' for _ in range(6))
            out.append(f'<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/><w:tblBorders>{border}</w:tblBorders></w:tblPr>'
                       f'<w:tblGrid>{GRID}</w:tblGrid>'
                       + "".join(f"<w:tr>{cells()}</w:tr>" for _ in range(25)) + "</w:tbl>")
    head, _, rest = document.partition("<w:body>")
    sect = rest[rest.index("<w:sectPr"):]
    sect = sect.replace(">", '><w:headerReference w:type="default" r:id="rIdBudgetH"/>'
                        '<w:footerReference w:type="default" r:id="rIdBudgetF"/>', 1)
    ns = 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"'
    story = lambda tag, text: f'<w:{tag} {ns}><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:{tag}>'
    return _repack(base, {
        "word/document.xml": f"{head}<w:body>{''.join(out)}{sect}",
        "word/_rels/document.xml.rels": _rels(rels, [("rIdBudgetN", "numbering", "numbering.xml"),
                                                     ("rIdBudgetH", "header", "header1.xml"),
                                                     ("rIdBudgetF", "footer", "footer1.xml")]),
        "[Content_Types].xml": _override(types, [("/word/numbering.xml", WML + "numbering+xml"),
                                                 ("/word/header1.xml", WML + "header+xml"),
                                                 ("/word/footer1.xml", WML + "footer+xml")]),
    }, {"word/numbering.xml": NUMBERING, "word/header1.xml": story("hdr", "Made-up report header"),
        "word/footer1.xml": story("ftr", "Made-up report footer")})


SML = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
XCT = "application/vnd.openxmlformats-officedocument.spreadsheetml."


def book(cells: int) -> bytes:
    """A made-up workbook of ``cells`` cells on one sheet, Data, 10 columns: numbers, shared
    texts, money and date formats, booleans, and a formula column with its cached value."""
    rows = cells // 10
    strings: dict[str, int] = {}

    def s(text: str) -> int:
        return strings.setdefault(text, len(strings))

    regions = ["North", "South", "East", "West"]
    head = ["Id", "Name", "Region", "Units", "Price", "Date", "Flag", "Note", "Score", "Total"]
    out = ['<row r="1">' + "".join(f'<c r="{chr(65 + c)}1" t="s" s="3"><v>{s(h)}</v></c>' for c, h in enumerate(head)) + "</row>"]
    for r in range(2, rows + 1):
        k = r - 1
        units, price = k % 97, (k % 1000) / 4
        out.append(
            f'<row r="{r}"><c r="A{r}"><v>{k}</v></c><c r="B{r}" t="s"><v>{s(f"Item {k}")}</v></c>'
            f'<c r="C{r}" t="s"><v>{s(regions[k % 4])}</v></c><c r="D{r}"><v>{units}</v></c>'
            f'<c r="E{r}" s="1"><v>{price}</v></c><c r="F{r}" s="2"><v>{46023 + k % 365}</v></c>'
            f'<c r="G{r}" t="b"><v>{int(k % 2 == 0)}</v></c><c r="H{r}" t="s"><v>{s(f"Note {k % 50}")}</v></c>'
            f'<c r="I{r}"><v>{(k * 7919) % 1000 / 10}</v></c><c r="J{r}" s="1"><f>D{r}*E{r}</f><v>{units * price}</v></c></row>')
    sst = "".join(f"<si><t>{t}</t></si>" for t in strings)
    rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
    pkg = "http://schemas.openxmlformats.org/package/2006/relationships"
    parts = {
        "[Content_Types].xml": (
            '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
            '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
            '<Default Extension="xml" ContentType="application/xml"/>'
            f'<Override PartName="/xl/workbook.xml" ContentType="{XCT}sheet.main+xml"/>'
            f'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="{XCT}worksheet+xml"/>'
            f'<Override PartName="/xl/styles.xml" ContentType="{XCT}styles+xml"/>'
            f'<Override PartName="/xl/sharedStrings.xml" ContentType="{XCT}sharedStrings+xml"/></Types>'),
        "_rels/.rels": f'<Relationships xmlns="{pkg}"><Relationship Id="rId1" Type="{rel}/officeDocument" '
                       'Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'<workbook xmlns="{SML}" xmlns:r="{rel}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/>'
                           "</sheets></workbook>",
        "xl/_rels/workbook.xml.rels": (
            f'<Relationships xmlns="{pkg}"><Relationship Id="rId1" Type="{rel}/worksheet" Target="worksheets/sheet1.xml"/>'
            f'<Relationship Id="rId2" Type="{rel}/styles" Target="styles.xml"/>'
            f'<Relationship Id="rId3" Type="{rel}/sharedStrings" Target="sharedStrings.xml"/></Relationships>'),
        "xl/styles.xml": (
            f'<styleSheet xmlns="{SML}"><numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy-mm-dd"/></numFmts>'
            '<fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts>'
            '<fills count="3"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>'
            '<fill><patternFill patternType="solid"><fgColor rgb="FFDDEEFF"/></patternFill></fill></fills>'
            '<borders count="1"><border/></borders><cellStyleXfs count="1"><xf/></cellStyleXfs>'
            '<cellXfs count="4"><xf/><xf numFmtId="4" applyNumberFormat="1"/><xf numFmtId="164" applyNumberFormat="1"/>'
            '<xf fontId="1" fillId="2" applyFont="1" applyFill="1"/></cellXfs></styleSheet>'),
        "xl/sharedStrings.xml": f'<sst xmlns="{SML}" count="{len(strings)}" uniqueCount="{len(strings)}">{sst}</sst>',
        "xl/worksheets/sheet1.xml": f'<worksheet xmlns="{SML}"><dimension ref="A1:J{rows}"/><sheetData>{"".join(out)}'
                                    "</sheetData></worksheet>",
    }
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED) as z:
        for name, data in parts.items():
            z.writestr(name, data)
    return buf.getvalue()


PML = "application/vnd.openxmlformats-officedocument.presentationml."
DML = "http://schemas.openxmlformats.org/drawingml/2006"


def png(seed: int, width: int = 1600, height: int = 1200) -> bytes:
    """A made-up picture: blocks of 10 x 10 pixels of random colours."""
    rnd = random.Random(seed)
    rows = []
    for _ in range(height // 10):
        line = b"\0" + b"".join(bytes(rnd.getrandbits(8) for _ in range(3)) * 10 for _ in range(width // 10))
        rows.append(line * 10)

    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(b"".join(rows), 6)) + chunk(b"IEND", b"")


def _frame(sid: int, uri: str, body: str) -> str:
    return (f'<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{sid}" name="Frame {sid}"/><p:cNvGraphicFramePr/><p:nvPr/>'
            '</p:nvGraphicFramePr><p:xfrm><a:off x="457200" y="1463040"/><a:ext cx="8229600" cy="3657600"/></p:xfrm>'
            f'<a:graphic><a:graphicData uri="{uri}">{body}</a:graphicData></a:graphic></p:graphicFrame>')


def _chart(rnd: random.Random) -> str:
    cats = "".join(f'<c:pt idx="{i}"><c:v>Q{i + 1}</c:v></c:pt>' for i in range(4))
    series = "".join(
        f'<c:ser><c:idx val="{k}"/><c:order val="{k}"/><c:tx><c:v>Series {k + 1}</c:v></c:tx>'
        f'<c:cat><c:strLit><c:ptCount val="4"/>{cats}</c:strLit></c:cat><c:val><c:numLit><c:ptCount val="4"/>'
        + "".join(f'<c:pt idx="{i}"><c:v>{rnd.randint(1, 100)}</c:v></c:pt>' for i in range(4))
        + "</c:numLit></c:val></c:ser>" for k in range(3))
    return (f'<c:chartSpace xmlns:c="{DML}/chart" xmlns:a="{DML}/main"><c:chart><c:plotArea><c:layout/>'
            f'<c:barChart><c:barDir val="col"/><c:grouping val="clustered"/>{series}<c:axId val="1"/><c:axId val="2"/></c:barChart>'
            '<c:catAx><c:axId val="1"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="b"/><c:crossAx val="2"/></c:catAx>'
            '<c:valAx><c:axId val="2"/><c:scaling><c:orientation val="minMax"/></c:scaling><c:axPos val="l"/><c:crossAx val="1"/></c:valAx>'
            "</c:plotArea><c:legend><c:legendPos val=\"r\"/></c:legend></c:chart></c:chartSpace>")


def deck(n: int) -> bytes:
    """A made-up deck of ``n`` slides on new_document's Title Only layout, a quarter each with a
    1600 x 1200 picture, an 8 x 6 table, a column chart of 3 series, or six paragraphs of text."""
    base = _new_document("pptx")
    with zipfile.ZipFile(io.BytesIO(base)) as z:
        pres, rels, types = (z.read(p).decode() for p in
                             ("ppt/presentation.xml", "ppt/_rels/presentation.xml.rels", "[Content_Types].xml"))
    rnd = random.Random(n)
    ns = (f'xmlns:a="{DML}/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" '
          'xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"')
    tree = '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>'
    add: dict[str, str | bytes] = {}
    ids, prels, parts = [], [], []
    for i in range(n):
        k = i + 1
        title = (f'<p:sp><p:nvSpPr><p:cNvPr id="2" name="Title 1"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr>'
                 '<p:nvPr><p:ph type="title"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>'
                 f'<a:p><a:r><a:rPr lang="en-US"/><a:t>Slide {k}: quarterly overview</a:t></a:r></a:p></p:txBody></p:sp>')
        items = [("rId1", "slideLayout", "../slideLayouts/slideLayout6.xml")]
        kind = i % 4
        if kind == 0:
            add[f"ppt/media/image{k}.png"] = png(i)
            items.append(("rId2", "image", f"../media/image{k}.png"))
            body = ('<p:pic><p:nvPicPr><p:cNvPr id="3" name="Picture 2"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>'
                    '<p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>'
                    '<a:xfrm><a:off x="914400" y="1463040"/><a:ext cx="5486400" cy="4114800"/></a:xfrm>'
                    '<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>')
        elif kind == 1:
            cell = lambda r, c: (f'<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>'
                                 f'{rnd.choice(WORDS)} {r * c}</a:t></a:r></a:p></a:txBody><a:tcPr/></a:tc>')
            body = _frame(3, f"{DML}/table", '<a:tbl><a:tblPr firstRow="1" bandRow="1"/><a:tblGrid>'
                          + '<a:gridCol w="1371600"/>' * 6 + "</a:tblGrid>"
                          + "".join(f'<a:tr h="457200">{"".join(cell(r, c) for c in range(6))}</a:tr>' for r in range(8))
                          + "</a:tbl>")
        elif kind == 2:
            add[f"ppt/charts/chart{k}.xml"] = _chart(rnd)
            items.append(("rId2", "chart", f"../charts/chart{k}.xml"))
            parts.append((f"/ppt/charts/chart{k}.xml", "application/vnd.openxmlformats-officedocument.drawingml.chart+xml"))
            body = _frame(3, f"{DML}/chart", f'<c:chart xmlns:c="{DML}/chart" r:id="rId2"/>')
        else:
            paras = "".join(f'<a:p><a:r><a:rPr lang="en-US" sz="1800"/><a:t>{_words(rnd, 14)}</a:t></a:r></a:p>' for _ in range(6))
            body = ('<p:sp><p:nvSpPr><p:cNvPr id="3" name="TextBox 2"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>'
                    '<a:xfrm><a:off x="457200" y="1463040"/><a:ext cx="8229600" cy="4114800"/></a:xfrm>'
                    f'<a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr wrap="square"/><a:lstStyle/>{paras}'
                    "</p:txBody></p:sp>")
        add[f"ppt/slides/slide{k}.xml"] = f"<p:sld {ns}><p:cSld><p:spTree>{tree}{title}{body}</p:spTree></p:cSld></p:sld>"
        add[f"ppt/slides/_rels/slide{k}.xml.rels"] = _rels(
            '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>', items)
        ids.append(f'<p:sldId id="{255 + k}" r:id="rIdBudget{k}"/>')
        prels.append((f"rIdBudget{k}", "slide", f"slides/slide{k}.xml"))
        parts.append((f"/ppt/slides/slide{k}.xml", PML + "slide+xml"))
    types = _override(types, parts).replace("</Types>", '<Default Extension="png" ContentType="image/png"/></Types>')
    pres = pres.replace("</p:sldMasterIdLst>", f"</p:sldMasterIdLst><p:sldIdLst>{''.join(ids)}</p:sldIdLst>", 1)
    return _repack(base, {"ppt/presentation.xml": pres, "ppt/_rels/presentation.xml.rels": _rels(rels, prels),
                          "[Content_Types].xml": types}, add)


def make_inputs(work: Path, scale: float, reuse: bool = False) -> dict[str, Path]:
    work.mkdir(parents=True, exist_ok=True)
    out = {}
    for kind, make in (("report", report), ("book", book), ("deck", deck)):
        size = max(4, int(MADE_UP[kind] * scale))
        path = work / f"{kind}{size}.{ {'report': 'docx', 'book': 'xlsx', 'deck': 'pptx'}[kind] }"
        if reuse and path.exists():
            print(f"kept {path.name}: {path.stat().st_size / MB:.1f} MB", flush=True)
            out[kind] = path
            continue
        start = time.perf_counter()
        path.write_bytes(make(size))
        print(f"made {path.name}: {path.stat().st_size / MB:.1f} MB in {time.perf_counter() - start:.1f} s", flush=True)
        out[kind] = path
    return out


# ---- the cases -------------------------------------------------------------------------------------
def _xml_bytes(path: Path) -> int:
    with zipfile.ZipFile(path) as z:
        return sum(i.file_size for i in z.infolist() if i.filename.endswith((".xml", ".rels")))


def _toolbox(kind: str):
    from ooxml_edit.tools import Limits, Toolbox
    tools = __import__(f"{kind}_agent.tools", fromlist=["TOOLS"])
    return tools, Toolbox(tools.TOOLS, formats=[tools.FORMAT], groups=tools.GROUPS, workers=0,
                          limits=Limits(image_budget=None))


def _call(box, session, name: str, args: dict) -> None:
    res = box.dispatch(session, name, args)
    if not res.ok:
        raise RuntimeError(f"{name}: {res.to_text()[:500]}")


def probe(case: str, path: Path) -> dict[str, float]:
    """One case's metrics: open the input (timed and measured), the case's step, then close."""
    kind = {"report": "docx", "book": "xlsx", "deck": "pptx"}[case.split("_")[0]]
    # The baseline of the Rust heap after close: the modules imported, before the toolbox.
    __import__(f"{kind}_agent.tools", fromlist=["TOOLS"])
    gc.collect()
    baseline = alloc_stats()
    _tools, box = _toolbox(kind)
    data = path.read_bytes()
    session = box.session()
    gc.collect()
    start_rss = rss_mb()
    start = alloc_stats()
    with Step() as opened:
        doc = session.open(data, name=path.name)
    m: dict[str, float] = {}
    xml = _xml_bytes(path)
    counts: dict[str, float] = {}
    if start is not None and case.endswith("_open"):
        allocated, live = (now - was for now, was in zip(alloc_stats(), start))
        counts["open_alloc_per_xml_byte"] = allocated / xml
        counts["open_alloc_per_file_byte"] = allocated / len(data)
        counts["open_live_per_xml_byte"] = live / xml
    if case.endswith("_open"):
        m["open_cpu_s"] = opened.cpu
        m["open_s_per_xml_mb"] = opened.cpu / (xml / MB)
        m["open_rss_mb"] = opened.after - opened.before
        m["open_rss_per_xml_byte"] = m["open_rss_mb"] * MB / xml
        m["open_peak_mb"] = opened.peak
        m["open_peak_per_file_byte"] = opened.peak * MB / len(data)
    step = Step()
    if case == "report_read1":
        with step:
            _call(box, session, "word_read", {"doc": doc})
        m["read1_cpu_s"], m["read1_peak_mb"] = step.cpu, step.peak
    elif case == "report_check":
        with step:
            _call(box, session, "check", {"doc": doc})
        m["check_cpu_s"], m["check_peak_mb"] = step.cpu, step.peak
    elif case == "book_describe":
        mcells = MADE_UP_SIZE["book"] / 1e6
        with step:
            _call(box, session, "describe", {"doc": doc})
        m["describe_cpu_s_per_mcells"], m["describe_peak_mb_per_mcells"] = step.cpu / mcells, step.peak / mcells
    elif case == "book_write":
        with step:
            _call(box, session, "xlsx_set_cells", {"doc": doc, "cells": [{"address": "Data!L2", "number": 1},
                                                                         {"address": "Data!L3", "formula": "=L2*2"}]})
        m["write_cpu_ms"], m["write_peak_mb"] = step.cpu * 1000, step.peak
        # A range read right after it, on the version it made: the facts it needs (the used
        # range) told by the write's pass and carried, the sheet not read again (E3 part 2).
        step = Step()
        with step:
            _call(box, session, "xlsx_read", {"doc": doc, "target": "Data!A1:F20"})
        m["write_read_cpu_ms"] = step.cpu * 1000
        # The next small write: the first one indexes the sheet (E3), this one only writes.
        step = Step()
        with step:
            _call(box, session, "xlsx_set_cells", {"doc": doc, "cells": [{"address": "Data!L4", "number": 2}]})
        m["write_next_cpu_ms"] = step.cpu * 1000
    elif case == "book_read":
        from xlsx_agent.tools import read_cells
        rows = MADE_UP_SIZE["book"] // 10
        cells = rows * 10
        with step:
            got = read_cells(session, doc, f"Data!A1:J{rows}")
            assert len(got["data"]["rows"]) == rows, len(got["data"]["rows"])
            del got
        m["read_cells_us_per_cell"], m["read_cells_peak_kb_per_cell"] = step.cpu / cells * 1e6, step.peak * 1024 / cells
    elif case == "book_rows":
        from xlsx_agent.tools import read_rows
        rows = MADE_UP_SIZE["book"] // 10
        cells = rows * 10
        with step:
            seen = sum(len(page.rows) for page in read_rows(session, doc, f"Data!A1:J{rows}"))
            assert seen == rows, seen
        m["read_rows_us_per_cell"], m["read_rows_peak_kb_per_cell"] = step.cpu / cells * 1e6, step.peak * 1024 / cells
    elif case == "deck_render":
        n = MADE_UP_SIZE["deck"]
        with step:
            for first in range(1, n + 1, 4):
                _call(box, session, "render", {"doc": doc, "slides": list(range(first, min(n, first + 3) + 1)), "width": 1280})
        m["render_cpu_ms_per_slide"], m["render_peak_mb"] = step.cpu * 1000 / n, step.peak
    elif not case.endswith("_open"):
        raise SystemExit(f"no case {case!r}: one of {', '.join(CASES)}")
    session.close(doc)
    del session
    box.close()
    del box
    gc.collect()
    m["closed_retained_mb"] = rss_mb() - start_rss
    if start is not None:
        # The counting build: its counts alone; its times and RSS are not this build's to give.
        counts["closed_live_rust_mb"] = (alloc_stats()[1] - baseline[1]) / MB
        m = counts
    return {k: round(v, 4) for k, v in m.items()}


#: Each case and the input it opens.
CASES = {"report_open": "report", "report_read1": "report", "report_check": "report",
         "book_open": "book", "book_describe": "book", "book_write": "book", "book_read": "book", "book_rows": "book",
         "deck_open": "deck", "deck_render": "deck"}
#: The input sizes the probes divide by (the child reads them from BUDGETS_SIZES).
MADE_UP_SIZE = dict(MADE_UP)


def run(args: argparse.Namespace) -> int:
    counting = alloc_stats() is not None
    if counting != args.counts:
        print("::error::budgets: " + ("--counts needs ooxml-core built with the feature alloc-count"
                                      if args.counts else "this ooxml-core counts its allocations (feature "
                                      "alloc-count): no time or RSS is measured with it; run with --counts"))
        return 1
    scale = 0.1 if args.small else 1.0
    inputs = make_inputs(Path(args.work), scale, args.reuse_inputs)
    sizes = {k: max(4, int(v * scale)) for k, v in MADE_UP.items()}
    env = {**os.environ, "BUDGETS_SIZES": json.dumps(sizes)}
    measured: dict[str, dict] = {}
    failed = []
    for case, kind in CASES.items():
        start = time.perf_counter()
        try:
            out = subprocess.run([sys.executable, __file__, "probe", case, str(inputs[kind])], env=env,
                                 capture_output=True, text=True, timeout=PROBE_SECONDS)
        except subprocess.TimeoutExpired:
            failed.append(case)
            print(f"::error::budget probe {case} did not finish in {PROBE_SECONDS} s", flush=True)
            continue
        line = next((x for x in reversed(out.stdout.splitlines()) if x.startswith("{")), None)
        if out.returncode or line is None:
            failed.append(case)
            sys.stdout.write(out.stdout[-4000:] + out.stderr[-4000:])
            print(f"::error::budget probe {case} failed (exit {out.returncode})", flush=True)
            continue
        measured[case] = json.loads(line)
        print(f"{case} ({time.perf_counter() - start:.1f} s): {line}", flush=True)
    if args.json:
        Path(args.json).write_text(json.dumps({"sizes": sizes, "measured": measured}, indent=1), encoding="utf-8")
    if args.small:
        print("--small: inputs a tenth of the size, nothing compared")
        return 1 if failed else 0
    verdicts = judge([b for b in load() if b.kind in JUDGED[args.counts]], measured)
    text = table(verdicts)
    print(text)
    if args.summary:
        with open(args.summary, "a", encoding="utf-8") as f:
            title = "Allocation counts (the counting build)" if args.counts else "Efficiency budgets"
            f.write(f"## {title}\n\n" + text + "\n")
    for v in verdicts:
        if v.result == "over":
            print(f"::warning::time budget {v.budget.name}: {v.value:g} {v.budget.unit} over its floor "
                  f"{v.budget.floor:g} (a warning only)")
    over = sorted(v.budget.name for v in verdicts if v.result == "FAIL")
    if over or failed:
        # One line, the last error, names what failed (nightly_issue.py's signature).
        print(f"::error::budgets failed: {', '.join(sorted(set(over) | set(failed)))}")
        return 1
    return 0


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = p.add_subparsers(dest="command", required=True)
    r = sub.add_parser("run")
    r.add_argument("--work", default=os.path.join(os.environ.get("RUNNER_TEMP", "/tmp"), "budgets"))
    r.add_argument("--json")
    r.add_argument("--summary", default=os.environ.get("GITHUB_STEP_SUMMARY"))
    r.add_argument("--small", action="store_true")
    r.add_argument("--counts", action="store_true")
    r.add_argument("--reuse-inputs", action="store_true")
    q = sub.add_parser("probe")
    q.add_argument("case", choices=sorted(CASES))
    q.add_argument("input")
    args = p.parse_args(argv)
    if args.command == "run":
        return run(args)
    MADE_UP_SIZE.update(json.loads(os.environ.get("BUDGETS_SIZES", "{}")))
    print(json.dumps(probe(args.case, Path(args.input))), flush=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
