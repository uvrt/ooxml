# What the workbook tools support

The tools in `xlsx_agent.tools`, as a model sees them. Their definitions are fixed: the same
names, arguments and descriptions as xlsx-agent 0.1.43's, for every provider, but for the tools a
registered decision changed or added (`crates/ooxml-oracle/changed-definitions.toml`). Each workbook is
held by the Rust core; a tool runs there once it is served for workbooks.

## Served

| Area | Tools | Notes |
|---|---|---|
| Workbooks | `open_document`, `close_document`, `read_blob` | a workbook (`.xlsx`, `.xlsm`, `.xltx`, `.xltm`) opened from a blob, with its kind, sheets, hidden sheets and tables; a `.xls`, `.xlsb` or encrypted file refused saying what it is; closed; a text blob read a page at a time |
| New workbooks | `NEW_DOCUMENT` (`new_document`, added by the application: `Toolbox([*TOOLS, NEW_DOCUMENT], ...)`) | a blank workbook as Excel makes one (`Sheet1`, the title and author given), or a template blob's content saved as a workbook (its properties the template's: a title or author given is ignored, with a warning); a size refused |
| Data exports | `DATA_TOOLS` (`data_open`, `data_query`, `data_profile`, `data_distinct`, `data_search`, `data_group`, `data_join`, `data_close`; added by the application with the folder their stores are built in: `Toolbox([*TOOLS, *DATA_TOOLS], ..., data_dir=...)`) | CSV, TSV, JSON and NDJSON exports the application registers by name (`session.register_data(name, path)`), alone or in a zip among other documents, queried without loading them into a workbook: opened with their readings, filtered, sorted and paged, profiled, their distinct values counted, searched, grouped with counts, sums, minimums, maximums and means, joined across tables and exports; `describe` lists them; the model never sees a path; without `data_dir` a call is refused naming it |
| History | `undo` | the session's steps of the workbook |
| Properties | `set_properties` | title, author, subject and typed custom properties; PivotTables marked to refresh when Excel opens the file (round 61) |
| Saving | the application's `session.save(doc)` | every part as the file stored it, byte for byte |
| Saving | `save_document` | the workbook as xlsx, xlsm or xltx, its shared strings compacted; a VBA project refused for a kind without macros; the file reopened and every cell changed since the open read back |
| Configuration | `format(...)`, `declare`, `policy`, `narrow` | checked for their form by the core, in 0.1's codes, paths and words |

## Refused, with nothing changed

Every other workbook tool, and the shared tools on a workbook
(`describe`, `find_text`) answer `refused`: the error's
`details.not_supported` names the tool and its action (`"xlsx_manage_sheets rename on a
workbook"`), and `valid_options` lists the
tools a workbook is served by. So is `open_document` of a workbook while declared tables or a
write policy apply to it, and a deck's or document's call that reads a workbook's table (a
`from`, a `{{t:...}}` reference, a check of numbers).
