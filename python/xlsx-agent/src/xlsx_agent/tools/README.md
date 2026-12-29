# Using the workbook tools with a model provider

> Since Phase 4 S3 every workbook is held by the Rust core, and a tool not served for workbooks
> yet is refused as not supported ([SUPPORTED.md](SUPPORTED.md)). This guide describes the tools
> as they are defined -- their definitions are unchanged -- and the Python API it names in places
> is gone.

The tools in `xlsx_agent.tools` are defined once, in a provider-neutral canonical schema
([`ooxml_edit.tools`](https://github.com/uvrt/ooxml-edit/blob/main/docs/TOOLS.md)). A
`Toolbox` turns them into each provider's definitions, runs the model's calls with
`toolbox.dispatch(session, name, arguments)`, and turns the results back into that
provider's messages. What each tool takes and returns: [ROADMAP.md](../../../ROADMAP.md),
"Tools"; the library underneath: [docs/api-tour.md](../../../docs/api-tour.md).

| Call | Sends |
| --- | --- |
| `definitions("anthropic")` | every tool; the core loaded, the rest deferred behind the BM25 tool-search tool, `cache_control` on the last core tool. Only `xlsx_set_cells` is sent strict: Claude's strict plan is for writing tools, and the others read |
| `definitions("openai-responses")` | the Responses API (GPT-6): the core as functions, each other group a deferred `namespace`, and `tool_search` |
| `definitions("openai-chat", groups=[...])` | Chat Completions, which has no tool search: the core and the groups named |

**Status (0.1.0, and E1 and E3 of 0.2).** Read and derive, the edit foundation -- the
shared `save_document`, `undo` and `batch` serve workbooks (E1) -- and typed cell writes:
`xlsx_set_cells` in the deferred `xlsx_edit` group (E3). `save_document` hands the
application the workbook as `xlsx`, `xlsm` or `xltx`, its formula cells with their
calculated values, reopened and every written cell read back first. The
definitions pass Claude's and OpenAI's documented rules offline
(`ooxml_edit.tools.adapters.anthropic_problems`, `openai_problems`), and on Claude online
(`tests/test_tools_online.py`, marked `provider`): Claude accepts them as sent, and the
loaded core counts **6,334 tokens** (claude-sonnet-5-5's count-tokens, 2026-10-30, round
25, 12 definitions; 4,958 at R14). The budget was 6,500; the user lets the core grow past
it for a good tool. Three tasks were run on Claude
(claude-haiku-5-5) and are kept as golden transcripts (`tests/golden/`). The tools have not
been run live on OpenAI yet; the loop below is the siblings', which a production user ran
on Azure OpenAI's Responses API.

## Groups

| Group | Tools |
| --- | --- |
| `core` (always loaded) | `open_document`, `undo`, `batch`, `read_batch`, `describe`, `find_text`, `save_document`, `xlsx_read`, `xlsx_profile`, `xlsx_query`, `xlsx_derive`, `xlsx_compare`, `xlsx_validate_data` |
| `shared_misc` | `close_document`, `read_blob`, `set_properties` |
| `xlsx_edit` (E3, E4, E5) | `xlsx_set_cells`, `xlsx_write_table`, `xlsx_manage_sheets` |
| `xlsx_format` (E7) | `xlsx_format`: font, fill, border, alignment, number format, locked, `like` or a named `style`, column `width` or `fit` (Excel's AutoFit, measured), row `height`, `freeze`, `gridlines` |
| `xlsx_trace` (round 31) | `xlsx_trace`: rows of a table or dataset, each with the rows it rests on and why (`source`, `names` by key, `lists` its key), every value in full, within a size budget, what did not fit listed |
| `xlsx_record` (round 53) | `xlsx_record_values`: values you judged from a column's text, one per row by key, kept as `d:<id>` (key, the values' column, `note`), each value's source the cell judged; keys matched among rows with text (a heading or spacer row repeating a key is left out; round 54), unknown or repeated keys and empty source cells refused before keeping, rows with text and no value listed (`not_recorded`); `add: true` adds to the dataset, `type: "number"` keeps numbers |

`describe` and `find_text` are the shared tools with the workbook's handlers: one
definition for decks, documents and workbooks alike. `describe` of any document also
lists the session's datasets (ooxml-edit 0.30.0): id, columns, types, row count and
`from` -- `d1/t:Sales` for a derive from a workbook, `d:by_rep` for one from a dataset --
never their values.

`read_batch` (ooxml-edit 0.78.0, round 32) reads many things in one call: records by key,
cells, regions, queries, traces, `describe`, each op answered as the call alone, within its
own `max_result_chars`, the reply within 96,000 characters; what does not fit is listed in
`not_returned`, with `resend`, the call that asks for it. It changes nothing, so a reader
(`roles=["review"]`) has it; a writer reading record after record uses it too, rather
than a call per record. A change among its ops is refused, pointing at `batch`.

`save_document`, `undo` and `batch` are the shared ones too (E1). A workbook's undo step is
one call (or one `batch`), and its version is the workbook history's: undoing every step
gives the bytes that were opened, and a dataset derived before a change is current again
once the change is undone. `undo`'s `scope` takes a sheet's name: that sheet's latest step
is taken back while no later step changed what it changed -- a step that touched what
every sheet shares (the workbook part, shared strings, styles, the calculation chain,
which the first write of a session always does) is taken back by a plain undo only; a
caller's own undo (`Session.view`) follows the same rule. `save_document`'s validation
report is the structure check (`Workbook.validate`) against the one the workbook opened
with: a new issue refuses the save; `open_document`'s `baseline_problems` counts those
issues (cell facts such as numbers stored as text are `describe`'s).

**What a call changed, for a co-authoring client.** Every result carries `result.touched`
(the sheets and parts the call changed) and, beside it, `result.changed_parts` (ooxml-edit;
the application's, never the model's): the zip parts the call changed, `{"doc": "d1",
"part": "xl/worksheets/sheet1.xml"}` each, by name -- what the client uploads after the call
and checks an incoming change against; `[]` for a read, a save, an error. A first write of a
session also changes `xl/workbook.xml` (`fullCalcOnLoad`, so Excel recalculates) and the
shared strings where it writes text; both are listed. A save copies every entry whose bytes
did not change as it read it, byte for byte -- its local header, data, data descriptor if it
has one, and central directory record -- so a workbook saved without an edit is the bytes it
was opened from, and each saved entry keeps its MS-FSSHTTPD chunk signature; entries keep
their order, and a part written anew has no data descriptor and no ZIP64 record where no
size needs one.

**Writing cells** (`xlsx_set_cells`, E3). Each item of `cells` is an `address` and
exactly one of `text` (always literal, `"=x"` too), `number`, `bool`, `date` (`YYYY-MM-DD`,
or the session locale's order with a four-digit year, optionally with a time after it --
`YYYY-MM-DD hh:mm[:ss]`, kept to the millisecond -- or a time of day alone, `hh:mm`, into a
cell whose format shows it; a General cell, a new one too, and one of a format Excel
replaces for a typed value -- percentage, currency, time -- gets Excel's format as in Excel:
the short date, listed in `short_date`, or `m/d/yyyy h:mm`, `h:mm`, `h:mm:ss`, listed in
`time_format`; a number format such as `0.00` needs `format`), `formula` (`=D10*2`, the only way to
write one; a table's own row as typed, `=[@Qty]*2`, is stored as Excel stores it,
`Sales[[#This Row],[Qty]]*2`, and read so; a newer function too, `=XLOOKUP(...)` as
`_xlfn.XLOOKUP(...)`; see *Newer functions* below), `blank: true`
(the value goes, the format stays) or `markdown` (rich text: `**bold**`, `*italic*`,
`~~strike~~`, each line a line of the cell, `-` and `1.` items shown as `•` and numbers;
`xlsx_agent.markdown`). `xlsx_read`'s `markdown: true` gives text as that Markdown --
rich runs marked, list lines as items, the rest escaped -- so that writing it back gives
the same cell; a cell given line breaks in a row of a fixed height is listed in
`fixed_height`, with a warning. `replace_formulas: true` writes over formula cells.
Every refusal -- a value refused, a formula cell without `replace_formulas`, an array
formula or merged cell, a table's header, a column the application withholds from the
model -- comes before anything changes, each by code and address in the error's
`details`; at most 5,000 cells a call, one undo step. Afterwards every formula value the
workbook gives is calculated where it can be (`cache: calculated`; Excel recalculates when it
opens the file), the same in every tool and in a deck's or document's table or chart. One not
calculated keeps its saved value (`cache: invalidated`: not known to be outdated by your
edits), with the reason in `not_calculated`. Where an edit changed a cell it rests on, however
far back, or that cannot be ruled out (`INDIRECT`, `OFFSET` or `A1:INDEX(...)` in a formula not
calculated, a circle, a sheet that changed, a table reference that names other cells than before, cells the application withholds), the saved value is taken out: the cell is blank with
`cache: absent`, `not_calculated` counts it in `outdated`, and Excel calculates it when it opens
the file. Such a cell counts as a formula without a value: left out of measures, blank to a
filter, placed blank from a source. The other cells an array formula, a spill or a data table
fills follow its first cell: their values are taken out with its, blank with `cache: absent` though
they hold no formula of their own (no `formula`), and counted under its cell. A dataset
derived from such values is stale, and a table placed from them says so in one warning
with the first cells and the reasons. `describe`, `xlsx_compare` with `cells` and
`find_text` without a range calculate at most 200,000 cells of a workbook (reason
`limit` past them).

**Newer functions and results of many cells.** Type a formula as in Excel: a function newer than the
file format gets the prefix Excel stores it with, and so do the names `LET` and `LAMBDA` give
(`_xlpm.`) and `E9#`; a text that has them stays. Each formula is one cell's: where Excel
would fill the cells beside it (`=SORT(A2:A9)`), it shows one value, listed in `one_of_many`; where
an operator takes a whole range inside a function (`=SUM(A2:A9*B2:B9)`), another value or an error,
listed in `other_value`; and a function that is neither one of Excel's we measured nor a name of the
workbook is listed in `unknown_function`. Each comes with a warning that says what to write instead;
not every such formula can be told from its text.

**What a save writes for formulas.** After an edit that makes Excel recalculate, every formula cell in
the saved file (`save_document`'s and `session.save()`'s) holds the value the tools give, so
programs that do not calculate (a preview, a mail client, openpyxl) show the same numbers:

- calculated: that value, also in place of another one the file held, whichever program put it there;
- not calculated and outdated by the edit: no value. Such a program shows an empty cell until Excel
  opens the file and saves it;
- not calculated and not outdated: the saved value it had. The formula itself never changes, and the
  file still asks Excel to calculate everything as it opens (`fullCalcOnLoad`);
- never edited, or only formatted: every formula cell stays as it was, and an unedited workbook is
  the file you opened, byte for byte.

`save_document` says in `saved.without_value` how many formula cells were left without a value, and
why in `saved.not_calculated`, as a read does. `TODAY` and `NOW` are saved as of the moment of the
save, where the session has a time zone.

*Hidden cells.* You own the file, so a formula cell you hide from the model (a hidden column or sheet)
is saved with its value. A formula the model can see that reads a hidden cell or a redacted
text, also through other formulas, is different: once an edit outdated it, it is saved **without** a
value, because the file may be opened for the same model again and would tell it what you hide.
In a program that does not calculate such a cell is empty, until Excel opens the file and
saves it. One no edit touched keeps its value.

**Writing a block or a table** (`xlsx_write_table`, round 44, E4). `at` a first cell
with its sheet (`Stock!B2`): `headers` in that row and `rows` below, each row's cells as
`xlsx_set_cells`' value fields (`{}` a blank), or `from` a dataset (`d:<id>`: its columns
and rows); `table: true` (or a `name`) makes an Excel table with its filters and the
workbook's default style banded by rows (`style`: another). `at` a table (`t:Orders`):
the rows are appended to it -- it grows, its calculated columns are filled, a totals row
moves below (`Workbook.append_rows`). Refused, changing nothing, over cells holding values
(unless `overwrite`), a merged area or another table, a table name Excel refuses (with one
that would do), columns withheld from the model; at most 5,000 cells a call. Returns the
range written (`range`, `table`, `table_range`, `totals`, `filled`). Sent non-strict: its
cells are objects in an array in an array, and the strict set stays `xlsx_set_cells`.
`new_document`'s xlsx handler is `xlsx_agent.tools.NEW_DOCUMENT`, not in `TOOLS`: an
application that offers new workbooks adds it (`Toolbox([*TOOLS, NEW_DOCUMENT], ...)`); in
the core it would cost about 225 estimated tokens, past the core's budget.

**Data exports** (`xlsx_agent.tools.DATA_TOOLS`, opt-in like `NEW_DOCUMENT`: about 3,220
estimated tokens for the eight, characters / 3.5; 2,710 o200k tokens as compact JSON, 4,510
indented, after round 64 said each thing once, from 2,963 and 4,841). `data_open`, `data_query`, `data_profile`, `data_distinct`,
`data_search`, `data_group`, `data_join` and `data_close` query CSV, TSV, JSON and NDJSON exports
without loading them into a workbook. The application gives
the folder their stores are built in, and registers each export by name; the model names it and
never sees a path:

```python
toolbox = Toolbox([*TOOLS, *DATA_TOOLS], formats=[FORMAT], groups=GROUPS, data_dir=cache_folder)
session = toolbox.session()
session.register_data("orders.csv", "/srv/exports/orders.csv")    # or a zip of exports
```

`describe` lists the session's exports (name, kind, and for an open one its tables and rows);
without `doc` it answers for the session alone: its open documents, datasets and exports. The
user's locale (`Toolbox(locale=...)` or `session(locale=...)`) decides a column that reads both ways
only when the application gave one; `session.register_data(name, path, locale="nl-BE")` gives one
export its own (a `Locale`, or a BCP 47 tag whose decimal mark and date order come from the Unicode
CLDR), and the session's stays its documents'. The tags known, each with its decimal mark, grouping
mark and date order, are `ooxml_edit.tools.data.LOCALES` (a bare language's tag:
`ooxml_edit.tools.data.LANGUAGES`).

`toolbox.system_prompt()` prints a sentence when its tools are there (TOOLS.md, "The prompt follows the
tools"): the data tools' fragment (`ooxml_edit.tools.data.PROMPT`) wherever one of them is offered, and the
workbook fragment, with the shared lines about documents and saving, only where a workbook tool of this
library's own is (`describe` and the other shared tools do not count). An agent of the data tools alone is
told nothing about workbooks.

**Which key is which.** A reply's `key` (`from.key`, and each export's in `data_open`) is the first 16
hex digits of the store's content key: the BLAKE3 hash of how the export was read (format, header,
delimiter, decimal mark, date order, the user's locale, readings, the reading rules' version) and of its
bytes as read (a zip member's inflated, a `.zst`'s decompressed). A kept dataset's provenance gives it
whole. It is neither the registered name nor the file's SHA-256: one file read two ways has two keys.
The SHA-256 the application registered the file with (`register_data(name, path, key=...)`; a zip's,
for its members) is `registered_key`, in `data_open`'s export entries and a kept dataset's provenance
(`right.registered_key` for a join's other export). It is left out where no key was given, never
computed.

A page's total and the next page's cursor are on the reply itself (`total`, `next_cursor`), not in
`data`; send `cursor` with the same call for the next page. A data reply leaves out the envelope
fields that say nothing (`doc`, `version`, and `changed`, `warnings`, `checks` and the like when
empty). `data_query`, `data_group`, `data_join` and `data_distinct` take `id`: the whole answer
(every matching row, or the first `limit`) is kept as `d:<id>`, which `xlsx_write_table` and
`xlsx_derive` take as `from`; each value's sources name its record, and the dataset's provenance the
call that made it.

`data_join` answers counting questions over a parent and its children in one call: `right_where`
filters the right's rows before they join (a left join keeps every left row, matched only with
the rows that pass), `kind: "anti"` gives the left rows without a match, and `group_by` and
`measures` (`count_distinct` among them) group the joined rows as `data_group` does. "Enabled
accounts per department without a fido2 method": `{"left": "users.csv", "right": "methods.csv",
"on": "user_id", "kind": "anti", "right_where": {"column": "method", "op": "eq", "value":
"fido2"}, "where": {"column": "enabled", "op": "is_true"}, "group_by": "dept"}`.

A refusal names another tool as its way out only where the session offers it. An application
that sends some of the toolbox's tools says which (`toolbox.session(tools=sent)`, read as
`system_prompt(tools=...)` reads them), so that a data-only agent is never pointed at a workbook
tool.

How an export is read, as `data_open` reports it:
- **Delimiter.** Tab, `;`, `|` or `,`: the one whose count holds on the header and every record
  but a few with extra fields. A close call warns, naming both and the `data_open` call with
  `delimiter` that reads the other way.
- **Format.** A name's extension says it (a final `.zst` passed over); with none, the first bytes
  (decompressed) do. Content that starts as the other format is warned of.
- **Encoding.** A byte-order mark decides it, then `encoding` (a WHATWG label), then UTF-16 found by
  its bytes, then UTF-8, then Windows-1252. Anything but UTF-8 is reported as `encoding` and
  `encoding_by`.
- **Lines above the header.** A title or a "generated on" line is passed over and listed under
  `skipped`. `skip_lines` sets the count instead, and `skip_lines: 0` reads the first line as the
  header.
- **Extra fields.** A record's fields past the header become columns `_extra1`, ...
- **Blanks.** `blank_values` names values to read as blanks; none are by default.
- **Columns read as text.** A column whose values mostly read as one type says why in its readings
  (`text_because`).

**Sheets** (`xlsx_manage_sheets`, E5; round 44). One `action` a call, each one undoable
step: `add` (`name`, `position`: 1 the first tab, the end by default; an empty worksheet as
Excel makes one), `rename` (`sheet`, `name`: every formula, defined name, rule,
validation, chart series and pivot cache naming it rewritten as Excel rewrites them,
listed in `rewritten`; hyperlinks, which Excel leaves, in `not_rewritten`), `clear`
(Excel's Clear All on every cell: references to the sheet stay -- the way to regenerate a
sheet), `delete` (refused while anything refers to the sheet, each referent in
`details.referents` by kind and address; `force` writes `#REF!` into each, as Excel does),
`hide` and `unhide` (the active tab moves to a visible sheet; the last visible sheet is
never hidden). Already so is no error: `changed: false` with a `note`. An `add` given only
`sheet` takes it as the name. A sheet withheld from the model is neither reached nor named:
a referent on one is counted (`referents_withheld`). The workbook's structure lock, a
protected sheet (for `clear`) and the host's write policy (a sheet covered whole) refuse
before anything changes. Sent non-strict (the strict set stays `xlsx_set_cells`). Merged
cells are `xlsx_format`'s `merge`: `true` merges each target as Excel's Merge Cells does (the
values past the first cell listed in `dropped`), `false` splits the merged areas the targets meet.

