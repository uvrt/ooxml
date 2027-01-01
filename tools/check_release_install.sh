#!/usr/bin/env bash
# The installs the README gives, against a local stand-in for the release's pages:
#
#   tools/check_release_install.sh DIST_DIR            # one release's page (--find-links)
#   tools/check_release_install.sh --index DIST_DIR    # the package index (--extra-index-url)
#
# The first serves DIST_DIR with `python -m http.server` (a plain listing of links, as
# GitHub's releases/expanded_assets/<tag> page is), then in fresh virtual environments runs
#   pip install --find-links http://127.0.0.1:<port>/ <package>==<version>
# With --index it builds the PEP 503 index of DIST_DIR's files (tools/simple_index.py, as
# GitHub Pages serves it; the links point at the files, served next to it) and runs
#   pip install --extra-index-url http://127.0.0.1:<port>/simple/ <package>
# with no version: pip takes the newest the index lists.
# Either way it does so for each agent (and the extras that pull in the renderers) and for
# ooxml-core (with its font bundle, ooxml-fonts), and checks that every package of this
# repository it pulled in came from the page (the version the checkout names), with
# third-party dependencies from PyPI.  xlsx-agent's environment also runs its opt-in data
# tools (DATA_TOOLS, ooxml_edit.tools.data): describe with no document, data_open and
# data_query of a made-up CSV registered with its key, then, in a new toolbox with the file
# gone, the keyed reopen from the stores; a made-up ';' CSV with decimal commas and one record
# with an extra field (read with ';'), a data_join anti with group_by, and the data-only system
# prompt (no workbook lines); a made-up CSV with one ~33 KB field read back whole, and refused
# with its whole length, record and column under a lowered Limits.max_field_bytes; and
# xlsx_agent.tools.read_cells of a made-up workbook; then 50,000 made-up rows written in one
# xlsx_write_table call (timed), and the whole of a made-up 100,000-row sheet read with
# read_cells (timed).  pptx-agent's environment saves a new deck and refreshes it
# with those bytes unedited: no change, no blocks; then writes a symbol run (Wingdings 2 F098):
# check names no missing_glyphs, ppt_read_slides lists the symbol, and ppt_set_shape target
# "all" sets every background; then opens a made-up deck with redline="hidden-slides", edits a
# slide and saves: one hidden copy at the end, taken out as the file opens again, and
# redline("list") names it.  docx-agent's environment draws a made-up document with
# docx2svg's text as outlines, and outline_svg gives an Outlined with no text kept; then reads
# a made-up document with a table, a footnote, a header and a comment as Markdown with
# docx_agent.convert.open_docx (comments=True), and its pictures and embedded objects; then
# a made-up document of six pictures described by futures answered out of order (the same
# text as answered in order), a large picture prepared as an overview and tiles, and
# word_inspect's pages (cursor) joined to the whole reply and its outline (detail), timed.
# pptx-agent's environment also reads a made-up 200-slide deck with a hidden slide and a
# picture with pptx_agent.convert.open_pptx (Markdown, the picture's slide, prepare), and
# xlsx-agent's a made-up 100,000-cell workbook with a picture with xlsx_agent.convert.open_xlsx
# (Markdown, the picture's sheet and anchor), each timed.  xlsx-agent is installed with its
# arrow extra (pyarrow) and reads a made-up 200,000-cell sheet with read_rows in its three
# forms (values, cells, arrow: a text after the first page null, counted in cut["unfit"]) and
# whole with read_cells, no size refusal, each timed (round 69).  Round 72: docx-agent describes a
# made-up picture in a table cell with cell_descriptions inline, after_table and auto, gives a
# describer the text before its marker and its record (before_chars), prepares made-up TIFFs
# (strips, palette, CMYK) and lossless JPEGs (an arithmetic-coded one refused by name), and pages
# word_read through a made-up 50,000-paragraph report (page 1 timed, total on the last page only);
# xlsx-agent's open_xlsx shows a made-up generated workbook's unsaved formulas as `=formula`.
# Round 72 follow-ups (v2026.12.20.3): every environment's ooxml_core has no _alloc_stats (the
# nightly budgets job's allocation counter); xlsx-agent writes `# ??/??`, `?/10` and
# `#,##0.00;(#,##0.00)` with xlsx_format on a made-up book and reads 0.6045196759 as 26/43, 0.5 as
# 5/10 and the code back as given; open_docx, open_pptx and open_xlsx's counters() are None
# before a reading and a dict after.
# Efficiency E3 part 2 and E10 (v2026.12.21), on tools/budgets.py's made-up inputs: xlsx-agent
# opens a 1,000,000-cell workbook, writes two cells, reads a range back and writes again;
# pptx-agent opens a 200-slide deck, reads it whole and renders two slides, each step timed.
# v2026.12.23: pptx-agent takes in another editor's new shape on a slide of ours, and it stays when
# our own edit is undone.
# v2026.12.23.1: xlsx-agent's open_xlsx writes a run of a made-up register's identical rows once
# (repeated_rows="once"), with the rows it stands for; the default writes each.
# v2026.12.24: xlsx-agent averages a dataset's numbers stored as text; pptx-agent makes and fills
# tiles from a dataset, colours them, changes, copies and moves several shapes in a call, says what
# did not change, and measures text over a picture.
# v2026.12.25.1: pptx-agent makes a slide's own shapes of a made-up SVG drawing and changes one's
# text; xlsx-agent stores typed formulas ([@Qty], XLOOKUP, LET, SORT) as Excel stores them.
# v2026.12.26: xlsx-agent calculates formulas after an edit, in reads and in the saved file, TODAY in
# the session's time zone; pptx-agent refuses a slide's address that another editor's slide has.
# v2026.12.26.1: xlsx-agent calculates XLOOKUP, SUBTOTAL, MEDIAN, TEXT and the last number of a column;
# pptx-agent draws all caps as capitals, spaces an SVG text's letters and names a word cut in two.
# Round 80 (the same release): xlsx-agent finds a row by a key without its leading zeros; pptx-agent sets
# a deck's default text, tells contrast, room and crowded chart names with the call, and draws a dot
# chart lying down.
# v2026.12.28: pptx-agent draws only a character the text's face lacks in another face, and tells text
# across a ring, a curve and a filled shape's edge.
# v2026.12.28.1: pptx-agent places the texts of an SVG group with display:flex, lists a repeated gap once,
# tells text past its panel and no collision of turned lines apart; an axis leaves zero as PowerPoint's.
# v2026.12.28.2: an application's own limits on what a package may expand to hold; pptx-agent tells an SVG
# group too small once, and text past a very pale card; ooxml-common is without the measured tables.
# v2026.12.30: pptx-agent reads a page as it is written and fills its copy, says when nothing changed, fits a
# table to an end, draws a line below a merged cell whole and names the characters a font lacks.
# v2026.12.30.1: pptx-agent makes columns as wide as their text, tells a table too tall with the call that
# fits it, and gives text that does not wrap a line for each break.
# v2026.12.30.2: pptx-agent breaks a long chart title and starts its plot under it, puts a centred text's bullet
# beside it, and stands a line in its face as Windows does.
# v2027.01.01: pptx-agent keeps a deck's own table style and looks, which shapes, icons and drawings take and follow,
# places a table in a drawing, and tells a covered text and what departs from the template.
# v2027.01.01.1: pptx-agent draws arrows only its maths font has, and sets a word in two colours as wide as in one.
# The server and the environments are removed at the end, also on failure.
set -euo pipefail
mode=page
if [ "${1:-}" = "--index" ]; then mode=index; shift; fi
dist=$(cd "$1" && pwd)
root=$(cd "$(dirname "$0")/.." && pwd)
python=${PYTHON:-python3}
work=$(mktemp -d)
port=$("$python" -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
if [ "$mode" = index ]; then
  # The site: simple/ as Pages has it, and the files under dist/ where its links point.
  mkdir "$work/site"
  ln -s "$dist" "$work/site/dist"
  "$python" "$root/tools/simple_index.py" dist "$dist" "$work/site" --base-url /dist/
  serve="$work/site"
else
  serve="$dist"
fi
"$python" -m http.server "$port" --bind 127.0.0.1 --directory "$serve" > "$work/server.log" 2>&1 &
server=$!
trap 'kill $server 2>/dev/null || true; wait $server 2>/dev/null || true; rm -rf "$work"' EXIT
for _ in $(seq 50); do curl -sf "http://127.0.0.1:$port/" > /dev/null && break; sleep 0.2; done

version_of() {  # name -> version from the checkout's pyproject.toml
  "$python" "$root/tools/release_notes.py" check-only | awk -F'|' -v n="$1" '{gsub(/ /,"",$2); gsub(/ /,"",$3)} $2==n {print $3}'
}

# Each agent, and the extras that pull in the renderers.
items="docx-agent:png pptx-agent: xlsx-agent:arrow"
# ooxml-core, when the page has its files (the Rust build's)
if ls "$dist"/ooxml_core-* > /dev/null 2>&1; then items="$items ooxml-core:"; fi
for item in $items; do
  agent=${item%%:*}; extra=${item#*:}
  v=$(version_of "$agent")
  if [ "$mode" = index ]; then
    req="$agent${extra:+[$extra]}"; source=(--extra-index-url "http://127.0.0.1:$port/simple/")
  else
    req="$agent${extra:+[$extra]}==$v"; source=(--find-links "http://127.0.0.1:$port/")
  fi
  echo "== pip install ${source[*]} $req"
  "$python" -m venv "$work/$agent"
  "$work/$agent/bin/python" -m pip install -q --upgrade pip
  "$work/$agent/bin/python" -m pip install -q "${source[@]}" "$req"
  # Every distribution of this repository that got installed is the one the page has.
  "$work/$agent/bin/python" - "$root" <<'PY'
import importlib.metadata as md, subprocess, sys
root = sys.argv[1]
table = subprocess.run([sys.executable, f"{root}/tools/release_notes.py", "check-only"],
                       capture_output=True, text=True, check=True).stdout
ours = {}
for line in table.splitlines():
    cells = [c.strip() for c in line.strip("|").split("|")]
    if len(cells) == 3 and cells[1][:1].isdigit():
        ours[cells[0]] = cells[1]
found = {d.metadata["Name"]: d.version for d in md.distributions() if d.metadata["Name"] in ours}
print("  from the page:", ", ".join(f"{k} {v}" for k, v in sorted(found.items())))
wrong = {k: v for k, v in found.items() if v != ours[k]}
sys.exit(f"not the release's versions: {wrong}" if wrong else 0)
PY
  mod=${agent//-/_}
  "$work/$agent/bin/python" -c "import $mod; print('  import $mod ok')"
  # No released ooxml-core counts allocations: the alloc-count feature is the nightly budgets job's alone
  "$work/$agent/bin/python" -c "import ooxml_core, sys; sys.exit('ooxml_core counts allocations (alloc-count)' if hasattr(ooxml_core, '_alloc_stats') else print('  no _alloc_stats ok'))"
  # ooxml-core brought its font bundle (ooxml-fonts) from the page, and found its files
  if [ "$agent" = ooxml-core ]; then
    "$work/$agent/bin/python" -c "import ooxml_core; assert ooxml_core.FONT_BUNDLE, 'no font bundle'; print('  font bundle ok')"
  fi
  # xlsx-agent's opt-in data tools: a made-up CSV registered, opened and queried
  if [ "$agent" = xlsx-agent ]; then
    mkdir "$work/data"
    printf 'id,name,amount\n1,Made-up A,10.5\n2,Made-up B,20\n3,Made-up C,30.25\n' > "$work/data/made-up.csv"
    "$work/$agent/bin/python" - "$work/data" <<'PY'
import hashlib, sys
from pathlib import Path
from ooxml_edit.tools import Toolbox
from ooxml_edit.tools.data import PROMPT, TOOLS as DATA
from xlsx_agent.tools import DATA_TOOLS, FORMAT, GROUPS, NEW_DOCUMENT, PROMPT as WORKBOOK, TOOLS, read_cells
folder = Path(sys.argv[1])
csv = folder / "made-up.csv"
key = hashlib.sha256(csv.read_bytes()).hexdigest()
assert [t.name for t in DATA_TOOLS] == [t.name for t in DATA], "DATA_TOOLS are not ooxml_edit's data tools"
with Toolbox([*TOOLS, *DATA_TOOLS], formats=[FORMAT], groups=GROUPS, workers=0, data_dir=folder / "stores") as box:
    session = box.session()
    session.register_data("made-up.csv", csv, key=key)
    described = box.dispatch(session, "describe", {})
    assert described.ok and described.data["exports"] == [{"export": "made-up.csv", "kind": "csv"}], described.to_json()
    opened = box.dispatch(session, "data_open", {"export": "made-up.csv"})
    assert opened.ok and opened.data["exports"][0]["tables"][0]["rows"] == 3, opened.to_json()
    found = box.dispatch(session, "data_query", {"export": "made-up.csv", "columns": ["id"],
                                                 "where": [{"column": "amount", "op": "gte", "value": 15}]})
    reply = found.to_json()
    assert found.ok and found.data["rows"] == [[2], [3]] and reply["total"] == 2, reply
    assert "total" not in reply["data"] and "doc" not in reply, reply
csv.rename(folder / "moved.csv")
with Toolbox([*TOOLS, *DATA_TOOLS], formats=[FORMAT], groups=GROUPS, workers=0, data_dir=folder / "stores") as box:
    session = box.session()
    session.register_data("made-up.csv", csv, key=key)
    reopened = box.dispatch(session, "data_open", {"export": "made-up.csv"})
    assert reopened.ok and reopened.data["exports"][0]["tables"][0]["rows"] == 3, reopened.to_json()
# a ';' export with decimal commas and one record with an extra field keeps its header (round 64)
(folder / "semi.csv").write_text("region;amount;share\nNorth;10,5;0,25\nSouth;20,75;0,5\n"
                                 "East;3,25;0,125;extra\nWest;4,5;0,75\n", encoding="utf-8")
users = "user_id,dept,enabled\n1,sales,true\n2,sales,true\n3,ops,true\n4,ops,false\n5,hr,true\n"
(folder / "users.csv").write_text(users, encoding="utf-8")
(folder / "methods.csv").write_text("user_id,method\n1,fido2\n2,password\n3,fido2\n4,password\n",
                                    encoding="utf-8")
with Toolbox(DATA_TOOLS, formats=[FORMAT], workers=0, data_dir=folder / "stores") as box:
    prompt = box.system_prompt(tools=[tool.name for tool in DATA_TOOLS])
    assert PROMPT.strip() in prompt and WORKBOOK.strip() not in prompt and "Excel" not in prompt, prompt
    session = box.session(tools=[tool.name for tool in DATA_TOOLS])
    for name in ("semi.csv", "users.csv", "methods.csv"):
        session.register_data(name, folder / name)
    semi = box.dispatch(session, "data_open", {"export": "semi.csv"})
    entry = semi.to_json()["data"]["exports"][0]
    table = entry["tables"][0]
    assert semi.ok and entry["delimiter"] == ";" and table["rows"] == 4, semi.to_json()
    assert table["columns"][:3] == ["region", "amount", "share"], semi.to_json()
    assert table["types"][1:3] == ["float", "float"] and entry["extra_rows"] == 1, semi.to_json()
    counted = box.dispatch(session, "data_join", {
        "left": "users.csv", "right": "methods.csv", "on": "user_id", "kind": "anti",
        "right_where": {"column": "method", "op": "eq", "value": "fido2"},
        "where": {"column": "enabled", "op": "is_true"}, "group_by": "dept", "sort": {"column": "dept"}})
    assert counted.ok and counted.data["rows"] == [["hr", 1], ["sales", 1]], counted.to_json()
print("  data tools ok:", len(DATA_TOOLS), "tools; describe with no document, data_open and data_query",
      "of a made-up CSV, its keyed reopen with the file gone, a ';' CSV with decimal commas and an",
      "extra field, an anti join counted by group, and the data-only prompt")
# one long field read whole up to Limits.max_field_bytes (2 MiB), refused past it (round 65)
from ooxml_edit.tools.limits import Limits
notes = ("made-up note " * 3_000)[:33_000]
(folder / "long.csv").write_text(f"id,notes\n1,{notes}\n2,short\n", encoding="utf-8")
assert Limits().max_field_bytes == 2 * 1024 * 1024, Limits()
with Toolbox(DATA_TOOLS, formats=[FORMAT], workers=0, data_dir=folder / "long-stores",
             limits=Limits(max_result_chars=60_000)) as box:
    session = box.session()
    session.register_data("long.csv", folder / "long.csv")
    whole = box.dispatch(session, "data_query", {"export": "long.csv", "text_chars": 40_000})
    assert whole.ok and whole.data["rows"] == [[1, notes], [2, "short"]], str(whole.to_json())[:500]
with Toolbox(DATA_TOOLS, formats=[FORMAT], workers=0, data_dir=folder / "low-stores",
             limits=Limits(max_field_bytes=16_384)) as box:
    session = box.session()
    session.register_data("long.csv", folder / "long.csv")
    refused = box.dispatch(session, "data_open", {"export": "long.csv"})
    details = refused.error.details
    assert not refused.ok and details["given"] == 33_000 and details["limit"] == 16_384, refused.to_json()
    assert (details["setting"], details["record"], details["column"]) == ("max_field_bytes", 1, "notes"), details
print("  long field ok: 33,000 bytes read back whole; refused under max_field_bytes 16,384 with its",
      "whole length, record and column")
# the application's whole read of a made-up workbook's cells (round 63)
with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    made = box.dispatch(session, "new_document", {"kind": "xlsx", "name": "made-up.xlsx"})
    assert made.ok, made.to_json()
    cells = [{"address": "Sheet1!A1", "text": "Item"}, {"address": "Sheet1!B1", "text": "Qty"},
             {"address": "Sheet1!A2", "text": "Made-up A"}, {"address": "Sheet1!B2", "number": 3}]
    wrote = box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": cells})
    assert wrote.ok, wrote.to_json()
    whole = read_cells(session, "d1", "Sheet1!A1:B2")
    values = [[cell["v"] for cell in row] for row in whole["data"]["rows"]]
    assert values == [["Item", "Qty"], ["Made-up A", 3]], whole
print("  read_cells ok: the whole cells of a made-up workbook")
# 50,000 made-up rows written in one call, the write cap raised for it (round 66 release, phase 5 A1-A3)
import time
rows = [[{"number": i}, {"text": f"Made-up item {i}"}, {"number": i * 1.5}, {"date": "2026-12-16"},
         {"bool": i % 2 == 0}] for i in range(1, 50_001)]
with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0,
             limits=Limits(max_cells_per_write=300_000)) as box:
    session = box.session()
    made = box.dispatch(session, "new_document", {"kind": "xlsx", "name": "rows.xlsx"})
    assert made.ok, made.to_json()
    start = time.perf_counter()
    wrote = box.dispatch(session, "xlsx_write_table", {"doc": made.doc, "at": "Sheet1!A1", "table": True,
                                                       "headers": ["Id", "Item", "Amount", "Day", "Even"],
                                                       "rows": rows})
    took = time.perf_counter() - start
    assert wrote.ok, str(wrote.to_json())[:500]
    last = read_cells(session, made.doc, "Sheet1!A50001:B50001")
    assert [cell["v"] for cell in last["data"]["rows"][0][:2]] == [50_000, "Made-up item 50000"], last  # a table row reads whole
print(f"  write_table ok: 50,000 rows of 5 columns in one call, {took:.1f} s")
# the whole of a made-up 100,000-row sheet read with read_cells, its pages deep in the sheet
# starting at their own row (round 69, PR1)
rows = [[{"number": i}, {"text": f"Made-up item {i}"}, {"number": i * 0.5}] for i in range(1, 100_001)]
with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0,
             limits=Limits(max_cells_per_write=400_000)) as box:
    session = box.session()
    made = box.dispatch(session, "new_document", {"kind": "xlsx", "name": "deep.xlsx"})
    wrote = box.dispatch(session, "xlsx_write_table", {"doc": made.doc, "at": "Sheet1!A1",
                                                       "headers": ["Id", "Item", "Half"], "rows": rows})
    assert wrote.ok, str(wrote.to_json())[:500]
    start = time.perf_counter()
    whole = read_cells(session, made.doc, "Sheet1!A1:C100001")
    took = time.perf_counter() - start
    got = whole["data"]["rows"]
    assert len(got) == 100_001 and [cell["v"] for cell in got[-1]] == [100_000, "Made-up item 100000", 50_000], got[-1]
print(f"  read_cells ok: a made-up sheet of 100,000 rows of 3 columns read whole, {took:.1f} s")
PY
    "$work/$agent/bin/python" - "$work" <<'PY'
# xlsx-agent: a made-up 100,000-cell workbook with a picture read as Markdown with open_xlsx,
# its picture record with its sheet and anchor (round 71)
import io, struct, sys, time, zipfile, zlib
from pathlib import Path
from xlsx_agent.convert import NotAPackageError, open_xlsx
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"
XDR = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
CT = "application/vnd.openxmlformats-officedocument."
def png(width: int, height: int) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\0" + bytes([128]) * width for _ in range(height))
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
def rels(items: list[tuple[str, str, str]]) -> str:
    return f'<Relationships xmlns="{PKG}">' + "".join(
        f'<Relationship Id="{i}" Type="{R}/{k}" Target="{t}"/>' for i, k, t in items) + "</Relationships>"
rows_count, columns = 20_000, "ABCDE"
header = '<row r="1">' + "".join(f'<c r="{c}1" t="inlineStr"><is><t>Column {c}</t></is></c>' for c in columns) + "</row>"
body = "".join(f'<row r="{r}">' + f'<c r="A{r}" t="inlineStr"><is><t>Made-up item {r}</t></is></c>'
               + "".join(f'<c r="{c}{r}"><v>{r * k}</v></c>' for k, c in enumerate(columns[1:], 1)) + "</row>"
               for r in range(2, rows_count + 1))
drawing = (f'<xdr:wsDr xmlns:xdr="{XDR}" xmlns:a="{A}" xmlns:r="{R}"><xdr:oneCellAnchor><xdr:from><xdr:col>6</xdr:col>'
           '<xdr:colOff>0</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from><xdr:ext cx="1905000" cy="952500"/>'
           '<xdr:pic><xdr:nvPicPr><xdr:cNvPr id="2" name="Picture 2" descr="A made-up logo"/><xdr:cNvPicPr/></xdr:nvPicPr>'
           '<xdr:blipFill><a:blip r:embed="rIdP"/></xdr:blipFill><xdr:spPr/></xdr:pic><xdr:clientData/></xdr:oneCellAnchor></xdr:wsDr>')
out = io.BytesIO()
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("xl/workbook.xml", f'<workbook xmlns="{MAIN}" xmlns:r="{R}"><sheets><sheet name="Data" sheetId="1" r:id="rId1"/></sheets></workbook>')
    z.writestr("xl/_rels/workbook.xml.rels", rels([("rId1", "worksheet", "worksheets/sheet1.xml")]))
    z.writestr("xl/worksheets/sheet1.xml", f'<worksheet xmlns="{MAIN}" xmlns:r="{R}"><sheetData>{header}{body}</sheetData>'
               '<drawing r:id="rIdD"/></worksheet>')
    z.writestr("xl/worksheets/_rels/sheet1.xml.rels", rels([("rIdD", "drawing", "../drawings/drawing1.xml")]))
    z.writestr("xl/drawings/drawing1.xml", drawing)
    z.writestr("xl/drawings/_rels/drawing1.xml.rels", rels([("rIdP", "image", "../media/image1.png")]))
    z.writestr("xl/media/image1.png", png(64, 32))
    z.writestr("_rels/.rels", rels([("rId1", "officeDocument", "xl/workbook.xml")]))
    z.writestr("[Content_Types].xml", (
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>'
        f'<Override PartName="/xl/workbook.xml" ContentType="{CT}spreadsheetml.sheet.main+xml"/>'
        f'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="{CT}spreadsheetml.worksheet+xml"/>'
        f'<Override PartName="/xl/drawings/drawing1.xml" ContentType="{CT}drawing+xml"/></Types>'))
path = Path(sys.argv[1]) / "made-up-100k.xlsx"
path.write_bytes(out.getvalue())
start = time.perf_counter()
with open_xlsx(path) as book:
    text = "".join(book.markdown())
    pictures = book.pictures()
took = time.perf_counter() - start
assert text.startswith("Sheet: Data"), text[:200]
assert "| Column A | Column B |" in text and f"| Made-up item {rows_count} | {rows_count} | {rows_count * 2} |" in text
[picture] = pictures
assert (picture.sheet, picture.anchor, picture.heading, picture.pixels) == ("Data", "G2", "Data", (64, 32)), picture
assert text[picture.offset:].startswith("![A made-up logo](xl/media/image1.png")
try:
    with open_xlsx(b"not a package") as refused:
        "".join(refused.markdown())
except NotAPackageError:
    pass
else:
    raise AssertionError("bytes that are no package were read")
print(f"  open_xlsx ok: a made-up workbook of {rows_count * len(columns):,} cells read as {len(text):,} characters",
      f"of Markdown, its picture at Data!{picture.anchor}; {took:.2f} s")
PY
    "$work/$agent/bin/python" - <<'PY'
# xlsx-agent: open_xlsx of a made-up generated workbook whose formulas have no saved value: each
# shown as its formula in a code span, a shared formula moved to its cell (round 72)
import io, zipfile
from xlsx_agent.convert import open_xlsx
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"
CT = "application/vnd.openxmlformats-officedocument.spreadsheetml."
def s(ref: str, text: str) -> str:
    return f'<c r="{ref}" t="inlineStr"><is><t>{text}</t></is></c>'
rows = ('<row r="1">' + s("A1", "Item") + s("B1", "Units") + s("C1", "Double") + "</row>"
        '<row r="2">' + s("A2", "Made-up north") + '<c r="B2"><v>12</v></c><c r="C2"><f t="shared" ref="C2:C3" si="0">B2*2</f><v></v></c></row>'
        '<row r="3">' + s("A3", "Made-up south") + '<c r="B3"><v>7</v></c><c r="C3"><f t="shared" si="0"/><v></v></c></row>'
        '<row r="4">' + s("A4", "Made-up total") + '<c r="B4"><f>SUM(B2:B3)</f><v></v></c><c r="C4"><f>2*3</f><v>6</v></c></row>')
out = io.BytesIO()
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("xl/workbook.xml", f'<workbook xmlns="{MAIN}" xmlns:r="{R}"><sheets><sheet name="Gen" sheetId="1" r:id="rId1"/></sheets></workbook>')
    z.writestr("xl/_rels/workbook.xml.rels", f'<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{R}/worksheet" '
               'Target="worksheets/sheet1.xml"/></Relationships>')
    z.writestr("xl/worksheets/sheet1.xml", f'<worksheet xmlns="{MAIN}"><sheetData>{rows}</sheetData></worksheet>')
    z.writestr("_rels/.rels", f'<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{R}/officeDocument" '
               'Target="xl/workbook.xml"/></Relationships>')
    z.writestr("[Content_Types].xml", (
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        f'<Override PartName="/xl/workbook.xml" ContentType="{CT}sheet.main+xml"/>'
        f'<Override PartName="/xl/worksheets/sheet1.xml" ContentType="{CT}worksheet+xml"/></Types>'))
with open_xlsx(out.getvalue()) as book:
    text = "".join(book.markdown())
for expected in ("| Made-up north | 12 | `=B2*2` |", "| Made-up south | 7 | `=B3*2` |", "| Made-up total | `=SUM(B2:B3)` | 6 |"):
    assert expected in text, (expected, text)
print("  unsaved formulas ok: a made-up generated workbook's formulas with no saved value shown as `=formula`,",
      "a shared formula moved to its cell, a saved value as before")
PY
    "$work/$agent/bin/python" - <<'PY'
# xlsx-agent: a format code written by xlsx_format read back by read_cells as given (not as a
# built-in id Excel shows otherwise), fractions shown as Excel shows them in open_xlsx's Markdown,
# and open_xlsx's public counters()
# (round 72 follow-ups, v2026.12.20.3)
from ooxml_edit.tools import Toolbox
from xlsx_agent.convert import open_xlsx
from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS, read_cells
# `#` shows nothing for a zero integer part; the space after it stays
CODES = [("Sheet1!A1", 0.6045196759, "# ??/??", " 26/43"), ("Sheet1!A2", 0.5, "?/10", "5/10"),
         ("Sheet1!A3", -1234.5, "#,##0.00;(#,##0.00)", "(1,234.50)")]
with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    assert box.dispatch(session, "new_document", {"kind": "xlsx", "name": "made-up-formats.xlsx"}).ok
    cells = [{"address": target, "number": value} for target, value, _, _ in CODES]
    assert box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": cells}).ok
    for target, _, code, _ in CODES:
        done = box.dispatch(session, "xlsx_format", {"doc": "d1", "target": [target], "number_format": code})
        assert done.ok, (code, done.error)
    saved = session.save("d1").data
    again = box.session()
    doc = again.open(saved, "made-up-formats.xlsx")
    rows = read_cells(again, doc, "Sheet1!A1:A3", formats=True)["data"]["rows"]
for (target, _, code, _), [cell] in zip(CODES, rows):
    assert cell.get("format") == code, (target, code, cell)
with open_xlsx(saved) as book:
    assert book.counters() is None, "counters() before a reading"
    text = "".join(book.markdown())
    counted = book.counters()
for target, _, code, shown in CODES:
    assert f"| {shown} |" in text, (target, code, shown, text)
assert "55/91" not in text, text
assert isinstance(counted, dict) and {"outstanding_peak", "held_peak"} <= counted.keys(), counted
assert all(isinstance(v, int) for v in counted.values()), counted
print("  formats ok: 0.6045196759 in `# ??/??` shows 26/43, 0.5 in `?/10` shows 5/10;",
      "`#,##0.00;(#,##0.00)` written and read back as given; open_xlsx counters() None before the",
      f"reading, {len(counted)} after")
PY
    "$work/$agent/bin/python" - <<'PY'
# xlsx-agent: a made-up register whose defaults are filled down past its last entry, as Markdown:
# its identical rows written once with repeated_rows="once", each with the default (round 73)
from ooxml_edit.tools import Toolbox
from xlsx_agent.convert import open_xlsx
from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS
entries, filled = 3, 1_500  # within the cells one call writes by default
rows = [[{"text": f"Made-up pump {n}"}, {"text": "Closed"}, {"number": n}] for n in range(1, entries + 1)]
rows += [[{"text": "-"}, {"text": "Open"}, {"number": 0}]] * filled
with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    assert box.dispatch(session, "new_document", {"kind": "xlsx", "name": "made-up-register.xlsx"}).ok
    wrote = box.dispatch(session, "xlsx_write_table", {"doc": "d1", "at": "Sheet1!A1",
                                                       "headers": ["Item", "Status", "Days open"], "rows": rows})
    assert wrote.ok, str(wrote.to_json())[:500]
    saved = session.save("d1").data
with open_xlsx(saved) as book:
    full = "".join(book.markdown())
    every = book.counters()
    once = "".join(book.markdown(repeated_rows="once"))
    counted = book.counters()
    try:
        book.markdown(repeated_rows="twice")
    except ValueError:
        pass
    else:
        raise AssertionError("repeated_rows='twice' was taken")
first = entries + 2  # the sheet's row of the first filled one: a header and the entries before it
note = f"| (rows {first + 1}\N{EN DASH}{first + filled - 1}: the same as row {first}) |  |  |"
assert note in once and once.count("| Open |") == 1, once[-400:]
assert full.count("| Open |") == filled and "the same as row" not in full, full[-400:]
assert every["rows_repeated"] == 0 and counted["rows_repeated"] == filled - 1, (every, counted)
assert counted["rows"] + counted["rows_repeated"] == every["rows"], (every, counted)
print(f"  repeated rows ok: {filled:,} identical rows are {len(full):,} characters, written once {len(once):,}")
PY
    "$work/$agent/bin/python" - <<'PY'
# xlsx-agent: numbers stored as text averaged from a dataset as from its table (round 74)
from ooxml_edit.tools import Toolbox
from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS
with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    def ok(tool, **arguments):
        result = box.dispatch(session, tool, arguments)
        assert result.ok, (tool, str(result.to_json())[:800])
        return result
    ok("new_document", kind="xlsx", name="made-up-levels.xlsx")
    rows = [[{"text": f"Made-up {n:02d}"}, {"text": str(n % 3 + 1)}] for n in range(1, 46)]
    ok("xlsx_write_table", doc="d1", at="Sheet1!A1", headers=["item", "level"], rows=rows, table=True, name="Levels")
    ok("xlsx_derive", doc="d1", id="levels", group_by=["item", "level"], measures=[{"fn": "count", "as": "n"}],
       **{"from": "t:Levels"})
    mean = {"doc": "d1", "measures": [{"fn": "mean", "column": "level", "as": "average"}], "coerce": ["number_as_text"]}
    got = []
    for id, source in (("a", "t:Levels"), ("b", "d:levels")):
        ok("xlsx_derive", id=id, **{"from": source}, **mean)
        got.append(session.dataset(f"d:{id}").dataset.rows)
    assert got[0] == got[1] and float(got[0][0][0]) == 2.0, got
print("  numbers stored as text ok: a dataset's column averaged as its table's")
PY
    "$work/$agent/bin/python" - <<'PY'
# xlsx-agent: formulas typed as a person types them, stored as Excel stores them (v2026.12.25.1)
import io, re, zipfile
from html import unescape
from ooxml_edit.tools import Toolbox
from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS
TYPED = {"=XLOOKUP(E1,A2:A3,B2:B3)": "_xlfn.XLOOKUP(E1,A2:A3,B2:B3)",
         "=LET(x,B2,x+1)": "_xlfn.LET(_xlpm.x,B2,_xlpm.x+1)",
         "=SORT(B2:B3)": "_xlfn._xlws.SORT(B2:B3)", "=SUM(B2:B3)": "SUM(B2:B3)"}
with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    def ok(tool, **arguments):
        result = box.dispatch(session, tool, arguments)
        assert result.ok, (tool, str(result.to_json())[:800])
        return result
    ok("new_document", kind="xlsx", name="made-up-orders.xlsx")
    rows = [[{"text": item}, {"number": n}, {"formula": "=[@Qty]*2"}] for item, n in (("Lamp", 3), ("Rug", 5))]
    ok("xlsx_write_table", doc="d1", at="Sheet1!A1", headers=["Item", "Qty", "Double"], rows=rows, table=True, name="Orders")
    cells = [{"address": f"Sheet1!G{n}", "formula": text} for n, text in enumerate(TYPED, 1)]
    wrote = ok("xlsx_set_cells", doc="d1", cells=cells)
    assert "one_of_many" in str(wrote.to_json()["warnings"]), wrote.to_json()
    refused = box.dispatch(session, "xlsx_set_cells", {"doc": "d1", "cells": [{"address": "Sheet1!G9", "formula": "=[@Qty]"}]})
    assert not refused.ok and "bad_formula" in str(refused.to_json()), refused.to_json()
    with zipfile.ZipFile(io.BytesIO(session.save("d1").data)) as saved:
        sheet = saved.read("xl/worksheets/sheet1.xml").decode()
stored = [unescape(f) for f in re.findall(r"<f[^>]*>([^<]+)</f>", sheet)]
assert stored.count("Orders[[#This Row],[Qty]]*2") == 2 and set(TYPED.values()) <= set(stored), stored
print("  typed formulas ok: [@Qty], XLOOKUP, LET and SORT stored as Excel stores them, SORT with a warning")
PY
    "$work/$agent/bin/python" - <<'PY'
# xlsx-agent: formulas calculated after an edit, in every read and in the saved file; what is not
# calculated has no old value and says why; TODAY in the session's time zone (v2026.12.26)
import datetime, io, zipfile
from ooxml_edit.tools import Toolbox
from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS, read_cells
noon = datetime.datetime(2026, 6, 1, 23, 30, tzinfo=datetime.timezone.utc)  # the 2nd in Amsterdam
with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session(clock=lambda: noon, time_zone="Europe/Amsterdam")
    def ok(tool, **arguments):
        result = box.dispatch(session, tool, arguments)
        assert result.ok, (tool, str(result.to_json())[:800])
        return result
    ok("new_document", kind="xlsx", name="made-up-totals.xlsx")
    ok("xlsx_write_table", doc="d1", at="Sheet1!A1", headers=["Item", "Qty"], table=True, name="Orders",
       rows=[[{"text": item}, {"number": n}] for item, n in (("Lamp", 3), ("Rug", 5), ("Vase", 7))])
    formulas = ["=SUM(Orders[Qty])", "=D1*2", '=VLOOKUP("Rug",A2:B4,2,FALSE)', "=DAY(TODAY())", "=XLOOKUP(\"Rug\",A2:A4,B2:B4)",
                "=SUBTOTAL(9,B2:B4)", "=MEDIAN(B2:B4)", '=TEXT(0.256,"0.0%")', "=LOOKUP(9.99E+307,B:B)", "=NOPE(1)"]
    ok("xlsx_set_cells", doc="d1", cells=[{"address": f"Sheet1!D{n}", "formula": f} for n, f in enumerate(formulas, 1)])
    def values():
        data = read_cells(session, "d1", "Sheet1!D1:D10")["data"]
        return [row[0].get("v") for row in data["rows"]], data["not_calculated"]
    got, why = values()
    assert got == [15, 30, 5, 2, 5, 15, 5, "25.6%", 7, None], got
    assert [(w["reason"], w["count"]) for w in why] == [("unknown_function", 1)] and "NOPE" in str(why), why
    ok("xlsx_set_cells", doc="d1", cells=[{"address": "Sheet1!B3", "number": 50}])
    assert values()[0] == [60, 120, 50, 2, 50, 60, 7, "25.6%", 7, None], values()
    with zipfile.ZipFile(io.BytesIO(session.save("d1").data)) as saved:
        sheet = saved.read("xl/worksheets/sheet1.xml").decode()
        assert "fullCalcOnLoad" in saved.read("xl/workbook.xml").decode()
    assert "<v>60</v>" in sheet and "<v>120</v>" in sheet, sheet[:2000]
    ok("xlsx_write_table", doc="d1", at="Sheet1!G1", headers=["Part", "Berth"], table=True, name="Parts",
       rows=[[{"text": key}, {"text": berth}] for key, berth in (("007", "North"), ("012", "South"), ("021", "South"))])
    near = str(ok("xlsx_read", doc="d1", target="t:Parts/7").to_json())
    assert "North" in near and "007" in near and "South" not in near, near
print("  calculated values ok: a total of a table, what rests on it and a look-up follow an edit, in reads and in the",
      "saved file; TODAY in Amsterdam; XLOOKUP, SUBTOTAL, MEDIAN, TEXT and a column's last number; an unknown",
      "function not calculated, with the reason; a row found by its key without the zeros")
PY
    "$work/$agent/bin/python" - <<'PY'
# xlsx-agent[arrow]: a made-up 200,000-cell sheet read with read_rows in its three forms, a page
# at a time (a text in a whole-number column after the first page: null and cut["unfit"] in
# Arrow, the text itself in values), and whole with read_cells, no size refusal (round 69)
import datetime, time
import pyarrow as pa
from ooxml_edit.tools import Limits, Toolbox
from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS, read_cells, read_rows
count, odd = 40_000, 30_000
rows = [[{"number": i} if i != odd else {"text": "n/a"}, {"text": f"Made-up item {i}"}, {"number": i * 0.25},
         {"date": "2026-12-20"}, {"bool": i % 2 == 0}] for i in range(1, count + 1)]
with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0,
             limits=Limits(max_cells_per_write=250_000)) as box:
    session = box.session()
    made = box.dispatch(session, "new_document", {"kind": "xlsx", "name": "bulk.xlsx"})
    wrote = box.dispatch(session, "xlsx_write_table", {"doc": made.doc, "at": "Sheet1!A1",
                                                       "headers": ["Id", "Item", "Quarter", "Day", "Even"], "rows": rows})
    assert wrote.ok, str(wrote.to_json())[:500]
    target = f"Sheet1!A2:E{count + 1}"
    took = {}
    for form in ("values", "cells", "arrow"):
        start = time.perf_counter()
        pages = list(read_rows(session, made.doc, target, form=form))
        took[form] = time.perf_counter() - start
        assert [p.first_row for p in pages] == [1, 10_001, 20_001, 30_001], [p.first_row for p in pages]
        assert sum(len(p) if form == "arrow" else len(p.rows) for p in pages) == count
        if form == "values":
            values = [row for p in pages for row in p.rows]
            assert values[0] == [1, "Made-up item 1", 0.25, datetime.date(2026, 12, 20), False], values[0]
            assert values[odd - 1][0] == "n/a" and all(p.cut is None for p in pages), values[odd - 1]
        elif form == "cells":
            assert pages[0].rows[0][1]["v"] == "Made-up item 1" and pages[0].data is not None, pages[0].rows[0]
        else:
            table = pa.Table.from_batches(p.rows for p in pages)
            assert [str(t) for t in table.schema.types] == ["int64", "string", "double", "date32[day]", "bool"], table.schema
            column = table.column(0).to_pylist()
            assert column[0] == 1 and column[odd - 1] is None and column[-1] == count, column[odd - 1]
            assert [p.cut for p in pages[:2]] == [None, None], [p.cut for p in pages]
            unfit = pages[2].cut["unfit"]
            assert unfit["count"] == 1 and unfit["first"] == [f"A, row {odd}"], pages[2].cut
    start = time.perf_counter()
    whole = read_cells(session, made.doc, target)  # Limits.max_read_cells is off: no refusal
    took["read_cells"] = time.perf_counter() - start
    assert len(whole["data"]["rows"]) == count and whole["pages"] == count // 1_000, whole["pages"]
