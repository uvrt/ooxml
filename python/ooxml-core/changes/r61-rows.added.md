- `xlsx_rows_columns` inserts or deletes whole rows or columns of a sheet as Excel does (round 61): every reference
  follows, on every sheet, in defined names (print area and titles too), merged areas, data validations, conditional
  formats, the autofilter, tables (a column put in inside a table becomes a table column), column widths, row heights,
  notes and drawings. A reference to deleted cells becomes `#REF!`; the reply counts the formulas that now hold one
  (`ref_formulas`) and lists where. Inserted lines take the format of the line before. Refused with a code, nothing
  changed: `array_split`, `off_grid`, `table_header_row`, `protected`, `not_measured`, `not_rewritten`. Measured in
  Excel for Mac: `crates/ooxml-oracle/excel/observations/structure-excel.json`.
