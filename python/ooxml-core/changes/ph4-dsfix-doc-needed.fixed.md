- `xlsx_read`, `xlsx_query` and `xlsx_derive` called without `doc` and naming no `d:` dataset are refused
  `invalid_arguments` at `doc` ("doc names the workbook (only a dataset, d:, needs none)"), as xlsx-agent 0.1
  refused them, with the call and a `doc` to fill as the way out. Before, they were refused as not supported
  (`"<tool> on a dataset"`).
