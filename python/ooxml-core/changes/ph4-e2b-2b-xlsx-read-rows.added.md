- `xlsx_read` of a sheet's cells that one table's data rows hold reads those rows, as xlsx-agent 0.1 did:
  `held_by` names the table, the rows (by key where the table's key column has every key unique, else by
  position or a row range) and what was read; `cells` gives the cells asked for, and the first such read
  in the workbook's session says so once. `cells_only: true` reads the cells alone. `key` names the column
  a row by key is looked up in; where it cannot be that, it is read as what it was meant as (a column to
  read, or the row's key) with a note, or refused with the columns that can be the key as the options.
  These were refused as not supported.