print(f"  read_rows ok: a made-up sheet of {count * 5:,} cells in 4 pages; values {took['values']:.2f} s,",
      f"cells {took['cells']:.2f} s, arrow {took['arrow']:.2f} s (a text after page 1 null, cut['unfit'] 1);",
      f"read_cells whole in {whole['pages']} pages, no refusal, {took['read_cells']:.2f} s")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# xlsx-agent: the first small write on a made-up 1,000,000-cell sheet just opened, a range read
# right after it and the next write, each timed; the cells read back after a save (efficiency E3 part 2)
import sys, time
from ooxml_edit.tools import Toolbox
from xlsx_agent.tools import FORMAT, GROUPS, NEW_DOCUMENT, TOOLS, read_cells
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
count = 1_000_000
data = budgets.book(count)
took = {}
def timed(step: str, call):
    start = time.perf_counter()
    result = call()
    took[step] = time.perf_counter() - start
    return result
with Toolbox([*TOOLS, NEW_DOCUMENT], formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    doc = timed("open", lambda: session.open(data, "made-up-big.xlsx"))
    wrote = timed("write", lambda: box.dispatch(session, "xlsx_set_cells", {"doc": doc, "cells": [
        {"address": "Data!B3", "text": "Made-up change"}, {"address": "Data!L2", "number": 41}]}))
    assert wrote.ok, wrote.to_json()
    read = timed("read", lambda: box.dispatch(session, "xlsx_read", {"doc": doc, "target": "Data!A1:F20"}))
    assert read.ok and "Made-up change" in str(read.to_json()), str(read.to_json())[:500]
    again = timed("next write", lambda: box.dispatch(session, "xlsx_set_cells", {"doc": doc, "cells": [
        {"address": "Data!L3", "number": 42}]}))
    assert again.ok, again.to_json()
    saved = session.save(doc).data
    reopened = box.session()
    kept = reopened.open(saved, "made-up-big.xlsx")
    last = count // 10
    first = read_cells(reopened, kept, "Data!A1:L3")["data"]["rows"]
    end = read_cells(reopened, kept, f"Data!A{last}:B{last}")["data"]["rows"]
    assert (first[2][1]["v"], first[1][11]["v"], first[2][11]["v"]) == ("Made-up change", 41, 42), first
    assert first[0][0]["v"] == "Id" and end[0][0]["v"] is not None, (first[0], end)
print(f"  first write ok: a made-up sheet of {count:,} cells opened in {took['open']:.2f} s; first write of 2 cells",
      f"{took['write']:.2f} s, a range read right after {took['read']:.3f} s, the next write",
      f"{took['next write']:.3f} s; saved and read back")
PY
  fi
  # docx-agent: a made-up document's text drawn as outlines by docx2svg (phase 5, Python inventory PR 8)
  if [ "$agent" = docx-agent ]; then
    "$work/$agent/bin/python" - <<'PY'
import docx2svg
from docx2svg.png import Outlined, outline_svg
from docx_agent.tools import FORMAT, GROUPS, TOOLS
from ooxml_edit.tools import Toolbox
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    made = box.dispatch(session, "new_document", {"kind": "docx", "name": "made-up.docx"})
    assert made.ok, made.to_json()
    added = box.dispatch(session, "word_insert_markdown",
                         {"doc": made.doc, "at": "end", "markdown": "# Made-up report\n\nA made-up paragraph of text."})
    assert added.ok, added.to_json()
    docx = session.save(made.doc).data
svgs = docx2svg.convert_docx_to_svg(docx, docx2svg.ConvertOptions(text="outlines"))
assert svgs and "<text" not in svgs[0] and "<path" in svgs[0], svgs[0][:500]
plain = docx2svg.convert_docx_to_svg(docx)
done = outline_svg(plain[0])
assert isinstance(done, Outlined) and "<text" not in done.svg and not done.kept, done.kept
print(f"  outlines ok: a made-up document's {len(svgs)} page(s) drawn with text as outlines;",
      f"outline_svg gives Outlined with {len(done.glyphs)} glyph(s)")
PY
    # a made-up document with a table, a footnote, a header and a comment read as Markdown where
    # it lies (round 67)
    "$work/$agent/bin/python" - "$work" <<'PY'
import io, sys, zipfile
from pathlib import Path
from docx_agent.convert import NotAWordPackageError, open_docx
W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
REL = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
MAIN = "application/vnd.openxmlformats-officedocument.wordprocessingml."
def p(text: str) -> str:
    return f'<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>'
def cell(text: str) -> str:
    return f"<w:tc>{p(text)}</w:tc>"
table = ("<w:tbl>" + "".join(f"<w:tr>{cell(a)}{cell(b)}</w:tr>"
                             for a, b in [("Region", "Units"), ("North", "12"), ("South", "7")]) + "</w:tbl>")
body = (p("Made-up quarterly note")
        + '<w:p><w:r><w:t xml:space="preserve">Sales </w:t></w:r><w:commentRangeStart w:id="0"/>'
          '<w:r><w:t>grew by half</w:t></w:r><w:commentRangeEnd w:id="0"/>'
          '<w:r><w:commentReference w:id="0"/></w:r><w:r><w:footnoteReference w:id="1"/></w:r></w:p>'
        + table
        + f'<w:sectPr><w:headerReference w:type="default" r:id="rIdH"/></w:sectPr>')
parts = {
    "[Content_Types].xml": (
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/>'
        f'<Override PartName="/word/document.xml" ContentType="{MAIN}document.main+xml"/>'
        f'<Override PartName="/word/footnotes.xml" ContentType="{MAIN}footnotes+xml"/>'
        f'<Override PartName="/word/header1.xml" ContentType="{MAIN}header+xml"/>'
        f'<Override PartName="/word/comments.xml" ContentType="{MAIN}comments+xml"/></Types>'),
    "_rels/.rels": (
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        f'<Relationship Id="rId1" Type="{REL}officeDocument" Target="word/document.xml"/></Relationships>'),
    "word/_rels/document.xml.rels": (
        '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
        f'<Relationship Id="rIdF" Type="{REL}footnotes" Target="footnotes.xml"/>'
        f'<Relationship Id="rIdH" Type="{REL}header" Target="header1.xml"/>'
        f'<Relationship Id="rIdC" Type="{REL}comments" Target="comments.xml"/></Relationships>'),
    "word/document.xml": f'<w:document xmlns:w="{W}" xmlns:r="{R}"><w:body>{body}</w:body></w:document>',
    "word/footnotes.xml": (f'<w:footnotes xmlns:w="{W}"><w:footnote w:id="1">{p("Made-up source, 2026.")}'
                           "</w:footnote></w:footnotes>"),
    "word/header1.xml": f'<w:hdr xmlns:w="{W}">{p("Made-up Ltd")}</w:hdr>',
    "word/comments.xml": (f'<w:comments xmlns:w="{W}"><w:comment w:id="0" w:author="Ann">{p("Source?")}'
                          "</w:comment></w:comments>"),
}
out = io.BytesIO()
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for name, text in parts.items():
        z.writestr(name, text)
path = Path(sys.argv[1]) / "made-up-note.docx"
path.write_bytes(out.getvalue())
with open_docx(path, comments=True) as doc:
    assert doc.counters() is None, "counters() before a reading"
    text = "".join(doc.markdown(64))
    pictures, embedded = doc.pictures(), doc.embedded()
    counted = doc.counters()  # public since v2026.12.20.3
assert isinstance(counted, dict) and {"outstanding_peak", "held_peak"} <= counted.keys(), counted
assert all(isinstance(v, int) for v in counted.values()), counted
for expected in ("Made-up quarterly note", "| North | 12 |", "[^1]", "Made-up source, 2026.", "Made-up Ltd",
                 "> Comment (Ann): Source?", '> On: "grew by half"'):
    assert expected in text, (expected, text)
assert pictures == [] and embedded == [], (pictures, embedded)
try:
    with open_docx(b"not a package") as refused:
        "".join(refused.markdown())
except NotAWordPackageError:
    pass
else:
    raise AssertionError("bytes that are no package were read")
print(f"  convert ok: a made-up document with a table, a footnote, a header and a comment read as",
      f"{len(text)} characters of Markdown, the comment with its anchor; no package refused;",
      f"counters() None before the reading, {len(counted)} counters after")
PY
    "$work/$agent/bin/python" - "$work" <<'PY'
# docx-agent: pictures described by futures answered out of order, a picture prepared, and
# word_inspect's outline and pages (rounds 70 and 71)
import concurrent.futures, io, struct, sys, time, zipfile, zlib
from pathlib import Path
from docx_agent.convert import NotAWordPackageError, Prepared, open_docx
from ooxml_edit.streams import NotAPackageError
from docx_agent.tools import FORMAT, GROUPS, TOOLS
from ooxml_edit.tools import Toolbox
def png(width: int, height: int, shade: int) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\0" + bytes([shade]) * width for _ in range(height))
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
WP = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
PIC = "http://schemas.openxmlformats.org/drawingml/2006/picture"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"
def picture(n: int) -> str:
    return (f'<w:p><w:r><w:drawing><wp:inline><wp:extent cx="952500" cy="476250"/>'
            f'<wp:docPr id="{n}" name="Picture {n}" descr="Made-up figure {n}"/><a:graphic><a:graphicData uri="{PIC}">'
            f'<pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="Picture {n}"/><pic:cNvPicPr/></pic:nvPicPr>'
            f'<pic:blipFill><a:blip r:embed="rIdP{n}"/></pic:blipFill><pic:spPr/></pic:pic></a:graphicData>'
            "</a:graphic></wp:inline></w:drawing></w:r></w:p>")
body = "".join(f'<w:p><w:r><w:t>Made-up section {n}</w:t></w:r></w:p>{picture(n)}' for n in range(1, 7))
out = io.BytesIO()
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("[Content_Types].xml", (
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>'
        '<Override PartName="/word/document.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'))
    z.writestr("_rels/.rels", f'<Relationships xmlns="{PKG}"><Relationship Id="rId1" '
               f'Type="{R}/officeDocument" Target="word/document.xml"/></Relationships>')
    z.writestr("word/_rels/document.xml.rels", f'<Relationships xmlns="{PKG}">' + "".join(
        f'<Relationship Id="rIdP{n}" Type="{R}/image" Target="media/image{n}.png"/>' for n in range(1, 7))
        + "</Relationships>")
    z.writestr("word/document.xml", f'<w:document xmlns:w="{W}" xmlns:r="{R}" xmlns:wp="{WP}" xmlns:a="{A}" '
               f'xmlns:pic="{PIC}"><w:body>{body}<w:sectPr/></w:body></w:document>')
    for n in range(1, 7):
        z.writestr(f"word/media/image{n}.png", png(3000 if n == 1 else 40, 2000 if n == 1 else 30, 40 * n))
path = Path(sys.argv[1]) / "made-up-figures.docx"
path.write_bytes(out.getvalue())
delays = {1: 0.12, 2: 0.0, 3: 0.08, 4: 0.02, 5: 0.05, 6: 0.0}
def describe(n: int) -> str:
    time.sleep(delays[n])
    return f"Figure {n}: a made-up grey block."
with open_docx(path) as doc:
    expected = "".join(doc.markdown(picture_text={n: describe(n) for n in range(1, 7)}))
start = time.perf_counter()
finished: list[int] = []
with concurrent.futures.ThreadPoolExecutor(6) as pool, open_docx(path) as doc:
    def ask(n: int):
        future = pool.submit(describe, n)
        future.add_done_callback(lambda _f, n=n: finished.append(n))
        return future
    text = "".join(doc.markdown(picture_text=ask, ahead=4))
    pictures = doc.pictures()
    prepared = doc.prepare(pictures[0], max_side=512, tile=512)
    tiles = list(prepared.tiles())
took = time.perf_counter() - start
assert text == expected, "futures answered out of order give the same text"
assert finished != sorted(finished), finished
assert all(text[p.offset:].startswith("![") for p in pictures) and len(pictures) == 6
assert all(f"Figure {n}: a made-up grey block." in text for n in range(1, 7))
assert isinstance(prepared, Prepared) and prepared.source_pixels == (3000, 2000) and max(prepared.overview.pixels) <= 512
assert len(tiles) == len(prepared.grid) > 1, (len(tiles), len(prepared.grid))
assert issubclass(NotAWordPackageError, NotAPackageError)
print(f"  pictures ok: 6 pictures described by futures answered out of order ({finished}), the same text;",
      f"a 3000x2000 picture prepared as a {prepared.overview.format} overview and {len(tiles)} tiles; {took:.2f} s")
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    doc = box.dispatch(session, "new_document", {"kind": "docx", "name": "long.docx"}).doc
    markdown = "\n\n".join(f"Paragraph {k} of a made-up report, long enough to fill pages soon." for k in range(400))
    assert box.dispatch(session, "word_insert_markdown", {"doc": doc, "at": "end", "markdown": markdown}).ok
    start = time.perf_counter()
    whole = box.dispatch(session, "word_inspect", {"doc": doc, "target": "body"})
    blocks, cursor, pages = [], "", 0
    while cursor is not None:
        page = box.dispatch(session, "word_inspect", {"doc": doc, "target": "body", "cursor": cursor})
        assert page.ok, page.to_json()
        blocks.extend(page.data["blocks"])
        cursor, pages = page.next_cursor, pages + 1
    outline = box.dispatch(session, "word_inspect", {"doc": doc, "target": "body", "detail": "outline"})
    took = time.perf_counter() - start
    assert pages > 1 and blocks == whole.data["blocks"], pages
    assert outline.ok and len(outline.to_text()) * 4 <= len(whole.to_text())
print(f"  word_inspect ok: 400 paragraphs in {pages} pages joined to the whole reply; the outline",
      f"{len(outline.to_text()) / len(whole.to_text()):.2f} of it; {took:.2f} s")
PY
    "$work/$agent/bin/python" - "$work" "$root" <<'PY'
# docx-agent: a picture in a table cell described in the cell or after the table
# (cell_descriptions), a describer given the text before its marker and the record
# (before_chars), TIFFs (strip, palette, CMYK) and lossless JPEGs prepared (round 72)
import io, struct, sys, time, zipfile, zlib
from pathlib import Path
from docx_agent.convert import Picture, open_docx
def png(width: int, height: int) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\0" + bytes([90]) * width for _ in range(height))
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
def tiff(width: int, height: int, rows: int = 2) -> bytes:
    """A made-up little-endian RGB TIFF, 8 bits, uncompressed, in strips of `rows` rows."""
    pixel = lambda x, y: bytes((x * 40 % 256, y * 50 % 256, 200))
    strips = [b"".join(pixel(x, y) for y in range(top, min(top + rows, height)) for x in range(width))
              for top in range(0, height, rows)]
    entries = [(256, 3, [width]), (257, 3, [height]), (258, 3, [8, 8, 8]), (259, 3, [1]), (262, 3, [2]),
               (273, 4, [0] * len(strips)), (277, 3, [3]), (278, 3, [rows]), (279, 4, [len(s) for s in strips])]
    packed = lambda kind, vals: struct.pack(f"<{len(vals)}{'H' if kind == 3 else 'I'}", *vals)
    values_at = 8 + 2 + 12 * len(entries) + 4
    data_at = values_at + sum(len(packed(k, v)) for _, k, v in entries if len(packed(k, v)) > 4)
    offsets = [data_at + sum(len(s) for s in strips[:i]) for i in range(len(strips))]
    ifd, values = struct.pack("<H", len(entries)), b""
    for tag, kind, vals in entries:
        raw = packed(kind, offsets if tag == 273 else vals)
        if len(raw) <= 4:
            ifd += struct.pack("<HHI", tag, kind, len(vals)) + raw.ljust(4, b"\0")
        else:
            ifd += struct.pack("<HHII", tag, kind, len(vals), values_at + len(values))
            values += raw
    return b"II*\0" + struct.pack("<I", 8) + ifd + b"\0\0\0\0" + values + b"".join(strips)
W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
WP = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
PIC = "http://schemas.openxmlformats.org/drawingml/2006/picture"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"
def p(text: str) -> str:
    return f'<w:p><w:r><w:t xml:space="preserve">{text}</w:t></w:r></w:p>'
drawing = (f'<w:p><w:r><w:drawing><wp:inline><wp:extent cx="952500" cy="476250"/>'
           f'<wp:docPr id="1" name="Picture 1" descr="A made-up screen"/><a:graphic><a:graphicData uri="{PIC}">'
           f'<pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="Picture 1"/><pic:cNvPicPr/></pic:nvPicPr>'
           f'<pic:blipFill><a:blip r:embed="rIdP1"/></pic:blipFill><pic:spPr/></pic:pic></a:graphicData>'
           "</a:graphic></wp:inline></w:drawing></w:r></w:p>")
table = ("<w:tbl>" + f"<w:tr><w:tc>{p('Step')}</w:tc><w:tc>{p('Screen')}</w:tc></w:tr>"
         + f"<w:tr><w:tc>{p('Made-up step one')}</w:tc><w:tc>{drawing}</w:tc></w:tr></w:tbl>")
body = p("Made-up manual, section 4") + p("The screen after the first step:") + table + p("Made-up closing line")
fixtures = Path(sys.argv[2]) / "crates/ooxml-prepare/tests/data"
media = {"word/media/image1.png": png(40, 30), "word/media/scan.tiff": tiff(6, 5),
         "word/media/palette.tiff": (fixtures / "tiff/palette8_lzw.tif").read_bytes(),
         "word/media/cmyk.tiff": (fixtures / "tiff/cmyk8_lzw.tif").read_bytes(),
         "word/media/lossless8.jpg": (fixtures / "lossless/rgb_8.jpg").read_bytes(),
         "word/media/lossless16.jpg": (fixtures / "lossless/grey_16.jpg").read_bytes(),
         "word/media/arithmetic.jpg": (fixtures / "lossless/arithmetic.jpg").read_bytes()}
out = io.BytesIO()
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("[Content_Types].xml", (
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>'
        '<Default Extension="tiff" ContentType="image/tiff"/><Default Extension="jpg" ContentType="image/jpeg"/>'
        '<Override PartName="/word/document.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'))
    z.writestr("_rels/.rels", f'<Relationships xmlns="{PKG}"><Relationship Id="rId1" '
               f'Type="{R}/officeDocument" Target="word/document.xml"/></Relationships>')
    z.writestr("word/_rels/document.xml.rels", f'<Relationships xmlns="{PKG}"><Relationship Id="rIdP1" '
               f'Type="{R}/image" Target="media/image1.png"/></Relationships>')
    z.writestr("word/document.xml", f'<w:document xmlns:w="{W}" xmlns:r="{R}" xmlns:wp="{WP}" xmlns:a="{A}" '
               f'xmlns:pic="{PIC}"><w:body>{body}<w:sectPr/></w:body></w:document>')
    for name, data in media.items():
        z.writestr(name, data)
path = Path(sys.argv[1]) / "made-up-manual.docx"
path.write_bytes(out.getvalue())
transcribed = "The made-up screen lists:\n\n- Open the form\n- Fill in the made-up fields"
def read(cells: str, answer: str) -> str:
    with open_docx(path) as doc:
        return "".join(doc.markdown(picture_text={1: answer}, cell_descriptions=cells))
inline = read("inline", transcribed)
with open_docx(path) as doc:
    assert inline == "".join(doc.markdown(picture_text={1: transcribed})), "inline is the default, unchanged"
assert "[^picture-1]" not in inline and "The made-up screen lists:<br>" in inline, inline
after = read("after_table", transcribed)
pointer, note = after.index("[^picture-1]"), after.index("[^picture-1]: The made-up screen lists:")
assert pointer < after.index("Made-up closing line") and pointer < note, after
assert "\n    - Open the form\n" in after[note:], after[note:]
auto_long, auto_short = read("auto", transcribed), read("auto", "A made-up grey block")
assert auto_long == after and "[^picture-1]" not in auto_short and "A made-up grey block" in auto_short
try:
    read("below", "x")
except ValueError as refused:
    assert "inline" in str(refused) and "after_table" in str(refused), refused
else:
    raise AssertionError("an unknown cell_descriptions was taken")
# before_chars: the describer is given the request, with the record and the text before its marker
seen = {}
def describe(n: int, request) -> str:
    seen[n] = request
    return "A made-up grey block"
with open_docx(path) as doc:
    plain = "".join(doc.markdown())
    [record] = doc.pictures(hash=False)
    described = "".join(doc.markdown(picture_text=describe, before_chars=40))
request = seen[1]
assert request.plain_offset == record.offset and request.before == plain[record.offset - 40:record.offset], request
assert isinstance(request.record, Picture) and request.record.alt == "A made-up screen", request.record
assert "A made-up grey block" in described
# TIFF (strips, palette, CMYK) and lossless JPEG (8 and 16 bits) prepared; arithmetic-coded refused by name
start = time.perf_counter()
shown = {}
with open_docx(path) as doc:
    for part in ("scan.tiff", "palette.tiff", "cmyk.tiff", "lossless8.jpg", "lossless16.jpg"):
        prepared = doc.prepare(f"word/media/{part}", formats="png")
        assert prepared.overview.data[:8] == b"\x89PNG\r\n\x1a\n", part
        shown[part] = (prepared.format, prepared.source_pixels)
    try:
        doc.prepare("word/media/arithmetic.jpg")
    except ValueError as refused:
        assert "arithmetic-coded JPEG" in str(refused), refused
    else:
        raise AssertionError("an arithmetic-coded JPEG was prepared")
took = time.perf_counter() - start
assert [f for f, _ in shown.values()] == ["tiff", "tiff", "tiff", "jpeg", "jpeg"], shown
assert shown["scan.tiff"][1] == (6, 5), shown
print("  round 72 ok: a picture in a table cell described inline (default, unchanged), after the table",
      "as [^picture-1] and by auto both ways; before_chars gives the text before the marker and the",
      f"record; prepared {', '.join(f'{k} {v[0]} {v[1][0]}x{v[1][1]}' for k, v in shown.items())};",
      f"an arithmetic-coded JPEG refused by name; {took:.2f} s")
PY
    "$work/$agent/bin/python" - <<'PY'
# docx-agent: word_read of a made-up 50,000-paragraph report, a page at a time: page 1 timed,
# `total` on the last page only (efficiency E6)
import io, time, zipfile
from docx_agent.tools import FORMAT, GROUPS, TOOLS
from ooxml_edit.tools import Toolbox
W = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
body = "".join(f'<w:p><w:r><w:t>Paragraph {k} of a made-up report, long enough to fill pages.</w:t></w:r></w:p>'
               for k in range(50_000))
out = io.BytesIO()
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("[Content_Types].xml", (
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" '
        'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>'))
    z.writestr("_rels/.rels", '<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">'
               '<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/'
               'officeDocument" Target="word/document.xml"/></Relationships>')
    z.writestr("word/document.xml", f'<w:document xmlns:w="{W}"><w:body>{body}<w:sectPr/></w:body></w:document>')
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    start = time.perf_counter()
    doc = session.open(out.getvalue(), "made-up-50k.docx")
    opened = time.perf_counter() - start
    start = time.perf_counter()
    first = box.dispatch(session, "word_read", {"doc": doc})
    page1 = time.perf_counter() - start
    assert first.ok and first.next_cursor and first.total is None, (first.next_cursor, first.total)
    assert "\nParagraph 0 of a made-up report" in first.data[:200], first.data[:200]
    texts, page, start = [first.data], first, time.perf_counter()
    while page.next_cursor is not None:
        page = box.dispatch(session, "word_read", {"doc": doc, "cursor": page.next_cursor})
        assert page.ok, page.to_json()
        assert (page.total is None) == (page.next_cursor is not None), (page.next_cursor, page.total)
        texts.append(page.data)
    rest = time.perf_counter() - start
    text = "".join(texts)
    assert page.total == len(text) and "Paragraph 49999 of a made-up report" in texts[-1], (page.total, len(text))
print(f"  word_read ok: a made-up 50,000-paragraph report opened in {opened:.2f} s; page 1 in {page1:.3f} s,",
      f"no total; {len(texts)} pages, total {page.total:,} on the last page only; the other pages {rest:.2f} s")
PY
    "$work/$agent/bin/python" - <<'PY'
# docx-agent: no file an SVG links to is opened (round 75, #970)
import tempfile
from pathlib import Path
from docx2svg import svg_to_png
with tempfile.TemporaryDirectory() as folder:
    size = 'xmlns="http://www.w3.org/2000/svg" width="40" height="40"'
    red = svg_to_png(f'<svg {size}><rect width="40" height="40" fill="#FF0000"/></svg>')
    held = Path(folder) / "private.png"
    held.write_bytes(red)
    link = f'<svg {size}><image width="40" height="40" href="%s"/></svg>'
    empty = svg_to_png(f"<svg {size}></svg>")
    for href in (str(held), held.as_uri()):
        assert svg_to_png(link % href) == empty, "a file an SVG links to was drawn"
print("  svg links ok: a file of the machine an SVG links to is not drawn")
PY
  fi
  # pptx-agent: our own save of a deck refreshed unedited is no change (round 65)
  if [ "$agent" = pptx-agent ]; then
    "$work/$agent/bin/python" - <<'PY'
# pptx-agent (round 74, v2026.12.24), on made-up data: a tile per row of a dataset, coloured by its
# score beside its label; the same shapes filled again; one change for several shapes; copies by
# count and a move; what already had its value; black text over a near-white picture of the layout;
# a copied slide's tiles keep their values' colours when the sample's gain an outline
import struct, zlib
from ooxml_edit.tools import Toolbox
from ooxml_edit.tools.datasets import Dataset, DatasetEntry
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
light = (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 40, 20, 8, 2, 0, 0, 0))
         + chunk(b"IDAT", zlib.compress((b"\0" + bytes([250]) * 120) * 20)) + chunk(b"IEND", b""))
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    def ok(tool, **arguments):
        result = box.dispatch(session, tool, arguments)
        assert result.ok, (tool, str(result.to_json())[:800])
        return result
    rows = tuple((f"Made-up pump {n}", n % 3 + 1) for n in range(45))
    session.keep_datasets([DatasetEntry("pumps", Dataset(("name", "score"), rows))])
    doc = ok("new_document", kind="pptx", name="made-up-tiles.pptx").doc
    slide = ok("ppt_add_slide", doc=doc, layout="Title Only").data["slide"]
    made = ok("ppt_tiles", doc=doc, slide=slide, **{"from": "d:pumps"}, text="{name}\n{score}",
              grid={"columns": 9, "gap": 4, "box": {"x": 40, "y": 130, "w": 880, "h": 380}}).created
    assert len(made) == 45, made
    fills = ["F4CCCC", "F4B183", "B4D088"]
    scale = {"targets": ["{{d:pumps/*/score}}"], "steps": [{"value": n + 1, "fill": fills[n]} for n in range(3)]}
    ok("style_by_value", doc=doc, scale=scale)
    right = ok("check", doc=doc, scale=scale).data["scale"]
    assert right["right"] == right["checked"] == 45, right
    again = {"doc": doc, "targets": made, "from": "d:pumps", "text": "{name}\n{score}"}
    kept = ok("ppt_tiles", **again)
    assert kept.changed == [] and kept.summary.startswith("Nothing changed: 45 "), kept.to_json()
    filled = ok("ppt_tiles", doc=doc, targets=made[:2], **{"from": "d:pumps/#4:#5"}, text="{name}\n{score}")
    assert filled.changed == made[:2], filled.to_json()
    many = {"doc": doc, "items": [{"targets": made[:17], "alt_text": "A made-up tile"}]}
    assert ok("ppt_set_shape", **many).changed == made[:17]
    same = ok("ppt_set_shape", **many)
    assert same.changed == [] and same.to_json()["unchanged"] == [{"set": ["alt_text"], "targets": made[:17]}], same.to_json()
    copies = ok("ppt_arrange", doc=doc, targets=[made[0]], action="duplicate", count=5, dx=2, dy=2).created
    moved = ok("ppt_arrange", doc=doc, targets=copies, action="move", dy=-20)
    assert len(copies) == 5 and moved.changed == copies, moved.to_json()
    drawing = ("<svg viewBox='0 0 960 540'><rect id='card' x='60' y='60' width='240' height='90' rx='10' "
               "fill='var(--accent1)'/><text x='180' y='111' text-anchor='middle'>Made up</text></svg>")
    drawn = ok("batch", ops=[
        {"tool": "ppt_add_svg", "arguments": {"doc": doc, "slide": slide, "svg": drawing}},
        {"tool": "ppt_set_text", "arguments": {"doc": doc, "items": [{"target": "$card", "text": "Made up again"}]}}])
    assert len(drawn.created) == 1, drawn.to_json()
    # a sample of three values on a scale, two copies with values of their own, then the sample outlined
    deck = ok("new_document", kind="pptx", name="made-up-follow.pptx").doc
    sample = ok("ppt_add_slide", doc=deck, layout="Title Only").created[0]
    tiles = ok("ppt_add_shape", doc=deck, slide=sample, items=[
        {"preset": "rect", "text": value, "box": {"x": 120 + 70 * n, "y": 300, "w": 60, "h": 40}}
        for n, value in enumerate(("82", "30", "55"))]).created
    def on_scale(targets):
        return {"targets": targets, "steps": [{"min": least, "fill": fill} for least, fill in zip((0, 40, 70), fills)]}
    ok("style_by_value", doc=deck, scale=on_scale(tiles))
    own = []
    for values in (("12", "90", "20"), ("45", "15", "85")):
        copy = ok("ppt_manage_slides", doc=deck, action="duplicate", slide=sample).created[0]
        made = [f"{copy.split(':')[1]}.{tile.split('.')[1]}" for tile in tiles]
        ok("ppt_set_text", doc=deck, items=[{"target": t, "text": v} for t, v in zip(made, values)])
        own += made
    ok("style_by_value", doc=deck, scale=on_scale(own))
    ok("ppt_set_shape", doc=deck, items=[{"targets": tiles, "line": {"color": "#112233", "width": 2}}])
    followed = ok("ppt_follow_sample", doc=deck, sample=sample)
    assert followed.data["followed"] == 2 and followed.warnings == [], followed.to_json()
    right = ok("check", doc=deck, scale=on_scale(own)).data["scale"]
    assert right["right"] == right["checked"] == 6, right
    assert ok("ppt_follow_sample", doc=deck, sample=sample).data["followed"] == 0
    # text over a picture, on the layout: measured, and no issue
    other = ok("new_document", kind="pptx", name="made-up-picture.pptx").doc
    ok("ppt_add_picture", doc=other, slide="L6", box={"x": 0, "y": 0, "w": 900, "h": 500},
       image=session.add_blob(light, "light.png", "image/png"))
    slide = ok("ppt_add_slide", doc=other, layout="Title Only").data["slide"]
    for colour, listed in (("000000", 0), ("EEEEEE", 1)):
        shape = ok("ppt_add_shape", doc=other, slide=slide, items=[
            {"preset": "textbox", "box": {"x": 60, "y": 150, "w": 300, "h": 40}, "text": "Made-up text"}]).created
        ok("ppt_format_text", doc=other, items=[{"target": shape[0], "color": colour}])
        found = ok("check", doc=other, contrast=4.5).data
        assert len(found.get("contrast", [])) == listed and "contrast_unknown" not in found, (colour, found)
    assert found["contrast"][0]["sampled"], found
