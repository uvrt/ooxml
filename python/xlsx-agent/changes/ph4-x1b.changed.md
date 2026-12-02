- **A deck's or document's call reads a workbook's table again** (Phase 4, X1): its rows (`from`), one
  of its values (`{{t:...}}`) and a check of numbers are served by the Rust core, as xlsx-agent 0.1's
  `table_dataset` read them -- values, each value's source, the key column, type labels, number
  formats and formula caches -- each table's cells read once per workbook version.
  - Saved formula values are served only where Excel keeps them on open. A table holding a formula
    whose saved value Excel would recalculate (the workbook asks for a full calculation, calculates
    manually, or was not last saved by a current Excel), or a formula with no saved value, is
    `refused`: `details.code` is `stale_saved_values` with the `reason`, the first `cells` and their
    `count`, and the way out is "open and save the workbook in Excel, then try again". 0.1 served
    such values.
  - A defined name, a sheet-scoped name or a detected region (`t:Stock!A1`) is still refused as not
    supported.
