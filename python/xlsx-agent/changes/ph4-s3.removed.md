- **The Python implementation of workbooks is gone** (Phase 4, S3). Every workbook is held by the
  Rust core through ooxml-edit's `Toolbox`: it opens, holds, undoes and saves the workbook, and runs
  every call of a workbook tool. xlsx-agent is `xlsx_agent.tools`: `TOOLS`, `FORMAT`, `GROUPS`,
  `PROMPT`, `STRICT_FIRST`, `TOOL_HINTS`, `detect`, `format`, `declare`, `policy` and `narrow`. The
  tools' definitions are unchanged, for every provider.
  - Removed: the `Workbook` API and everything under it -- `xlsx_agent.Workbook` and the rest of the
    package's top level (addresses, datasets, `derive`, `compare`, `schema`, `declare`, `redact`...),
    `xlsx_agent.read`, `xlsx_agent.edit` and `xlsx_agent.formula` -- with the Python tool handlers in
    `xlsx_agent.tools` (`tool_error`, `ERRORS`, `QUERY_CODES`, `REGION_CODES`).
  - Every workbook tool, `new_document` of a workbook, and the shared tools on a workbook
    (`describe`, `find_text`, `save_document`) answer `refused`: `details.not_supported` names the
    tool and its action (`"xlsx_manage_sheets rename on a workbook"`), and nothing changes.
    `open_document`, `close_document`, `read_blob`, `undo` and the application's
    `session.save(doc)` are served; a workbook saves every part as the file stored it.
  - The application's configuration is checked for its form by the Rust core, in 0.1's codes,
    paths and words: `format(grouping=..., local_dates=..., tables=...)`, `declare`, `policy` and
    `narrow`. A refusal is `xlsx_agent.tools.ConfigurationError` (a `ValueError` with `code`,
    `path` and `valid_options`) in place of `DeclarationError` and `PolicyError`. Until their ports,
    `open_document` of a workbook while declared tables or a write policy apply is refused as not
    supported.
  - A deck's or document's call that reads a workbook's table -- its rows (`from`), one of its values
    (`{{t:...}}`), a check of numbers -- is refused as not supported.
  - The dependencies on lxml and ooxml-common are gone.

  Instead: the tools, through `ooxml_edit.tools.Toolbox` with `xlsx_agent.tools`' `TOOLS` and `FORMAT`.