print(f"  tiles ok: {len(rows)} made from rows and coloured by score, the same rows again no change; one change for 17",
      "shapes, 5 copies in a call, moved; text over a near-white picture measured, light text listed, black not;",
      "two copies' tiles took the sample's outline and kept their values' colours")
PY
    "$work/$agent/bin/python" - <<'PY'
# pptx-agent: two editors each add a slide between two saves; after a refresh the address given
# for ours is refused, naming both, also in a deck opened again with its state (v2026.12.26)
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
    def ok(session, tool, **arguments):
        done = box.dispatch(session, tool, arguments)
        assert done.ok, done.to_json()
        return done
    session, other = box.session(), box.session()
    doc = ok(session, "new_document", kind="pptx", name="made-up-shared.pptx").doc
    ok(session, "ppt_add_slide", doc=doc, layout="Title Only")
    base = session.save(doc)
    theirs = other.open(base.data, "theirs.pptx")
    ours = ok(session, "ppt_add_slide", doc=doc, layout="Title Only").created[0]
    assert ok(other, "ppt_add_slide", doc=theirs, layout="Title Only").created[0] == ours
    came = session.refresh(doc, other.save(theirs).data, base_data=base.data, editor="Made-up Editor")
    (moved,) = came["renumbered"]
    assert moved["was"] == ours and moved["now"] != ours, came["renumbered"]
    saved = session.save(doc)
    again = box.session()
    reopened = again.open(saved.data, "made-up-shared.pptx", state=saved.state)
    for where, name in ((session, doc), (again, reopened)):
        refused = box.dispatch(where, "ppt_manage_slides", {"doc": name, "action": "delete", "slide": ours})
        assert not refused.ok, refused.to_json()
        assert refused.to_json()["error"]["valid_options"] == [moved["now"], f"{ours}!"], refused.to_json()
