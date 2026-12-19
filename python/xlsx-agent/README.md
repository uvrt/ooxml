# xlsx-agent

Excel (`.xlsx`) workbooks for a model: it describes, reads, queries and derives from a workbook,
and edits it, through tool calls, every derived value traceable to its cells. The third library
beside [pptx-agent](../pptx-agent) and [docx-agent](../docx-agent).

The workbook is held by the Rust core, reached through [ooxml-edit](../ooxml-edit)'s `Toolbox`: it
opens, holds, undoes and saves the workbook, and runs every call of a workbook tool. xlsx-agent is
the workbook tool layer on it (`xlsx_agent.tools`): the tools' definitions, the format and the
application's configuration of it. There is no Python workbook API; every edit goes through the
tools. What changed in each version: [CHANGELOG.md](CHANGELOG.md).

- The tools, for Claude and OpenAI: [src/xlsx_agent/tools/README.md](src/xlsx_agent/tools/README.md).
- What the tools serve for workbooks: [SUPPORTED.md](src/xlsx_agent/tools/SUPPORTED.md).
- Beside the tools, the application's bulk reads of an open workbook's cells, a page of rows at
  a time (`read_rows`) or whole (`read_cells`): [docs/bulk-reads.md](docs/bulk-reads.md).
- Beside the tools, a workbook's sheets as Markdown, a window of rows at a time, for ingesting
  workbooks (`xlsx_agent.convert`): [docs/convert.md](docs/convert.md).

## Example

```python
from ooxml_edit.tools import Toolbox
from xlsx_agent.tools import FORMAT, GROUPS, TOOLS

with Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS) as toolbox:
    session = toolbox.session()
    d1 = session.open(workbook_bytes, name="inventory.xlsx")
    tools = toolbox.definitions("anthropic")             # what the model is sent
    result = toolbox.dispatch(session, "describe", {"doc": d1})
    saved = session.save(d1).data                        # the workbook's bytes
```

## Addresses

Every address the library returns (a value's `a`, a problem's or an error's address, a
find result, a range, a tool's output) is in one canonical form, written by one formatter:

- a sheet name bare where Excel writes it bare: letters of any script, digits, `_` and a
  `.`, starting with a letter or `_`, and not read as a cell on the grid (`A1`), an R1C1
  reference or one at its start (`R1C1`, `R`, `C2`, `R1x`), a boolean, or a `.` Excel
  quotes (`Q3.sales`): `Sales!B4`, `Überblick!B4`; any other name quoted, each `'` inside
  doubled: `'Q3 Sales'!B4`, `'Bob''s'!B4`, `'2024'!B4`, `'A1'!B4`, `'R1x'!B4`; a sheet by
  id `#3!B4`;
- column letters upper case, no `$`, rows without leading zeros;
- a range top left to bottom right (`A1:C9`), one of one cell the cell (`B4`); whole
  columns `A:C`, rows `2:5`, a whole sheet `Sales!`;
- `t:`, `d:` and `$` addresses as in [ROADMAP.md](ROADMAP.md), "Addresses".

The Rust core reads any spelling an address may be given in (`sales!$b$4`, `'Sales'!B4:B4`)
and writes it in that form (`ooxml-sheets`' `canonical_address`), a sheet's name spelled as the
workbook spells it, matched case aside. The quoting is measured (Excel for Mac 16.106 on macOS,
2026-10-27, 253 made-up sheet names): bare where Excel's saved formulas write a name bare,
quoted where Excel quotes it; Excel read every one of those names quoted, so a name is
also quoted where Excel is irregular (it writes some non-ASCII symbols bare and quotes
others, so every symbol is quoted). The full rules: `crates/ooxml-sheets/src/address`.

## Install

See [Installing](../../README.md#installing) in the repository README. From a checkout:
`pip install -e '.[test]'`, then `python -m pytest -q`.

`-e '.[dev]'` adds the linter and the type checker at the versions CI's `build` job runs:
`ruff check .` (a few bug-finding rules, no formatting) and `mypy` (the package, not
strict); both are configured in `pyproject.toml`. The package ships `py.typed`, so its
annotations are its types for a checker in the code that imports it.