**Notes** (round 61). An item's `comment: {text, author}` writes the cell's note, with or
without a value, in the same step: replaced where the cell has one (its author kept unless
given), `text: ""` removing it; written as Excel writes a note (the comments part, its VML
shape beside the cell, `legacyDrawing`), and read back by `xlsx_read comments=true`. The reply's
`notes` lists the cells `added`, `replaced`, `removed`, `unchanged` and `absent`. A note is
written by a cell's address only; a threaded comment's cell, and a sheet protected with its
objects, are refused.

**Properties** (round 61). `set_properties` sets a workbook's `title`, `author` and `subject`,
and its custom properties (`custom`: each a `name` and one of `text`, `number`, `bool` or
`date`; none removes it; names compare case aside) through the one writer decks use, and
returns the properties as they now are; `describe` shows them (`properties`, custom ones with
their `type`). `language` is refused: a workbook has no editing language. `refresh_pivots: true`
marks the PivotTables' caches (all, or `pivots` by name) to be refreshed when Excel opens the
file -- Excel for Windows refreshes them; Excel for Mac keeps the flag but does not refresh --
and `false` takes the mark away; a workbook without PivotTables is refused (`no_pivot`).

**Text XML cannot carry** (R63b). `xlsx_set_cells` writes text holding control characters
(and a carriage return, and text that reads as an `_xHHHH_` escape) as Excel writes it,
`_xHHHH_`, and names those cells in `escaped`; it reads back as given.