print("  old addresses ok: a slide's address that is another editor's after a refresh is refused, naming both,",
      "also after a reopen with the deck's state")
PY
    "$work/$agent/bin/python" - <<'PY'
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    made = box.dispatch(session, "new_document", {"kind": "pptx", "name": "made-up.pptx"})
    assert made.ok, made.to_json()
    doc = made.doc
    added = box.dispatch(session, "ppt_add_slide", {"doc": doc, "layout": "Title Only"})
    assert added.ok, added.to_json()
    base = session.changes(doc, pages=False)["token"]
    came = session.refresh(doc, session.save(doc).data, base=base, editor="Made-up Editor")
    assert came["changed"] is False and came["blocks"] == [] and came["parts"] == [], came
print("  refresh ok: a deck saved and refreshed unedited gives no change and blocks []")
# another editor's new shape on a slide of ours stays when our format, given twice, is undone: the
# second time is no step (v2026.12.24), and the undo takes back the format alone (v2026.12.23)
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
    def call(session, tool, **arguments):
        done = box.dispatch(session, tool, arguments)
        assert done.ok, done.to_json()
        return done
    session, other = box.session(), box.session()
    writer = session.view(context={"agent": "writer"})
    doc = call(session, "new_document", kind="pptx", name="shared.pptx").doc
    slide = call(session, "ppt_add_slide", doc=doc, layout="Title Only").created[0]
    place = {"preset": "rect", "box": {"x": 40, "y": 300, "w": 240, "h": 60}}
    ours = call(session, "ppt_add_shape", doc=doc, slide=slide, items=[{**place, "text": "Made-up plan"}]).created[0]
    given = [call(writer, "ppt_format_text", doc=doc, items=[{"target": ours, "bold": True, "size": 20}])
             for _ in range(2)]
    assert given[0].changed == [ours] and given[1].changed == [], [g.to_json() for g in given]
    assert given[1].to_json()["version"] == given[0].to_json()["version"], [g.to_json() for g in given]
    base, sent = session.changes(doc, pages=False)["token"], session.save(doc).data
    theirs = other.open(sent, "theirs.pptx")
    call(other, "ppt_add_shape", doc=theirs, slide=slide,
         items=[{**place, "box": {**place["box"], "y": 400}, "text": "Their made-up shape"}])
    came = session.refresh(doc, other.save(theirs).data, base=base, editor="Made-up Editor")
    assert came["changed"] and came["handed_back"] == [], came
    undone = call(writer, "undo", doc=doc)
    read = str(call(session, "ppt_read_slides", doc=doc, detail="geometry").to_json())
    assert "Their made-up shape" in read and "Made-up plan" in read, (undone.to_json(), read)
    again = box.session()
    reread = str(call(again, "ppt_read_slides", detail="geometry",
                      doc=again.open(session.save(doc).data, "again.pptx")).to_json())
    assert "Their made-up shape" in reread, reread
    import io, zipfile
    with zipfile.ZipFile(io.BytesIO(session.save(doc).data)) as saved:
        slides = "".join(saved.read(n).decode() for n in saved.namelist() if n.startswith("ppt/slides/slide"))
    assert 'sz="2000"' not in slides, slides[-3000:]
