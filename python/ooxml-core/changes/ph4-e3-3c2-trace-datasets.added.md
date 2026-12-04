- `xlsx_trace` of a dataset's rows (`d:by_group/#2`, a row range, a key set, a row by key, the whole dataset) is
  served by the Rust core, as 0.1 answered it, in place of refusing as not supported: each row with the rows its
  values came from (`source`, with the columns), the names and lists of its text and of those rows; rows not
  traced listed as runs (`d:by_group/#51:#80`). A dataset derived from another workbook than `doc` is refused
  at `doc`, with the workbook it came from.
