- **The Python implementation of workbooks is gone** (Phase 4, S3). Every workbook is held by the
  Rust core through ooxml-edit's `Toolbox`: it opens, holds, undoes and saves the workbook, and runs
  every call of a workbook tool. xlsx-agent is `xlsx_agent.tools`: `TOOLS`, `FORMAT`, `GROUPS`,
  `PROMPT`, `STRICT_FIRST`, `TOOL_HINTS`, `detect`, `format`, `declare`, `policy` and `narrow`. The
  tools' definitions are unchanged, for every provider.
  - Removed: the `Workbook` API and everything under it -- `xlsx_agent.Workbook` and the rest of the
    package's top level (addresses, datasets, `derive`, `compare`, `schema`, `declare`, `redact`...),
    `xlsx_agent.read`, `xlsx_agent.edit` and `xlsx_agent.formula` -- with the Python tool handlers in
    `xlsx_agent.tools` (`tool_error`, `ERRORS`, `QUERY_CODES`, `REGION_CODES`).
  - The application's configuration is checked by the Rust core in 0.1's codes, paths and words:
    `format(grouping=..., local_dates=..., tables=...)`, `declare`, `policy` and `narrow`.
  - The dependencies on lxml and ooxml-common are gone.

  Instead: the tools, through `ooxml_edit.tools.Toolbox` with `xlsx_agent.tools`' `TOOLS` and `FORMAT`.