print("  co-authoring ok: their new shape stays on our slide when our format is undone; the same format again was no step")
# a symbol run written as Insert Symbol writes it, read back, and not missing (round 66);
# a background applied to all (phase 5, C1)
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    doc = box.dispatch(session, "new_document", {"kind": "pptx", "name": "symbols.pptx"}).doc
    added = box.dispatch(session, "ppt_add_slide", {"doc": doc, "layout": "Title Only"})
    assert added.ok, added.to_json()
    slide = added.created[0]
    shaped = box.dispatch(session, "ppt_add_shape", {"doc": doc, "slide": slide, "items": [
        {"preset": "rect", "box": {"x": 40, "y": 300, "w": 240, "h": 60},
         "paragraphs": [{"runs": [{"text": "", "symbol": "Wingdings 2 F098"}, {"text": " Made-up risk"}]}]}]})
    assert shaped.ok, shaped.to_json()
    shape = shaped.created[0]
    checked = box.dispatch(session, "check", {"doc": doc})
    assert checked.ok and "missing_glyphs" not in str(checked.to_json()), checked.to_json()
    read = box.dispatch(session, "ppt_read_slides", {"doc": doc, "detail": "geometry"})
    entry = next(e for e in read.data if e["id"] == shape)
    assert entry["symbols"] == [{"char": "F098", "as": "●", "font": "Wingdings 2"}], entry
    filled = box.dispatch(session, "ppt_set_shape", {"doc": doc, "items": [{"target": "all", "fill": "accent2"}]})
    assert filled.ok and filled.changed, filled.to_json()
print("  symbols ok: Wingdings 2 F098 written, read back as a symbol, no missing_glyphs;",
      "a background applied to all")
# a deck opened with a redline: a changed slide's hidden copy at the end, taken out as the file
# opens again (round 68)
import io, re, zipfile
def slides(data: bytes) -> list[bool]:
    """Each slide's show="0", in the deck's order."""
    with zipfile.ZipFile(io.BytesIO(data)) as package:
        rels = package.read("ppt/_rels/presentation.xml.rels").decode()
        targets = dict(re.findall(r'Id="([^"]+)"[^>]*Target="([^"]+)"', rels))
        targets.update({k: v for v, k in re.findall(r'Target="([^"]+)"[^>]*Id="([^"]+)"', rels)})
        order = re.findall(r'<p:sldId [^>]*r:id="([^"]+)"', package.read("ppt/presentation.xml").decode())
        return ['show="0"' in package.read("ppt/" + targets[rid].lstrip("/").removeprefix("ppt/")).decode()
                for rid in order]
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    doc = box.dispatch(session, "new_document", {"kind": "pptx", "name": "base.pptx"}).doc
    for title in ("Made-up plan", "Made-up risks"):
        added = box.dispatch(session, "ppt_add_slide", {"doc": doc, "layout": "Title Only"})
        assert added.ok, added.to_json()
        slide = added.created[0]
        shaped = box.dispatch(session, "ppt_add_shape", {"doc": doc, "slide": slide, "items": [
            {"preset": "rect", "box": {"x": 40, "y": 300, "w": 400, "h": 60}, "text": title}]})
        assert shaped.ok, shaped.to_json()
    base = session.save(doc).data
    assert slides(base) == [False, False], slides(base)
    session = box.session()
    doc = session.open(base, "deck.pptx", redline="hidden-slides")
    shape = shaped.created[0]
    edited = box.dispatch(session, "ppt_set_text", {"doc": doc, "items": [{"target": shape, "text": "Made-up risks, fewer"}]})
    assert edited.ok, edited.to_json()
    saved = session.save(doc)
    assert (saved.redline.copies, saved.redline.removed) == (1, 0), saved.redline
    assert slides(saved.data) == [False, False, True], slides(saved.data)
    again = box.session()
    reopened = again.open(saved.data, "deck.pptx", redline="hidden-slides")
    listed = again.redline(reopened, "list")
    assert [c["kind"] for c in listed["cleaned"]] == ["changed"] and listed["copies"] == [], listed
    outline = box.dispatch(again, "ppt_read_slides", {"doc": reopened, "detail": "outline"})
    assert "slide(s) 1, 2" in outline.to_json()["summary"], outline.to_json()["summary"]
