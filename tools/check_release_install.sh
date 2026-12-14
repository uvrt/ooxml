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
# xlsx_agent.tools.read_cells of a made-up workbook.  pptx-agent's environment saves a new
# deck and refreshes it with those bytes unedited: no change, no blocks.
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
items="docx-agent:png pptx-agent: xlsx-agent:"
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
PY
  fi
  # pptx-agent: our own save of a deck refreshed unedited is no change (round 65)
  if [ "$agent" = pptx-agent ]; then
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
PY
  fi
done
