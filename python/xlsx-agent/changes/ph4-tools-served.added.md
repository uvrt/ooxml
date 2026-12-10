- **Every workbook tool is served by the Rust core**, as 0.1 answered it: `xlsx_read` (pages, a table's
  held rows, formulas withheld, comments, links and merges, validations, Markdown), `xlsx_profile`,
  `describe`, `xlsx_query`, dataset reads, `xlsx_record_values`, `xlsx_derive` (`where`, `bins`, pivots,
  `join`, `fill`, `split`), `xlsx_trace` of datasets, `xlsx_validate_data`, `xlsx_compare` (and `cells`),
  `xlsx_set_cells` (dates, Markdown, guards, by key), `xlsx_format` (cells and layout), `xlsx_write_table`
  (appended rows, Excel tables, from a dataset) and `undo` with a sheet as its scope. Declared tables,
  redaction, write policies, defined names and detected regions are sources again.