print("  redline ok: a slide edited with redline=\"hidden-slides\" saved with one hidden copy at the end;",
      "opened again, the copy is taken out and redline(\"list\") names it")
PY
    "$work/$agent/bin/python" - "$work" <<'PY'
# pptx-agent: a made-up 200-slide deck with a hidden slide and a picture read as Markdown with
# open_pptx, its picture record and the picture prepared (round 71)
import io, struct, sys, time, zipfile, zlib
from pathlib import Path
from pptx_agent.convert import NotAPackageError, Prepared, open_pptx
P = "http://schemas.openxmlformats.org/presentationml/2006/main"
A = "http://schemas.openxmlformats.org/drawingml/2006/main"
R = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"
CT = "application/vnd.openxmlformats-officedocument.presentationml."
NS = f'xmlns:a="{A}" xmlns:r="{R}" xmlns:p="{P}"'
TREE = '<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>'
def png(width: int, height: int) -> bytes:
    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    rows = b"".join(b"\0" + bytes([128]) * width for _ in range(height))
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
def rels(items: list[tuple[str, str, str]]) -> str:
    return f'<Relationships xmlns="{PKG}">' + "".join(
        f'<Relationship Id="{i}" Type="{R}/{k}" Target="{t}"/>' for i, k, t in items) + "</Relationships>"
def sp(sid: int, ph: str, text: str) -> str:
    return (f'<p:sp><p:nvSpPr><p:cNvPr id="{sid}" name="Shape {sid}"/><p:cNvSpPr/><p:nvPr>{ph}</p:nvPr></p:nvSpPr>'
            '<p:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="457200"/></a:xfrm></p:spPr>'
            f'<p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US"/><a:t>{text}</a:t></a:r></a:p></p:txBody></p:sp>')
PICTURE = ('<p:pic><p:nvPicPr><p:cNvPr id="4" name="Picture 4" descr="A made-up chart"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr>'
           '<p:blipFill><a:blip r:embed="rIdP"/></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="0"/>'
           '<a:ext cx="1905000" cy="952500"/></a:xfrm></p:spPr></p:pic>')
out, count, hidden = io.BytesIO(), 200, 7
types = [("/ppt/presentation.xml", CT + "presentation.main+xml"), ("/ppt/slideMasters/slideMaster1.xml", CT + "slideMaster+xml"),
         ("/ppt/slideLayouts/slideLayout1.xml", CT + "slideLayout+xml")]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    ids, prels = [], [("rIdM", "slideMaster", "slideMasters/slideMaster1.xml")]
    for n in range(1, count + 1):
        shapes = sp(2, '<p:ph type="title"/>', f"Made-up topic {n}") + sp(3, '<p:ph idx="1"/>', f"Point {n}")
        items = [("rIdL", "slideLayout", "../slideLayouts/slideLayout1.xml")]
        if n == 3:
            shapes += PICTURE
            items.append(("rIdP", "image", "../media/image1.png"))
        show = ' show="0"' if n == hidden else ""
        z.writestr(f"ppt/slides/slide{n}.xml", f'<p:sld {NS}{show}><p:cSld><p:spTree>{TREE}{shapes}</p:spTree></p:cSld></p:sld>')
        z.writestr(f"ppt/slides/_rels/slide{n}.xml.rels", rels(items))
        ids.append(f'<p:sldId id="{255 + n}" r:id="rIdS{n}"/>')
        prels.append((f"rIdS{n}", "slide", f"slides/slide{n}.xml"))
        types.append((f"/ppt/slides/slide{n}.xml", CT + "slide+xml"))
    z.writestr("ppt/media/image1.png", png(2400, 1200))
    z.writestr("ppt/presentation.xml", (
        f'<p:presentation {NS}><p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rIdM"/></p:sldMasterIdLst>'
        f'<p:sldIdLst>{"".join(ids)}</p:sldIdLst><p:sldSz cx="12192000" cy="6858000"/><p:notesSz cx="6858000" cy="9144000"/>'
        "</p:presentation>"))
    z.writestr("ppt/_rels/presentation.xml.rels", rels(prels))
    z.writestr("ppt/slideMasters/slideMaster1.xml", (
        f'<p:sldMaster {NS}><p:cSld><p:spTree>{TREE}</p:spTree></p:cSld><p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" '
        'accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" '
        'hlink="hlink" folHlink="folHlink"/><p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rIdL"/>'
        "</p:sldLayoutIdLst></p:sldMaster>"))
    z.writestr("ppt/slideMasters/_rels/slideMaster1.xml.rels", rels([("rIdL", "slideLayout", "../slideLayouts/slideLayout1.xml")]))
    z.writestr("ppt/slideLayouts/slideLayout1.xml", f'<p:sldLayout {NS}><p:cSld><p:spTree>{TREE}</p:spTree></p:cSld></p:sldLayout>')
    z.writestr("ppt/slideLayouts/_rels/slideLayout1.xml.rels", rels([("rIdM", "slideMaster", "../slideMasters/slideMaster1.xml")]))
    z.writestr("_rels/.rels", rels([("rId1", "officeDocument", "ppt/presentation.xml")]))
    z.writestr("[Content_Types].xml", (
        '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
        '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
        '<Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/>'
        + "".join(f'<Override PartName="{n}" ContentType="{t}"/>' for n, t in types) + "</Types>"))
path = Path(sys.argv[1]) / "made-up-200.pptx"
path.write_bytes(out.getvalue())
start = time.perf_counter()
with open_pptx(path) as deck:
    assert deck.counters() is None, "counters() before a reading"
    text = "".join(deck.markdown())
    counted = deck.counters()  # public since v2026.12.20.3
    pictures = deck.pictures()
    prepared = deck.prepare(pictures[0], max_side=600, tile=800)
    tiles = list(prepared.tiles())
took = time.perf_counter() - start
assert text.startswith("Slide 1\n\n# Made-up topic 1\n"), text[:200]
assert f"\nSlide {hidden} (hidden)\n\n# Made-up topic {hidden}\n" in text
assert "\nSlide 200\n\n# Made-up topic 200\n" in text
[picture] = pictures
assert (picture.slide, picture.heading, picture.alt) == (3, "Made-up topic 3", "A made-up chart"), picture
assert text[picture.offset:].startswith("![A made-up chart](ppt/media/image1.png")
assert isinstance(prepared, Prepared) and prepared.source_pixels == (2400, 1200) and max(prepared.overview.pixels) <= 600
assert len(tiles) == len(prepared.grid) > 1
assert isinstance(counted, dict) and {"outstanding_peak", "held_peak"} <= counted.keys(), counted
assert all(isinstance(v, int) for v in counted.values()), counted
try:
    with open_pptx(b"not a package") as refused:
        "".join(refused.markdown())
except NotAPackageError:
    pass
else:
    raise AssertionError("bytes that are no package were read")
print(f"  open_pptx ok: a made-up 200-slide deck read as {len(text):,} characters of Markdown, slide {hidden}",
      f"labelled hidden, its picture on slide 3 under its title, prepared as an overview and {len(tiles)} tiles;",
      f"counters() None before the reading, {len(counted)} after; {took:.2f} s")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: a made-up 200-slide deck (pictures, tables, charts, text) opened, read whole and two
# slides rendered one after the other, each step timed (efficiency E10)
import sys, time
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
count = 200
data = budgets.deck(count)
took = {}
def timed(step: str, call):
    start = time.perf_counter()
    result = call()
    took[step] = time.perf_counter() - start
    return result
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as box:
    session = box.session()
    doc = timed("open", lambda: session.open(data, "made-up-big.pptx"))
    def outline():
        pages, cursor = [], ""
        while cursor is not None:
            args = {"doc": doc, "detail": "outline"} | ({"cursor": cursor} if cursor else {})
            page = box.dispatch(session, "ppt_read_slides", args)
            assert page.ok, page.to_json()
            pages.append(page)
            cursor = page.next_cursor
        return pages
    pages = timed("read", outline)
    assert str(count) in str(pages[-1].to_json()), str(pages[-1].to_json())[:500]
    for step, slide in (("first render", 1), ("second render", 2)):
        drawn = timed(step, lambda: box.dispatch(session, "render", {"doc": doc, "slides": [slide], "width": 640}))
        assert drawn.ok and drawn.images, drawn.to_json()
print(f"  big deck ok: a made-up {count}-slide deck ({len(data) / 1e6:.1f} MB) opened in {took['open']:.3f} s, its outline",
      f"read in {len(pages)} page(s) {took['read']:.3f} s; first render {took['first render']:.2f} s (it finds the",
      f"problems the deck opened with), second {took['second render']:.2f} s")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: a designer's shapes (round 75): a shadow, a soft edge, a gradient from the middle, a
# shape of one's own from a path and an arc without a fill, read back and drawn
import sys
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
shadow = {"color": "#000000 alpha=30%", "blur": 12.0, "distance": 4.0, "angle": 90.0}
stops = [{"position": 0, "color": "#FFFFFF"}, {"position": 100, "color": "#1F4E79"}]
wave = "M 60 200 C 200 200 260 240 400 240 L 400 280 L 60 280 Z"
box = {"x": 60, "y": 60, "w": 160, "h": 90}
items = [{"preset": "roundRect", "box": box, "fill": "#FFFFFF", "shadow": shadow, "soft_edge": 2.0},
         {"preset": "ellipse", "box": {**box, "x": 260}, "gradient": {"kind": "circle", "stops": stops}},
         {"path": wave, "fill": "#1F4E79", "shadow": shadow},
         {"preset": "other", "preset_name": "arc", "box": {**box, "x": 460}}]
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(2), "made-up-shapes.pptx")
    slide = tools.dispatch(session, "describe", {"doc": doc}).data["slides"][0]["id"]
    def call(name, **arguments):
        reply = tools.dispatch(session, name, {"doc": doc, **arguments})
        assert reply.ok, reply.to_json()
        return reply
    before = call("render", slides=[slide], width=640).images[0].data
    made = call("ppt_add_shape", slide=slide, items=items).created
    read = {e["id"]: e for e in call("ppt_read_slides", slides=[slide], detail="geometry").data}
    card, sun, freeform, arc = (read[i] for i in made)
    assert card["shadow"] == shadow and card["soft_edge"] == 2.0, card
    assert sun["gradient"]["kind"] == "circle", sun
    assert freeform["path"].startswith("M") and freeform["shadow"] == shadow, freeform
    assert arc["fill"] == {"kind": "none"}, arc
    call("ppt_set_shape", items=[{"targets": made[:1], "shadow": "none"}])
    again = {e["id"]: e for e in call("ppt_read_slides", slides=[slide], detail="geometry").data}
    assert "shadow" not in again[made[0]], again[made[0]]
    assert call("render", slides=[slide], width=640).images[0].data != before
print("  shapes ok: a shadow, a soft edge, a gradient from the middle, a freeform from a path and an arc",
      "without a fill, read back and drawn")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: a new slide's placeholders in the batch that makes it, an arc's angle in degrees, a
# font weight's own name with the font package alone, and a copy that keeps the width it set
# itself while it follows its sample
import sys
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(2), "made-up-follow.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, arguments)
        assert reply.ok, reply.to_json()
        return reply
    layout = next(l["name"] for l in call("describe", doc=doc).data["layouts"] if l["name"] == "Title Only")
    call("batch", ops=[
        {"tool": "ppt_add_slide", "arguments": {"doc": doc, "layout": layout, "ref": "page"}},
        {"tool": "ppt_set_shape", "arguments": {"doc": doc, "items": [{"targets": ["$page/title"], "name": "headline"}]}},
        {"tool": "ppt_add_shape", "arguments": {"doc": doc, "slide": "$page", "items": [
            {"preset": "rect", "box": {"x": 60, "y": 200, "w": 400, "h": 40}, "fill": "#1F4E79"},
            {"preset": "other", "preset_name": "arc", "box": {"x": 500, "y": 200, "w": 90, "h": 90}, "adjustments": [
                {"name": "adj1", "value": 180, "unit": "degrees"}, {"name": "adj2", "value": 270, "unit": "degrees"}]},
            {"preset": "rect", "box": {"x": 60, "y": 300, "w": 400, "h": 40},
             "paragraphs": [{"runs": [{"text": "Berths", "font": "Open Sans Light"}]}]}]}}])
    slides = [s["id"] for s in call("describe", doc=doc).data["slides"]]
    sample = slides[-1]
    def shapes(slide):
        return {e["id"]: e for e in call("ppt_read_slides", doc=doc, slides=[slide], detail="geometry").data}
    own = shapes(sample)
    assert any(e.get("name") == "headline" for e in own.values()), own
    arc = next(e for e in own.values() if e.get("preset") == "arc")
    assert [a["value"] for a in arc["adjustments"]] == [180, 270], arc
    warned = str(call("check", doc=doc).to_json())
    assert "face 'Open Sans Light' is not" not in warned, warned
    call("ppt_manage_slides", doc=doc, action="duplicate", slide=sample)
    copy = next(s["id"] for s in call("describe", doc=doc).data["slides"] if s["id"] not in slides)
    def bar(slide):
        return min((e for e in shapes(slide).values() if e.get("preset") == "rect"), key=lambda e: e["box"]["y"])
    call("ppt_set_shape", doc=doc, items=[{"targets": [bar(copy)["id"]], "w": 150}])
    call("ppt_set_shape", doc=doc, items=[{"targets": [bar(sample)["id"]], "fill": "#C00000"}])
    call("ppt_follow_sample", doc=doc, sample=sample, copies=[copy])
    now = bar(copy)
    assert now["box"]["w"] == 150 and "C00000" in str(now["fill"]).upper(), now
    # its revision a duplicate of it, a slide of its own; a ring for a quarter, text that wraps, a line
    # that fades; bold in a weight that has no bold is not drawn as plain
    revision = call("ppt_manage_slides", doc=doc, action="duplicate", slide=sample).created[0]
    call("ppt_set_shape", doc=doc, items=[{"targets": [bar(revision)["id"]], "fill": "#00A060",
                                           "line": {"color": "accent1 > accent1 alpha=0%", "width": 2}}])
    call("ppt_follow_sample", doc=doc, sample=revision, copies=[copy])
    now = bar(copy)
    assert now["box"]["w"] == 150 and "00A060" in str(now["fill"]).upper(), now
    svg = call("ppt_add_slide", doc=doc, layout=layout).created[0]
    drawn = call("ppt_add_svg", doc=doc, slide=svg, svg=(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540"><circle id="ring" cx="200" cy="300" r="60" '
        'fill="none" stroke="#1F4E79" stroke-width="14" pathLength="100" stroke-dasharray="25 75"/>'
        '<text id="body" x="400" y="200" font-size="18" style="inline-size:200px">Berths free after the '
        'morning ferries have left the harbour</text></svg>')).data
    body = next(row for row in drawn["made"] if "Berths" in str(row[0]) or "body" in str(row[0]))
    assert "2 lines" in str(body[-1]) or "3 lines" in str(body[-1]), drawn
    assert "wrapped" not in drawn and "not_made" not in drawn, drawn
    ring = next(e for e in shapes(svg).values() if e.get("name") == "ring")
    assert ring["preset"] == "arc", ring
    pictures = []
    for bold in (False, True):
        page = call("ppt_add_slide", doc=doc, layout=layout).created[0]
        call("ppt_add_shape", doc=doc, slide=page, items=[{"preset": "rect", "box": {"x": 60, "y": 200, "w": 600, "h": 90},
             "paragraphs": [{"runs": [{"text": "Berths", "font": "Open Sans Light", "size": 48, "bold": bold}]}]}])
        pictures.append(call("render", doc=doc, slides=[page], width=640).images[0].data)
    assert pictures[0] != pictures[1], "bold Open Sans Light is drawn as plain"
