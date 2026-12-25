- A function newer than the file format that `xlsx_set_cells` or `xlsx_write_table` writes
  (`=XLOOKUP(...)`) is stored as Excel stores it, `_xlfn.XLOOKUP(...)`. The text was stored as given
  before: Excel showed `#NAME?`, or asked to repair the workbook (`SORT`, `FILTER`).
