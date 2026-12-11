- `xlsx_rows_columns` moves whole rows or columns of a sheet as Excel's Cut and Insert Cut Cells does
  (`action: "move"`, `lines`, `before`), several adjacent lines in one step (round 61). The cells, their formats,
  widths and heights, notes, merges, hyperlinks, conditional formats and data validations go with the moved lines,
  and every reference follows as Excel rewrites it: on every sheet, in defined names and the print area, the
  autofilter and tables (a table's columns or data rows moved among themselves are reordered). A move to where the
  lines already are changes nothing. Refused with a code, nothing changed: `move_into_itself`, `merge_split`,
  `array_split` and `table_split` (a merged area, array formula or table the move would part, which Excel refuses).
  Measured in Excel for Mac: `crates/ooxml-oracle/excel/observations/structure-excel.json`.