print("  follow ok: a new slide's title named in its own batch, an arc in degrees, Open Sans Light from the",
      "font package, and a copy that follows its sample's colour, and a duplicate's, and keeps its own width;",
      "a ring as an arc, text that wraps, a fading line and bold Open Sans Light")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: text in all caps drawn as the capitals typed are, an SVG text's letter spacing kept, a
# word too wide for its box named with the points it lacks (v2026.12.26.1)
import io, re, sys, zipfile
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(1), "made-up-capitals.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, arguments)
        assert reply.ok, reply.to_json()
        return reply
    layout = next(l["name"] for l in call("describe", doc=doc).data["layouts"] if l["name"] == "Title Only")
    def page():
        return call("ppt_add_slide", doc=doc, layout=layout).created[0]
    def text(words, width):
        slide = page()
        return slide, call("ppt_add_shape", doc=doc, slide=slide, items=[{"preset": "rect",
            "box": {"x": 60, "y": 120, "w": width, "h": 200}, "paragraphs": [{"runs": [{"text": words, "size": 40}]}]}])
    typed, _ = text("BERTHS FREE", 600)
    marked, _ = text("berths free", 600)
    _, narrow = text("stakeholder map", 160)
    assert "broken_word" in str(narrow.to_json()), narrow.to_json()
    drawing = ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540"><text x="80" y="200" font-size="40"'
               '{}>Berths</text></svg>')
    spaced = []
    for spacing in ("", ' letter-spacing="8"'):
        slide = page()
        made = str(call("ppt_add_svg", doc=doc, slide=slide, svg=drawing.format(spacing)).to_json())
        assert "not_made" not in made and "letter-spacing" not in made, made
        spaced.append(call("render", doc=doc, slides=[slide], width=640).images[0].data)
    assert spaced[0] != spaced[1], "letter spacing is not drawn"
    saved, capitals = io.BytesIO(session.save(doc).data), io.BytesIO()
    with zipfile.ZipFile(saved) as old, zipfile.ZipFile(capitals, "w") as new:
        changed = 0
        for part in old.namelist():
            data = old.read(part)
            if part.startswith("ppt/slides/slide") and b"berths free" in data:
                data, n = re.subn(rb"<a:rPr ", b'<a:rPr cap="all" ', data)
                changed += n
            new.writestr(part, data)
        assert changed, "no run to set in capitals"
    doc = session.open(capitals.getvalue(), "made-up-capitals-2.pptx")
    drawn = [call("render", doc=doc, slides=[slide], width=640).images[0].data for slide in (typed, marked)]
    assert drawn[0] == drawn[1], "all caps is not drawn as the capitals typed are"
