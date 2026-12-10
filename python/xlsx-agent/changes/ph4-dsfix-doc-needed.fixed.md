- `xlsx_read`, `xlsx_query` and `xlsx_derive` called without `doc` and naming no `d:` dataset answer
  `invalid_arguments` at `doc` again, "doc names the workbook (only a dataset, d:, needs none)", as 0.1 did,
  instead of `refused` (not supported); the error's `try_call` is the same call with a `doc` to fill.