**Guards** (`xlsx_set_cells`, X4). An `address` may name a value by its row's key,
`t:stock/P-7/Quantity`: the row holding the key now, wherever it moved; a key two rows
share, a key no row has, a row by place (`#3`), a table without a declared key column and
one whose key column holds formulas (`formula_key`: keys are values the application
supplies) refuse (named `cells[n]`, never by the key). A key no row has starts a row only
where an item's `row` allocates it (X6): the sheet row number of a free row of the table's
declared `capacity` (`describe` shows `capacity` and `free`), continuing its data rows with
no blank row between -- the application allocates the rows, in its instructions or by a
write policy over the capacity rows it opens. A row outside the capacity (`not_capacity`),
one of the data rows (`data_row`), a row not empty (`not_free`: a formula returning `""`
too), a row or key allocated twice (`allocated_twice`), a gap (`capacity_gap`, naming the
next free row), a key a row already has (`existing_key`) and a full capacity
(`capacity_full`) refuse, as `allocate[n]`; a free capacity row named by its address is
refused. There is no "next free row" form in the tool. Each item's `expect` (the type
now: `empty`/`blank`, `text`, `number`, `bool`, `error`, `formula` -- a formula cell is
never empty) and `expect_value`
(the value now as read, as text: a number's digits, `true`/`false`, a date `YYYY-MM-DD`)
refuse the call when the cell holds something else, `details`'
`held` naming each such cell's type, never its value; `revision` (a result's `version`)
refuses it when the workbook has changed since. A protected sheet's (`sheetProtection`)
locked cells are never written; its unlocked cells are, as Excel lets them be typed into
(measured, round 46), its protection untouched, and a refusal names the unlocked cells. The application's
write policy -- `xlsx_agent.tools.policy(session, {"cells": ["Stock!D10:E209"],
"tables": [{"table": "stock", "columns": ["Quantity"], "new_rows": true}], "formulas":
false})` before the session opens the workbook (`{"cells": []}`: nothing writable), or
`Workbook.open(..., policy=...)` in Python; `narrow(session, ...)` only narrows it --
refuses every cell outside it, by address, by key, in a batch op alike (`not_writable`,
`formulas_not_allowed`), and `describe` shows it as `writable`. Without a policy a
session writes as its `edit` role allows. A policy naming a sheet, table or column the
workbook lacks refuses `open_document` (`bad_policy`, with the entry's `path`).

## Setup (every provider)

```python
from ooxml_edit.tools import Toolbox
from xlsx_agent.tools import FORMAT, GROUPS, TOOLS

toolbox = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS)   # toolbox.close() when done
session = toolbox.session()                                 # clock=... for a fixed clock
session.open(xlsx_bytes, name="sales-july.xlsx")            # the model calls it "d1"
system = toolbox.system_prompt(extra=HOUSE_RULES)           # your guidance after the tools'
task = ("In d1, total the revenue by region as the dataset by_region, "
        "then report each figure with its address.")
```

If you send an agent only some of the tools, give `system_prompt(tools=[...])` the same ones: it then names no
other (TOOLS.md, "The prompt follows the tools").

A workbook can also come in as an input the model opens itself:
`b1 = session.add_blob(xlsx_bytes, name="sales.xlsx")`, then `open_document` with
`{"blob": "b1"}`. `.xlsx`, `.xlsm`, `.xltx` and `.xltm` open; `.xls`, `.xlsb` and encrypted
workbooks are refused with the reason. A macro is never run.

**Roles.** Every workbook tool but `undo`, `xlsx_set_cells`, `xlsx_write_table` and
`xlsx_manage_sheets` reads, so those are the `review` role's (ooxml-edit 0.45.0,
[TOOLS.md, "Roles"](https://github.com/uvrt/ooxml-edit/blob/main/docs/TOOLS.md)); `undo`,
`xlsx_set_cells`, `xlsx_write_table` and `xlsx_manage_sheets` are `edit`'s. A reviewer's toolbox,
`Toolbox(..., roles=["review"])`, sends the same definitions without those (and without the
`xlsx_edit` group), and in a
toolbox with the deck or Word tools a reviewer keeps every reading workbook tool.

| Role | Workbook tools |
| --- | --- |
| `review` | `describe`, `find_text`, `xlsx_read`, `xlsx_profile`, `xlsx_query`, `xlsx_derive`, `xlsx_compare`, `xlsx_validate_data`, `xlsx_trace`, `read_batch` |
| `edit` | `undo`, `xlsx_set_cells`, `xlsx_write_table`, `xlsx_manage_sheets` |
| any | `open_document`, `close_document`, `read_blob`, `batch`, `save_document` |
Agents sharing one session (ooxml-edit 0.46.0) each work through a view of it,
`session.view(roles=[...], context={...})`: the workbook and the datasets derived from it
are the session's, so a deck writer's view uses the `d:` an analyst's view derived.

**The user's locale.** How text that looks like a number or a date is read (numbers stored
as text), and the language of the language-dependent built-in number formats, is the
application's setting -- never the model's -- per toolbox or per session, with the shared
`ooxml_common.locales.Locale`:

```python
from ooxml_common.locales import Locale

belgian = Locale(decimal_separator=",", thousands_separator=".", date_order="dmy",
                 language="nl-BE", list_separator=";")
toolbox = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, locale=belgian)
other = toolbox.session(locale=None)                  # en-US
```

Without one it is en-US, never the server's. Two reader settings are not locale facts and
go on the format: `xlsx_agent.tools.format(grouping=True, local_dates=False)` in place of
`FORMAT`. `grouping` (on) reads `1,234.5` as a number in en-US; `local_dates` (off: ISO
8601 only) reads `3/4/2026` in the locale's date order, as Excel does. A format code's own
locale tag (`[$-409]`) wins for its cells. No tool definition or prompt changes.

**The user's time zone.** `TODAY()` and `NOW()`, and every formula that rests on them, are
calculated once the application says where the user's day begins, per toolbox or per session,
with an IANA name or a `datetime.tzinfo`:

```python
toolbox = Toolbox(TOOLS, formats=[FORMAT], groups=GROUPS, time_zone="Europe/Amsterdam")
other = toolbox.session(time_zone="Asia/Tokyo")       # one user's own
```

- Without one they are not calculated: the cells keep their saved values, or have none, with the
  reason `time_zone` in `not_calculated`. The zone is never guessed, the server's never used.
- Python's `zoneinfo` reads the name. An unknown name is refused at once (`ArgumentError`), and
  so is any name where the machine has no time zone data (the package `tzdata` brings it).
- The time is the session's `clock`, read once for each call: one moment for a whole `batch` or
  `read_batch`, and for every page of one `read_rows`. `NOW()` is cut to a hundredth of a second.
  A read gone on with a `cursor` is a new call, with its own moment.
- In a workbook Excel saved last, the cells Excel itself recalculates on opening (it marks them)
  are calculated where `TODAY` or `NOW` is behind them, and all others keep their saved values.
  A marked cell that cannot be calculated keeps its old value, with the reason. Not seen, so
  silently as saved: a marked cell that reaches `TODAY` or `NOW` only through the text of an
  `INDIRECT` or `OFFSET`, or through a defined name whose formula reads such a cell; the other
  cells of an array formula that only reads such a cell; and data tables.
- A workbook that another application saved last, or one set to manual calculation, shows the
  day of its last save until it is edited, as all its saved values.
- A dataset, a table or chart placed in a deck or document, and a value written into a text keep
  the values of when they were made; a new day does not mark them stale. A sync or a fill from an
  address of the workbook (`from: "t:Due"`) reads it again, with that call's day; one from a
  dataset (`from: "d:due"`) gives the dataset's values, so derive it again first.

**Declared tables.** The application often knows its workbooks better than any detection:
which sheets hold one table (the same header on every area's sheet), on which row the
header is, which column is the key, what a long header means, and which columns the model
must not see. It says so as plain data -- its own configuration mapped to this -- on the
format (every workbook it opens) or on one session (the workbooks it opens from then on,
in place of the format's); no tool takes it, so no definition grows:

```python
from xlsx_agent.tools import declare, format

tables = {"tables": [
    {"name": "checks", "sheets": "Area *", "header_row": 3, "key": "Ref",
     "description": "One row per check, every area",
     "fields": [{"header": "Rating (1 to 5, in halves)", "id": "rating",
                 "description": "The reviewer's rating"},
                {"header": "Remark", "hidden": True}]},
    {"name": "run", "type": "key_value", "sheets": "Run facts"}]}
toolbox = Toolbox(TOOLS, formats=[format(tables=tables)], groups=GROUPS)
declare(session, tables)              # or per session, in place of the format's
```

`t:checks` is then one table over every `Area ...` sheet, rows in the sheets' order, each
value with its own cell (`'Area South'!C5`); `t:checks/S-2/rating` finds the row's sheet;
`describe` shows `rating` with its description, and never `Remark` -- no tool shows it, an
address naming it is `not_found` without it among the options, and a read of the sheet's
cells gives its cells as `{"a": "'Area North'!E4", "withheld": true}`. A declared table
over an Excel table replaces it: `describe` lists `t:checks` alone, and the Excel table's
`t:` name is refused toward `t:checks`; a defined name over a hidden column is refused
and not listed. `t:run/author/value`
reads a key-value table. A workbook the declarations do not fit is refused at
`open_document` (`refused`, with the declaration's `code` and `path` in `details`); one
marked `optional` is skipped where its sheets are not there.

A table's data rows end at the first row that holds neither a value nor a formula in its columns
(or at `last_row`): a row of formulas is a row, whatever they give, also `""` or nothing saved yet. A
total directly under the data is therefore a row too: declare `last_row` to leave it out.

A key column may hold formulas. Its keys are checked as the workbook opens (a blank, `no_key`; two
rows with one key, `duplicate_key`) by the values a read gives: the calculated ones where Excel
would not keep the saved ones, and the refusal says so where they differ from those in the file.
A key that is not known then is neither: one not calculated, one calculated from a saved value that
may be out of date, and one that rests on `TODAY` or `NOW`, with or without a `time_zone`, since
another day may give others. The table is declared, and `session.opening_warnings(doc)` and the
`warnings` of `open_document` say how many keys were not checked, why, and the first cells. Every
rule is in
`xlsx_agent.declare` and docs/api-tour.md, "Declaring tables".

A field may also clean its column's text -- `"clean": {"strip": "^Lead:[^;]*;\\s*",
"collapse_space": true, "split": ";"}`: a leading label stripped, white space collapsed, a
cell split into a list (`"t": "list"`) -- applied where the table is read, never to the
key column. `"extract": "Status:\\s*(\\S.*)$"` gives a column the text one capture group
finds near the end of each cell (searched for in its last 256 characters, and once more
where the label it begins with last occurs; not found: blank): a status line at the end of
a narrative becomes a column of its own, with its cell as its source. `"after": ["Review
state", "Next step"]` beside an `extract` reads the value after the labels' last
occurrence anywhere in the cell (a plain search, case aside). A cell holding the label but
no value the pattern finds reads blank, `extract_unmatched`: counted, with its first cell,
in `describe`, `xlsx_profile`, `xlsx_derive`, `xlsx_read` and `xlsx_query`, with a
warning. Clean rules are the application's, never a model's. A value a rule changed says `"cleaned": true`; `xlsx_read` and `xlsx_query`
pages count them (`cleaned`: count and first addresses), `xlsx_profile` and `describe`
flag them, `xlsx_derive` counts them per column, and a slide's or document's table from
`t:` gets a list as one cell with a line per item and a warning saying how many values
were cleaned. A pattern that could backtrack without bound is refused when declared.
See `xlsx_agent.clean` and docs/api-tour.md, "Cleaning text".

A field can also read another column's cells by rules of its own, beside it: `{"id":
"part", "from_field": "notes", "clean": {"extract": "Part:\\s*(\\S+)$"}}` (sources: the
cells read; never written through, `derived_column`; `describe` shows `derived_from`).
`"on": "shown"` in a `clean` applies its rules to number cells too, as the text Excel
shows them (where that is measured; else the cell reads blank, `unmeasured_format`).

Terms can be redacted from everything a workbook shows -- `{"redact": ["Acme Corp",
"re:Project\\s+\\w+"], "with": "[redacted]"}` among the declarations: every cell, header,
comment, link, drop-down list, sheet name and an Excel table's column names reads with the
match replaced, in every tool and in a deck's or document's `from`; a formula holding a
match keeps its value, not its text, and `find_text` never finds a term. The model sees
the replacement only -- no count, no flag. See `xlsx_agent.redact`.

**A citation's cell** (round 25). `xlsx_read` of a sheet's cell or range inside one
table's data rows -- `'Q3 review'!$K$83`, as a citation in the workbook's own text writes
it -- reads the table row(s) holding it: `target` is then the rows' `t:` address
(`t:Items/I-80` by key, else by position), `cells` the address asked for, and `held_by`
the table, the rows and `"read": "rows"` (the first such read also warns that the row was
read instead of the cell); `columns` picks the row's columns. Any other sheet read says
`"held_by": null` (cells read as themselves); `cells_only: true` reads the cells as stored
and still names the rows in `held_by`. A sheet row is never a data row's position: follow
`held_by`.

**Dates stored as text.** `xlsx_derive`'s `min` and `max` take dates and give a date. On a
column whose dates are stored as text they are refused, and the error says so in one step:
its `details` give the `issue` (`date_as_text`) and its `cells` (the count, the first
addresses), and the message the `coerce: ["date_as_text"]` that reads them as dates. Text
in the locale's day order (`3/4/2026`) is `local_date_text` without `local_dates`: no
coercion reads it then. `first` and `last` take any column as it is; their dates stored as
text stay that in the dataset (`date_as_text`), so a derive from it takes `coerce` too. A
`coerce` that read nothing says it did not apply. `xlsx_profile` gives
the range of a column's dates stored as text (`date_text`) beside its flag.

**A pivot's columns, listed** (round 27). `xlsx_derive`'s `pivot_values` --
`{"pivot": "Status", "pivot_values": ["Open", "Held", "Closed"]}` -- gives one column per
listed value, in that order, rows or none: `count` 0 where none occur, every other measure
blank (a sum of nothing is not 0). Values are written as filter values are and matched as
`group_by` groups, by type and value (in a number column `"5"` is the number 5, not the
text `"5"`). Values present but not listed are no columns: their rows are left out
(`left_out`, `not_listed`) and each value is named in `pivot_unlisted` with its row count;
a group holding only such values is still a row, its cells empty. The blank cells are
listed as `""` (round 28), their column named `(blank)` as without `pivot_values`; a text
value `"(blank)"` is then `(blank) (text)`. A refused value is named by its place,
`pivot_values[2]`, and what is wrong with it.

**Joins** (round 25). `xlsx_derive`'s `join` --
`{"from": "t:Issues", "on": ["Ref", "Items"], "columns": ["Issue"]}` -- adds another table's
or dataset's columns to each row of `from`, by key, before `where`, the groups, the measures,
`sort` and `top`. Every row is kept (blank when unmatched); a list key (a split column)
matches by any item; when a row matches several, every joined cell is a list (one row per
row of `from`, so its counts and keys stay true; placed in a deck or document, one item per
line). A name clash is renamed `Status (Issues)`; `joined` in the result says what was
matched. Without `group_by`, `measures`, `bins` or `pivot` the joined rows are the dataset
-- the table an agent places, each joined value with the joined rows' cells as sources. It
goes stale when either side's source changes, the joined one's too.

**Fills** (round 35). `xlsx_derive`'s `fill` --
`[{"column": "Limit", "from": "Default limit", "coerce": "number"}]` -- gives each blank
cell of `column` (no value, or text of no characters: a formula's `""` counts as blank)
the same row's `from` value, after the join (so `from` may be a joined
column, looked up by key) and before `where`. It never overwrites; several fills apply in
order. `coerce` (`number`, `date`) reads text as the derive's `coerce` does. Each filled
value's sources are the `from` cells and it carries `"filled": "<from>"` in the rows (and
in an `xlsx_read` of the dataset); `filled` in the result counts per fill the cells filled,
`coerced` and left blank (`unfilled`, by reason), with first addresses. Without
`group_by`, `measures`, `bins` or `pivot` the filled rows are the dataset.

**A filter** (round 51). `xlsx_derive` with `where` alone -- no `group_by`, `measures`,
`bins`, `pivot`, `join` or `fill` -- keeps the matching rows as the dataset, every column,
in the table's order (`sort` and `top` apply; at most 1,000 rows), each value with its own
cell as source. `sort` or `top` without `where` does the same with every row: the five
largest rows are `sort` and `top: 5`. To count them instead: `measures: [{fn: count}]`
(`matched` gives it too).

**Datasets (`d:`).** `xlsx_derive` keeps its figures in the session as a dataset,
`d:<id>`: columns, rows, and beside every value the cells it came from. `xlsx_read` reads
it back (`{"target": "d:by_region", "sources": true}`, no `doc` needed; `columns` picks
its columns in order, as a table's: `{"target": "d:by_region", "columns": ["Region",
"total"]}`, round 28), `xlsx_derive`
derives from it again, and it outlives `close_document`. When the table has a key column
(the one `describe` reports, or one the caller declares with `Workbook.declare_key` on the
session's workbook), a value's sources are written by key, `t:Stock/{SKU-0001,SKU-0004}/Qty`:
they name the same cells after a consultant inserts or sorts rows, where ranges would not.
Without one they are ranges, as before. A row by key is a target (`t:Parts/BX-17`;
`key` names its key column when several could be, `columns` picks its columns, in order).
`xlsx_read` takes `*` for every row
(`t:Stock/*/Price`) and key sets (`t:Stock/{SKU-0001,SKU-0004}/Price`, read in that
order); `Workbook.expand` turns either into one address per cell, for a check that every
required cell was used. A dataset whose workbook has
changed since is marked stale, never refreshed. An application's own figures are a dataset
too: `Dataset.from_records(rows, types={"opened": "date"})` (ooxml-edit), kept with
`session.keep_datasets`. A Python `date`, `datetime` or `time` in it needs no label; ISO
text is a date only in a column labelled `date` (`datetime`, `time`), or with
`coerce: ["date_as_text"]`. The labels are `number`, `percent`, `date`, `time`,
`datetime`, `text`, `bool` and `error`. Datasets are ooxml-edit's, so one session
can hold a workbook beside a deck or a document -- one toolbox with each library's tools
and formats:

```python
from pptx_agent.tools import FORMAT as DECK, GROUPS as DECK_GROUPS, TOOLS as DECK_TOOLS
from xlsx_agent.tools import FORMAT as WORKBOOK, GROUPS as BOOK_GROUPS, TOOLS as BOOK_TOOLS

toolbox = Toolbox([*DECK_TOOLS, *BOOK_TOOLS], formats=[DECK, WORKBOOK],
                  groups=[*DECK_GROUPS, *BOOK_GROUPS])   # a shared tool merges its kinds
```

**Comparing two versions.** `xlsx_compare` pairs rows by key and opens on a summary per
table: for each column, the cells changed, and for numbers and dates how many went up and
down and the largest move each way, named by key --
`{"rating": {"changed": 4, "up": 2, "down": 2, "max_up": "t:checks/A3/rating +1.5", ...}}`
-- and the rows added and removed by key. The differences that follow name each cell by
key too (`"at": "t:checks/A3/rating"`, with its sheet address in each workbook), so an
answer cites the same cell after rows are inserted or sorted, and carries its row's
`label` -- the row's text in the table's first text column other than the key
(`"label": "Hex bolt M6"`) -- so an answer names the row by what it is, not only by its
key. The summary is on the first page; the differences page as before. A column the
application declared hidden is never compared, named or used as the label.

`cells: true` (X5) compares every cell by address instead -- tables too only when named --
formulas by their normalised text, so a formula changed or pasted over as its own value is
found even where the cached values agree: `cells` on the first page gives the counts per
kind (`formula_changed`, `formula_to_literal`, `literal_to_formula`, `formula_removed`,
`formula_added`, `value_changed`, `cache_changed`), each kind's cells as ranges (50 at
most; `cache_changed`: the same formula with another value, as `xlsx_read` gives it; one
with no value on a side is counted in `not_compared`, one compared by an old value in
`old_values`, with `not_calculated` for `a` and `b`) and, when the session has a write policy (`xlsx_agent.tools.policy`), `outside`: the
changes it does not allow. `formula_text: true` pages each changed formula's text as a
difference (`{"formula": "formula_changed", "at": "Stock!I10", "a": ..., "b": ...}`).
`cells` also has `structure` (X6), apart from the cells: counts by kind and the first 50
changes (`{"kind": "validation_changed", "at": "Stock!D10:D200"}`) of defined names
(`name_added`, `name_removed`, `name_changed`), data validations (standard and `x14` alike),
merged areas and conditional formats (`conditional_format_added`, ...); every one is
outside the write policy (`outside`'s `structure`). With `formula_text` each one's formulas
are a difference too (`{"structure": "name_changed", "at": "Markup", "a": ["1.4"], "b":
["1.5"]}`). A table compared by key whose key cells hold formulas says `formula_key`: its
rows are paired by cached keys, which move with the rows.

**Data validations.** `xlsx_read`'s `validations: true` lists the rules over the target
(the range as asked, not clipped to the used range, since input cells are often empty), on
its first page: `origin` (`standard` or `x14`), `type`, `operator`, `cells`, and for a list
its `source` and whether it `resolved` (`range`, `count`, or the `reason` it did not:
`indirect`, `offset`, `unknown_name`...); the formulas only with `formulas`.
`xlsx_set_cells` names the cells written with a value a resolvable rule does not allow
(`invalid`, with a warning) and those under a rule it cannot check (`unchecked`; a value not
in a list that has values not calculated is one, with the reason in `not_calculated`).

### Workbook tables into slides and documents

A deck or document tool that takes its rows from a source takes a workbook's table, or a
dataset, as they are: pptx-agent's `ppt_add_table` and `ppt_edit_table` (`from`,
`from_columns`) and the shared `edit_chart` (`from`, `columns`; ooxml-edit 0.22.0, O3).
docx-agent's tables follow. No figure is retyped, and the result names the cells every
placed value came from:

```python
session.entry("d2").document.declare_key("t:Stock", "SKU")   # the workbook, d2; or detected
toolbox.dispatch(session, "edit_chart", {
    "doc": "d1", "target": "s:256", "action": "add", "chart_type": "column",
    "box": {"x": 40, "y": 60, "w": 600, "h": 300},
    "from": "t:Stock/{SKU-0001,SKU-0004}", "columns": ["SKU", "Qty"]})
# result.data["from"]: {"source": "d2/t:Stock/{SKU-0001,SKU-0004}", "doc": "d2", ...,
#   "categories": {"column": "SKU", "rows": "1-2",
#                  "sources": ["t:Stock/{SKU-0001,SKU-0004}/SKU"]},
#   "series": [{"name": "Qty", "column": "Qty", "rows": "1-2",
#               "sources": ["t:Stock/{SKU-0001,SKU-0004}/Qty"]}]}
```

`from` is a table, name or region (`t:Stock`), one column of it (`t:Stock[Qty]`,
`t:Stock/*/Qty`), or a key set's rows in its order (`t:Stock/{SKU-0003,SKU-0001}`); one
value is refused (`invalid_arguments`), as is a table over `Limits.max_dataset_cells`
(`limit`, before a cell is read). Values come as `xlsx_read` types them: numbers as
numbers, dates as ISO 8601 text, blanks as blanks; nothing is coerced -- a number stored as
text stays text, and a chart refuses it, naming its cell. Each value's source is its cell
by key when the table has a key column (as a derive's are), else its cell address, and a
column's are merged (`t:Stock/{...}/Qty`, `Stock!C2:C9`). The workbook is only read: no
undo step, its version unchanged. `Workbook.dataset("t:Stock")` gives the same rows to a
script.

**Limits.** Every limit is the session's (`ooxml_edit.tools.Limits`, given to
`toolbox.session(limits=...)` or the toolbox), and every result says what it cut and gives a
cursor for the rest. The ones a workbook meets:

| Limit | Default | Bounds |
| --- | --- | --- |
| `max_package_bytes`, `max_parts`, `max_uncompressed_bytes`, `max_compression_ratio` | 200 MB, 2,000, 500 MB, 200 | a workbook, a file that comes in beside it and a zip of data exports ([which](../../../../ooxml-edit/docs/TOOLS.md)), checked from the zip's directory before it is unpacked |
| `max_documents` | 4 | open workbooks (and decks and documents) in a session |
| `max_result_chars` | 24,000 | one result |
| `max_list_items` | 50 | rows, matches, differences or problems on one page |
| `max_datasets`, `max_dataset_cells` | 50, 50,000 | datasets in a session; values in one |
| `max_cells_per_write` | 5,000 | cells one `xlsx_set_cells` or `xlsx_write_table` call writes |
| `max_field_bytes` | 2 MiB | bytes of one field of a data export; a longer field is refused with its whole length, record and column, naming the setting |

The model's defaults stay as they are; an application that writes large blocks itself raises
`max_cells_per_write` for its own session (`toolbox.session(limits=Limits(max_cells_per_write=250_000))`),
and the refusal of a call over it names the setting (`details.setting`, with `limit` and
`given`). A write is all or nothing: every cell of a call is checked before any is written,
so a call over the limit, or with one cell refused, leaves the workbook as it was. Writes
sent in chunks stay all or nothing together in a `batch` with `atomic: true`: the first
refused chunk refuses the batch, none of it kept.

And the tools' own: `describe` targets about 3,000 tokens, or its `max_tokens` (1,000 to
60,000: the whole catalogue, every region and column, when it fits), and names what it left
for `xlsx_profile` (a region's columns past those it summarises are `more_columns`, always
`{"count": n, "names": [...]}`: every name, or the first five when the catalogue is
tight). It lists the tables first, Excel's and then the declared ones, and never cuts them:
a tight catalogue leaves out detected regions only, and in the end gives a table by its name,
range and rows alone. Each sheet's `widths` are the widths its columns are given, by run
(`{"B:B": 42}`), in characters as `xlsx_format`'s `width` takes them (given back, the same
width); `xlsx_format` with `like` on whole columns gives them the width of the
cell's column too, and `like` naming a whole column (`Stock!D:D`) gives its format and width
to every target's columns, cells too. `xlsx_read` gives 50 rows by default and at most 500, and `xlsx_read`
and `xlsx_query` cut a cell's text at 2,000 characters unless `text_chars` says otherwise (in
`xlsx_query` also as `max_chars`, which in `xlsx_read` is a page's size)
(`cut.text` names the cells, the longest one's length and the call that gives them in
full, paged); `xlsx_derive` keeps
at most 1,000 result rows and shows 50, with at most eight sources per value, counted in
units -- a range, or one key of a key set (the rest through `xlsx_read`'s `sources`); `xlsx_validate_data` keeps 10,000 problems and
counts the rest. Nothing reads `Limits.soft_deadline`: a call on a very large sheet runs to
the end (ROADMAP.md, design rule 6).

**Pages.** A page of `xlsx_read`, `xlsx_query` or a dataset read ends at a row's end: a
row that does not fit after others starts the next page whole. Only a row alone wider than
a page is split between its cells, and its page says so (`cut.cells`: the cells of that row
the next page gives). A text alone longer than a page -- a cell holds up to 32,767
characters, a page at most `max_chars` (24,000) -- comes in parts, one a page: each part is
the cell with `from` (where in the text the part starts, in characters from 0) and `length`
(the whole text's), the first part with all the cell says, a later one its address and type;
`cut.continues` names the cell and `next_cursor` gives the next part. Join the parts in
order. `text_chars` still cuts each text first (a single cell read alone is not cut).

**Bulk reads for the application.** `xlsx_agent.tools.read_rows(session, doc, target)` (round
69) reads a target a page of rows at a time (10,000 by default), every page of one version, as
typed Python values or as `xlsx_read`'s cells; `read_cells(session, doc, target, **options)`
(round 63) gives every cell in one answer, `{"data", "pages", "version", "warnings"}`, each
cell whole as `xlsx_read` gives it. Both: [docs/bulk-reads.md](../../../docs/bulk-reads.md).

**Past the values.** A range, whole columns or rows are read within the used range (cells
with a value or a formula). With `comments` or `hyperlinks`, the first page also lists
`annotated`: the cells past the values inside the range asked for that hold a note or link
(at most 100; `cut.annotated` counts the rest and names the first not listed). With `merges`,
it lists the merged areas there too.

**What is never logged.** Every call is recorded on the session and logged to the
`ooxml_edit.tools` logger at INFO with its tool, documents, outcome, version and duration;
its arguments appear only as a digest (a hash and their shape: names, types, lengths), so a
filter value or a search text is not in the log (`Toolbox(log_arguments=True)` is the
application's choice to log them). Warnings, errors, exception messages and summaries carry
addresses, types and codes only -- never a cell's value, a comment, a formula's text or a
key -- and the test suite holds them to it with marker strings. Tool *results* do return
content: that is what the model asked for.

The provider SDKs read their keys from the environment (`ANTHROPIC_API_KEY`,
`OPENAI_API_KEY`).

## Claude (Messages API)

```python
import anthropic

client = anthropic.Anthropic()
tools = toolbox.definitions("anthropic")
messages = [{"role": "user", "content": task}]
while True:
    response = client.messages.create(model="claude-sonnet-5-5", max_tokens=8000,
                                      system=system, tools=tools, messages=messages)
    messages.append({"role": "assistant", "content": response.content})
    calls = [block for block in response.content if block.type == "tool_use"]
    if not calls:
        break
    results = [(c.id, toolbox.dispatch(session, c.name, c.input)) for c in calls]
    messages.append(toolbox.render_results("anthropic", results))   # tool_result blocks
```

The core is cached on the last core definition's `cache_control`; a system prompt over
Claude's minimum is cached too when you give it a `cache_control` block of its own.

## OpenAI (Responses API)

```python
from openai import OpenAI

client = OpenAI()
tools = toolbox.definitions("openai-responses")
items = [{"role": "user", "content": task}]
while True:
    response = client.responses.create(model="gpt-6", instructions=system, tools=tools,
                                       input=items)
    items += response.output
    calls = [item for item in response.output if item.type == "function_call"]
    if not calls:
        break
    results = [(c.call_id, toolbox.dispatch(session, c.name, c.arguments)) for c in calls]
    items += toolbox.render_results("openai-responses", results)    # function_call_output items
```

`items += response.output` passes reasoning items and a hosted tool search's calls back as
they came; only `function_call` items are dispatched, by their bare `name`. `dispatch`
takes the arguments as a dict or as the JSON string OpenAI sends, and never raises for the
model's mistakes: an error comes back as a result the model can read, naming the valid
options where there are some.