print("  capitals ok: all caps drawn as typed capitals, an SVG text's letters spaced, a word cut in two named")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent, round 80: the deck's default text, contrast told by the call that spoils it, a dot chart
# lying down that a second session reads, names that do not fit with the width that mends them, how much
# text fits, a chart coloured by its values, and a table's size from its data
import sys
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import GROUPS, TOOLS, deck_format
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
with Toolbox(TOOLS, formats=[deck_format(min_contrast=4.5)], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(1), "made-up-dots.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, arguments)
        assert reply.ok, reply.to_json()
        return reply
    layout = next(l["name"] for l in call("describe", doc=doc).data["layouts"] if l["name"] == "Title Only")
    def page():
        return call("ppt_add_slide", doc=doc, layout=layout).created[0]
    call("ppt_set_theme", doc=doc, default_text={"font": "theme", "size": 12})
    assert "'size': 12" in str(call("describe", doc=doc).data["theme"]["default_text"]), call("describe", doc=doc).data["theme"]
    slide = page()
    def text(words, color):
        return str(call("ppt_add_shape", doc=doc, slide=slide, items=[{"preset": "rect", "fill": "#FFFFFF",
                        "paragraphs": [{"runs": [{"text": words, "color": color}]}],
                        "box": {"x": 60, "y": 120, "w": 220, "h": 60}}]).to_json())
    dark, pale = text("Berths free", "#111111"), text("Berths free", "#EEEEEE")
    assert "contrast" not in dark and "contrast" in pale, (dark, pale)
    long = text("The morning ferries have left the harbour. " * 20, "#111111")
    assert "'room'" in long and "'cut'" in long, long
    # seven names that stand level under no chart this small
    names = ["Student services desk", "Teaching quality", "Library and study rooms", "Campus food and drink",
             "Careers advice", "Sports and social clubs", "Digital tools"]
    slide = page()
    added = call("edit_chart", doc=doc, target=slide, action="add", chart_type="dot", connector="axis",
                 box={"x": 40, "y": 120, "w": 300, "h": 160}, categories=names,
                 data=[{"name": "2026", "values": [3, 5, 7, 4, 6, 3, 5]}])
    chart = added.created[0]
    def crowded(reply):
        if isinstance(reply, dict):
            return reply.get("chart_labels") or next(filter(None, map(crowded, reply.values())), None)
        return next(filter(None, map(crowded, reply)), None) if isinstance(reply, list) else None
    assert crowded(added.to_json()), added.to_json()
    told = crowded(call("check", doc=doc, slides=[slide]).to_json())[0]
    assert told["target"] == chart and told["needs_width"] > 300, told
    call("ppt_set_shape", doc=doc, items=[{"targets": [chart], "w": told["needs_width"]}])
    assert not crowded(call("check", doc=doc, slides=[slide]).to_json()), "the width told does not mend it"
    slide = page()
    lying = call("edit_chart", doc=doc, target=slide, action="add", chart_type="dot", orientation="horizontal",
                 connector="range", box={"x": 40, "y": 120, "w": 420, "h": 300}, categories=names,
                 data=[{"name": "2025", "values": [2, 6, 5, 4, 7, 1, 3]}, {"name": "2026", "values": [3, 5, 7, 4, 6, 3, 5]}])
    lying = lying.created[0]
    table = call("ppt_add_table", doc=doc, slide=page(), data=[["Berth", "Free"], ["North", "3"], ["South", "5"]],
                 box={"x": 60, "y": 120, "w": 300, "h": 90})
    assert table.created, table.to_json()
    doc = session.open(session.save(doc).data, "made-up-dots-2.pptx")
    read = call("edit_chart", doc=doc, target=lying, action="read").data
    assert (read["type"], read["orientation"], read["connector"]) == ("dot", "horizontal", "range"), read
    assert read["categories"] == names, read
print("  round 80 ok: default text, contrast and room told by the call, a dot chart lying down read back,",
      "crowded names mended by the width told, a table sized by its data")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: an arrow Open Sans lacks changes no other letter of its line, and text across a ring's
# outline, across a filled shape's edge and on more than three texts of one curve is told (v2026.12.28)
import struct, sys, zlib
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
def left(png, share):
    """The pixels of a PNG's left `share`, its rows' filters undone."""
    at, data = 8, b""
    while at < len(png):
        size, kind = struct.unpack(">I4s", png[at:at + 8])
        body = png[at + 8:at + 8 + size]
        if kind == b"IHDR":
            width, height, depth, colour, *_ = struct.unpack(">IIBBBBB", body)
            assert depth == 8 and colour in (2, 6), (depth, colour)
            step = 3 if colour == 2 else 4
        data += body if kind == b"IDAT" else b""
        at += size + 12
    raw, line, rows = zlib.decompress(data), width * step, []
    above = bytearray(line)
    for y in range(height):
        filtered, row = raw[y * (line + 1)], bytearray(raw[y * (line + 1) + 1:(y + 1) * (line + 1)])
        for x in range(line):
            a, b, c = (row[x - step] if x >= step else 0), above[x], (above[x - step] if x >= step else 0)
            nearest = min((abs(b - c), 0, a), (abs(a - c), 1, b), (abs(a + b - 2 * c), 2, c))[2]
            row[x] = (row[x] + (0, a, b, (a + b) // 2, nearest)[filtered]) & 255
        rows.append(bytes(row[:int(width * share) * step]))
        above = row
    return rows
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(1), "made-up-symbols.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, arguments)
        assert reply.ok, reply.to_json()
        return reply
    layout = next(l["name"] for l in call("describe", doc=doc).data["layouts"] if l["name"] == "Title Only")
    def page():
        return call("ppt_add_slide", doc=doc, layout=layout).created[0]
    def drawn(words):
        slide = page()
        call("ppt_add_shape", doc=doc, slide=slide, items=[{"preset": "rect", "box": {"x": 60, "y": 200, "w": 800, "h": 80},
            "paragraphs": [{"align": "left", "runs": [{"text": words, "size": 40, "bold": True, "font": "Open Sans"}]}]}])
        return left(call("render", doc=doc, slides=[slide], width=960).images[0].data, 160 / 960)
    alone, arrow, other = drawn("Plan"), drawn("Plan \u2192 delivery"), drawn("Ferry")
    def apart(one, two):
        """How many bytes differ by far: none for the same letters a part of a pixel along (a text's letters
        share what its eighths of a point leave over), over a thousand for another word or typeface."""
        return sum(abs(a - b) > 64 for row, same in zip(one, two) for a, b in zip(row, same))
    changed, differs = apart(alone, arrow), apart(alone, other)
    assert changed == 0 and differs > 1000, f"an arrow changes the letters before it: {changed}, {differs}"
    def told(inner):
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540">{inner}</svg>'
        return call("ppt_add_svg", doc=doc, slide=page(), svg=svg).to_json()["checks"].get("collisions", [])
    def words(x, y):
        return f'<text x="{x}" y="{y}" font-size="18">Collect the forms</text>'
    ring = '<circle cx="480" cy="300" r="150" fill="none" stroke="#156082" stroke-width="20"/>'
    disc = '<circle cx="480" cy="300" r="60" fill="#156082"/>'
    curve = '<path d="M150 150 C160 250 140 400 150 500" fill="none" stroke="#C00000" stroke-width="3"/>'
    for form, detail in ((ring + words(560, 220), "line"), (disc + words(460, 305), "edge")):
        found = told(form)
        assert [c["detail"] for c in found] == [detail] and found[0]["crossing"] > 5, found
    assert not told(disc.replace('r="60"', 'r="140"') + '<text x="400" y="305" font-size="18" fill="#FFFFFF">Inside it</text>')
    found = told(curve + "".join(words(110, y) for y in range(180, 420, 40)))
    assert len(found) == 1 and len(found[0]["others"]) == 6 and "other" not in found[0], found
print("  symbols and forms ok: an arrow alone drawn in another face, text across a ring and a filled edge told,",
      "text inside a disc not, a curve through six texts told once")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: an SVG group that places its texts, a panel too small told by the reply and by check, one
# crowded gap among many alike, turned lines apart, a chart axis that leaves zero (v2026.12.28.1)
import sys
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(1), "made-up-groups.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, arguments)
        assert reply.ok, reply.to_json()
        return reply
    layout = next(l["name"] for l in call("describe", doc=doc).data["layouts"] if l["name"] == "Title Only")
    def drawn(inner):
        slide = call("ppt_add_slide", doc=doc, layout=layout).created[0]
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540">{inner}</svg>'
        return slide, call("ppt_add_svg", doc=doc, slide=slide, svg=svg).data
    def text(words, more=""):
        return f'<text font-size="14" {more}>{words}</text>'
    def column(style, inner):
        return f'<g id="card" transform="translate(60 130)" style="display:flex; flex-direction:column; gap:6px; {style}">{inner}</g>'
    long = "Every room is open, clean and equipped, and the desk answers a question about a room on the same day."
    _, made = drawn(column("width:260px", text("Rooms") + text(long) + text("Rules") + text("Nobody wrote it down.")))
    boxes = [row[3] for row in made["made"] if row[2] == "text"]
    assert len(boxes) == 4 and "overflow" not in made, made
    gaps = [round(b[1] - a[1] - a[3], 1) for a, b in zip(boxes, boxes[1:])]
    assert gaps == [6, 6, 6] and boxes[1][3] > 2 * boxes[0][3], (gaps, boxes)
    slide, small = drawn(column("width:160px; height:60px; padding:8px; background:#E3E9F0", text(long)))
    (short,) = small["overflow"]
    assert short["group"] == "$card" and short["needs"][1] > short["has"][1] == 60, small
    past = call("check", doc=doc, slides=[slide]).data["collisions"]
    assert [c["detail"] for c in past] == ["edge"] and past[0].get("past", 0) > 2, past
    lines = "".join(text(f"{n} line of words here", f'x="400" y="{y}"') for n, y in (("First", 250), ("Second", 272)))
    slide, _ = drawn(f'<g transform="rotate(12 480 270)">{lines}</g>')
    assert not call("check", doc=doc, slides=[slide]).data["collisions"], "turned lines apart are told as a collision"
    dots = "".join(f'<circle cx="{66 + c * 220}" cy="{200 + r * 80}" r="6" fill="#444"/>' + text(f"Room {r * 4 + c + 1}",
                   f'x="{60 + c * 220}" y="{220 + r * 80}"') for r in range(4) for c in range(4))
    slide, _ = drawn(text("A filled dot is a room with a sensor.", 'x="60" y="150"') + text("First floor", 'x="60" y="168"') + dots)
    found = call("check", doc=doc, slides=[slide], spacing=8).data["spacing"]
    between = [e for e in found if "axis" in e]
    assert any(e.get("count") == 16 for e in between) and any("between" in e for e in between), found
    pictures = []
    for scale in ({}, {"scale": {"min": 87, "max": 96, "major_unit": 1}}, {"scale": {"min": 0}}):
        slide = call("ppt_add_slide", doc=doc, layout=layout).created[0]
        call("edit_chart", doc=doc, target=slide, action="add", chart_type="column", categories=["North", "South"],
             data=[{"name": "2026", "values": [90, 95]}], box={"x": 60, "y": 130, "w": 400, "h": 300}, **scale)
        pictures.append(call("render", doc=doc, slides=[slide], width=640, fast=True).images[0].data)
    assert pictures[0] == pictures[1] != pictures[2], "columns of 90 and 95 do not stand on an axis from 87 to 96"
print("  groups ok: texts placed under each other with equal gaps, a small panel told twice, turned lines apart",
      "not told, one crowded gap seen among 16 alike, columns of 90 and 95 on an axis from 87")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: an application's limits on a package hold, below and above the defaults; an SVG group too
# small is told once by the reply and by check too, on a very pale card (v2026.12.28.2)
import importlib.util, io, sys, zipfile
from ooxml_edit.tools import Limits, Toolbox
from ooxml_edit.tools.limits import LimitError
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
deck = budgets.deck(1)
with zipfile.ZipFile(io.BytesIO(deck)) as package:
    size = sum(entry.file_size for entry in package.infolist())
padded = io.BytesIO()
with zipfile.ZipFile(io.BytesIO(deck)) as old, zipfile.ZipFile(padded, "w", zipfile.ZIP_DEFLATED) as new:
    for entry in old.infolist():
        new.writestr(entry, old.read(entry.filename))
    new.writestr("customXml/padding.xml", b"<a>" + b" " * 3_000_000 + b"</a>")
def opens(data, **limits):
    with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0, limits=Limits(**limits)) as tools:
        try:
            tools.session().open(data, "made-up-limits.pptx")
        except LimitError as error:
            return error.setting
    return "opened"
got = [opens(deck), opens(deck, max_uncompressed_bytes=size - 1), opens(deck, max_uncompressed_bytes=size + 1),
       opens(padded.getvalue()), opens(padded.getvalue(), max_compression_ratio=100_000)]
assert got == ["opened", "max_uncompressed_bytes", "opened", "max_compression_ratio", "opened"], got
for gone in ("ooxml_common.text", "ooxml_common.drawingml"):
    assert importlib.util.find_spec(gone) is None, f"{gone} is still there"
from ooxml_common.locales import EN_US, Locale
assert isinstance(EN_US, Locale)
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(deck, "made-up-pale.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, arguments)
        assert reply.ok, reply.to_json()
        return reply
    layout = next(l["name"] for l in call("describe", doc=doc).data["layouts"] if l["name"] == "Title Only")
    slide = call("ppt_add_slide", doc=doc, layout=layout).created[0]
    words = "Every room is open, clean and equipped, and the desk answers a question about a room on the same day."
    reply = call("ppt_add_svg", doc=doc, slide=slide, svg=(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 540"><g id="card" transform="translate(60 130)" '
        'style="display:flex; flex-direction:column; width:160px; height:60px; padding:8px; background:#F8FAFC">'
        f'<text font-size="14">{words}</text></g></svg>')).to_json()
    said = reply["data"]
    assert len(said["overflow"]) == 1 and "edges" not in said, said
    assert not reply.get("checks", {}).get("collisions"), reply["checks"]
    past = call("check", doc=doc, slides=[slide]).data["collisions"]
    assert len(past) == 1 and past[0]["detail"] == "edge" and past[0]["past"] > 2, past
print("  limits ok: an application's own limits on an unpacked package hold, lower and higher; a card too small told",
      "once by its reply and by check on #F8FAFC; ooxml-common without the measured tables")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: a finished page is read in the form it is written in and fills its copy in one batch; a text sent
# again says so; a table fits to its end; a line below a merged cell is whole; a character no font has is named (v2026.12.30)
import sys
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(1), "made-up-page.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, dict(doc=doc, **arguments))
        assert reply.ok, reply.to_json()
        return reply.to_json()
    layout = next(l["name"] for l in call("describe")["data"]["layouts"] if l["name"] == "Title Only")
    slide = call("ppt_add_slide", layout=layout)["created"][0]
    table = call("ppt_add_table", slide=slide, box={"x": 40, "y": 130, "w": 640, "h": 200}, rows=4, columns=3)["created"][0]
    styles = {"head": {"bold": True, "size": 13, "space_after": 3}, "note": {"size": 10.5, "color": "#595959"}}
    call("ppt_set_text", styles=styles, items=[{"target": f"{table}/cell{r},{c}", "paragraphs": [
        {"style": "head", "text": f"Late vans {r}{c}"},
        {"runs": [{"text": "Risk: ", "bold": True, "size": 10.5}, {"symbol": "Wingdings F06E", "repeat": 1 + c, "size": 10, "color": "accent2"},
                  {"style": "note", "text": " night depot"}]}]} for r in range(4) for c in range(3)])
    read = call("ppt_read_slides", detail="write", targets=[table])["data"]
    assert len(read["items"]) == 12 and read["styles"], read
    again = call("ppt_set_text", styles=read["styles"], items=read["items"])
    assert again["summary"].startswith("Nothing changed: 12") and not again.get("changed"), again
    end = 420
    call("ppt_edit_table", target=table, action="fit_rows", end=end)
    told = call("ppt_read_slides", detail="geometry", slides=[slide])["data"]
    box = next(s for s in told if s.get("id", s.get("shape")) == table)["box"]
    assert abs(box["y"] + box["h"] - end) < 0.2, box
    call("ppt_edit_table", target=table, action="merge", span={"row": 1, "col": 0, "to_row": 2, "to_col": 0})
    call("ppt_edit_table", target=table, action="format_cells", rows=[2], borders=[{"side": "bottom", "width": 1, "color": "C00000"}])
    told = call("check", slides=[slide])["data"]
    assert "hidden_lines" not in told, told["hidden_lines"]
    call("ppt_set_text", items=[{"target": f"{table}/cell3,2", "text": "Two\u2060vans \u2603"}])
    lacked = call("check", slides=[slide])["data"].get("missing_characters", [])
    assert lacked, "no missing character told"
print("  page ok: 12 formatted cells read and sent back change nothing, a table ends at 420 pt, a line below a merged cell",
      "is whole, a character its font lacks is named")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: columns as wide as their text with the rest to one of them, a table a little too tall told with the call
# that fits it, a line for each break where text does not wrap (v2026.12.30.1)
import sys
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(1), "made-up-columns.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, dict(doc=doc, **arguments))
        assert reply.ok, reply.to_json()
        return reply.to_json()
    layout = next(l["name"] for l in call("describe")["data"]["layouts"] if l["name"] == "Title Only")
    slide = call("ppt_add_slide", layout=layout)["created"][0]
    rows = [["Measure", "Level", "Owner", "Term"], ["Check the van at the south depot before it leaves, and once a week in full", "High", "Ada", "0\u20133 months"],
            ["Move the keys", "Medium", "Ben", "6\u201312 months"]]
    table = call("ppt_add_table", slide=slide, box={"x": 40, "y": 130, "w": 440, "h": 90}, data=rows, size=12)["created"][0]
    fitted = call("ppt_edit_table", target=table, action="fit_columns", rest=0)["data"]
    assert abs(sum(fitted["widths"]) - 440) < 0.3 and fitted["widths"][0] == max(fitted["widths"]) and fitted["wraps"] == [0], fitted
    again = call("ppt_edit_table", target=table, action="fit_columns", rest=0)
    assert not again.get("changed") and again["data"]["widths"] == fitted["widths"], again
    told = call("ppt_edit_table", target=table, action="set_heights", sizes=[60, 180, 190])["checks"]["off_slide"][0]
    fix = dict(told["fix"])
    ended = call(fix.pop("tool"), **fix)
    assert ended["data"]["end"] == told["fix"]["end"] and not ended["checks"].get("off_slide"), ended
    box = {"preset": "textbox", "box": {"x": 520, "y": 130, "w": 60, "h": 0}, "fit_height": True,
           "frame": {"wrap": False, "insets": dict.fromkeys(("left", "top", "right", "bottom"), 0)}}
    one, three = (call("ppt_add_shape", slide=slide, measure=True, items=[{**box, "paragraphs": [{"runs": [{"text": text, "size": 14}]}]}])
                  ["data"]["measured"][0]["text_height"] for text in ("First", "First\vSecond one\vThird"))
    assert abs(three - 3 * one) < 0.2, (one, three)
print("  columns ok: a term stays on its line and the first column takes the rest, a table too tall told with the call that",
      "ends it on the slide, three lines where text does not wrap")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: a long chart title breaks and moves its plot down, a centred bullet stands beside its text, a line in a
# face stands as Windows reads it (v2026.12.30.2)
import re, sys
from ooxml_edit.tools import Toolbox
from pptx_agent.liveview import FeedClient
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(1), "made-up-titles.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, dict(doc=doc, **arguments))
        assert reply.ok, reply.to_json()
        return reply.to_json()
    layout = next(l["name"] for l in call("describe")["data"]["layouts"] if l["name"] == "Title Only")
    def drawn(add):
        slide = call("ppt_add_slide", layout=layout)["created"][0]
        add(slide)
        view = FeedClient()
        view.update(session, doc)
        return view.svg(view.slides[-1])
    def places(svg):
        """Each drawn text's words, with the first letter's place across and its baseline, px, in its shape."""
        found = {}
        for part in svg.split("<text ")[1:]:
            part = part.split("</text>")[0]
            down = float(re.search(r'\by="([-\d.]+)"', part)[1])
            group = re.findall(r"translate\(([-\d.]+), ([-\d.]+)\)", svg[:svg.index(part)])[-1]
            words = "".join(re.findall(r"<tspan[^>]*>([^<]*)<", part))
            for span in re.findall(r"<tspan([^>]*)>([^<]*)<", part):
                down += float((re.search(r'\bdy="([-\d.]+)"', span[0]) or [0, 0])[1])
                across = re.search(r'\bx="([-\d.]+)', span[0])
                found.setdefault(span[1], (float(group[0]) + float(across[1] if across else 0), float(group[1]) + down))
        return found
    long = "Barges on the old canal carried more gravel in spring than in any season before the new lock was opened"
    def chart(title):
        return places(drawn(lambda slide: call("edit_chart", target=slide, action="add", chart_type="column", text=title,
                                               categories=["Spring", "Summer"], data=[{"name": "Barges", "values": [5, 3]}],
                                               box={"x": 40, "y": 120, "w": 450, "h": 252})))
    short, tall = chart("Barges by season"), chart(long)
    lines = [words for words in tall if len(words) > 12 and words in long]
    assert len(lines) > 1 and " ".join(lines) == long, tall
    # (the plot, its foot where it was, starts lower by the lines more)
    assert tall["0"][1] == short["0"][1] and max(tall.values(), key=lambda at: -at[1])[1] == short["Barges by season"][1], (short, tall)
    top = lambda chart: min(at[1] for words, at in chart.items() if words.isdigit())
    assert top(tall) > top(short) + 15 * (len(lines) - 1), (short, tall)
    box = {"preset": "textbox", "box": {"x": 40, "y": 130, "w": 400, "h": 60}}
    def text(run, **look):
        paragraph = {**look, "runs": [{"text": "Van keys", **run}]}
        return places(drawn(lambda slide: call("ppt_add_shape", slide=slide, items=[{**box, "paragraphs": [paragraph]}])))
    centred = text({"size": 20}, align="center", bullet="bullet")
    letters, mark = centred.pop("Van keys"), next(at for words, at in centred.items() if len(words) == 1)
    assert 0 < letters[0] - mark[0] < 60 and mark[0] > 100, (letters, mark)
    high = {font: text({"size": 40, "font": font})["Van keys"][1] * 0.75 for font in ("Arial", "Consolas")}
    # (the paragraph's end, in the theme's face, counts too; by the faces' hhea metrics it was 1.4)
    assert abs(high["Arial"] - high["Consolas"] - 0.25) < 0.15, high
print(f"  titles ok: a long chart title in {len(lines)} lines with its plot under them, a centred text's bullet beside it, Consolas",
      "as high in its line as on Windows")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: the deck's own table style and looks on tables, shapes, icons and drawings, followed when they change,
# told by check where something departs, and a placed table, a reference in a drawing and a hidden text (v2027.01.01)
import sys
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
ICON = b'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M13 2 4 14h6l-1 8 9-12h-6z"/></svg>'
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(1), "made-up-looks.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, dict(doc=doc, **arguments))
        assert reply.ok, reply.to_json()
        return reply.to_json()
    call("ppt_set_theme", table_style={"name": "Harbour", "regions": [{"region": "header", "fill": "accent2", "text": "bg1", "bold": True}], "default": True},
         looks=[{"name": "card", "look": "fill bg1; line #DDE5DF 0.75; corner 6; text tx1 14"},
                {"name": "badge", "look": "fill accent2; corner 4; icon bg1 20 tile 30"}])
    def slide():
        return call("ppt_add_slide", layout="Title Only", title="Berths let by season")["created"][0]
    box = lambda x, y: {"x": x, "y": y, "w": 200, "h": 80}
    # a shape older than the look takes it, an icon stands on its tile, and both follow a change
    first = slide()
    shape = call("ppt_add_shape", slide=first, items=[{"preset": "rect", "box": box(60, 150), "text": "Barges"}])["created"][0]
    call("ppt_set_shape", items=[{"target": shape, "look": "card"}])
    icon = call("ppt_add_picture", slide=first, items=[{"image": session.add_blob(ICON, "bolt.svg"), "look": "badge", "box": box(300, 150)}])
    assert icon["data"]["items"][0]["box"]["w"] == 30, icon
    picture = lambda: bytes(tools.dispatch(session, "render", {"doc": doc, "slides": [first], "width": 480}).images[0].data)
    before = picture()
    call("ppt_set_theme", looks=[{"name": "card", "look": "fill #F4B183"}])
    assert picture() != before
    # a table placed by a drawing, with the note under it; the value a reference names
    second = slide()
    table = call("ppt_add_table", slide=second, data=[["Quay", "Boats"], ["North", "12"], ["South", "9"]])["created"][0]
    drawn = call("ppt_add_svg", slide=second, svg=f"<svg viewBox='0 0 960 540'><g transform='translate(60 150)' style='display:flex; "
                 f"flex-direction:column; gap:12px; width:600px'><use href='{table}'/><g look='card' style='display:flex; padding:10px'>"
                 "<text>Two quays</text></g></g></svg>")["data"]
    placed, note = drawn["placed"][0][3], next(m[3] for m in drawn["made"] if m[2] == "rect")
    assert placed[2] == 600 and 10 < note[1] - (placed[1] + placed[3]) < 14, drawn
    # a shape over a text is told by the call, and check names what is in no look
    over = call("ppt_add_shape", slide=first, items=[{"preset": "rect", "box": box(60, 150), "fill": "#1F3A5F"}])
    assert "collisions" in str(over), over
    told = str(call("check", include=["template"]))
    assert over["created"][0] in told, told
print("  looks ok: a shape and an icon follow the deck's looks, a drawing places a table with its note under it, a covered text",
      "and a shape in no look are told")
PY
    "$work/$agent/bin/python" - "$root" <<'PY'
# pptx-agent: arrows no font but the package's maths font has are drawn, each its own, and a word keeps its
# letter spacing where a part of it has another colour (v2027.01.01.1)
import struct, sys, zlib
from ooxml_edit.tools import Toolbox
from pptx_agent.tools import FORMAT, GROUPS, TOOLS
sys.path.insert(0, f"{sys.argv[1]}/tools")
import budgets
def ink(png):
    """Where a PNG of dark letters on white has ink in its band of text: the columns, each with its dark pixels."""
    at, data = 8, b""
    while at < len(png):
        size, kind = struct.unpack(">I4s", png[at:at + 8])
        body = png[at + 8:at + 8 + size]
        if kind == b"IHDR":
            width, height, depth, colour, *_ = struct.unpack(">IIBBBBB", body)
            assert depth == 8 and colour in (2, 6), (depth, colour)
            step = 3 if colour == 2 else 4
        data += body if kind == b"IDAT" else b""
        at += size + 12
    raw, line, dark = zlib.decompress(data), width * step, {}
    above = bytearray(line)
    for y in range(height):
        filtered, row = raw[y * (line + 1)], bytearray(raw[y * (line + 1) + 1:(y + 1) * (line + 1)])
        for x in range(line):
            a, b, c = (row[x - step] if x >= step else 0), above[x], (above[x - step] if x >= step else 0)
            nearest = min((abs(b - c), 0, a), (abs(a - c), 1, b), (abs(a + b - 2 * c), 2, c))[2]
            row[x] = (row[x] + (0, a, b, (a + b) // 2, nearest)[filtered]) & 255
        for x in range(0, line, step):
            if 205 < y < 275 and row[x] < 128:
                dark.setdefault(x // step, set()).add(y)
        above = row
    return dark
with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, workers=0) as tools:
    session = tools.session()
    doc = session.open(budgets.deck(1), "made-up-arrows.pptx")
    def call(name, **arguments):
        reply = tools.dispatch(session, name, dict(doc=doc, **arguments))
        assert reply.ok, reply.to_json()
        return reply
    layout = next(l["name"] for l in call("describe").data["layouts"] if l["name"] == "Title Only")
    def drawn(*runs):
        slide = call("ppt_add_slide", layout=layout).created[0]
        call("ppt_add_shape", slide=slide, items=[{"preset": "rect", "fill": "#FFFFFF", "line": {"color": "#FFFFFF"},
            "box": {"x": 60, "y": 200, "w": 800, "h": 80}, "paragraphs": [{"align": "left", "runs": [
                {"text": text, "size": 40, "font": "Calibri", "color": colour} for text, colour in runs]}]}])
        return ink(call("render", slides=[slide], width=960).images[0].data)
    arrows = [drawn((arrow, "#111111")) for arrow in "\u27f6\u27f5\u21bb\u21ba\u21d1\u21d3\u21a9"]
    assert all(arrows) and all(one != two for i, one in enumerate(arrows) for two in arrows[:i]), "two arrows are one box"
    whole = max(drawn(("AVAVAVAVAV", "#111111")))
    parts = max(drawn(*[(text, colour) for text, colour in zip("AVAVAVAVAV", ["#111111", "#222222"] * 5)]))
    assert abs(whole - parts) <= 1, f"a word in two colours ends at {parts} px, in one at {whole}"
print("  arrows and runs ok: seven arrows drawn, each its own, and a word in two colours as wide as in one")
PY
  fi
done
