- **Merged cells, sheet protection and hidden rows and columns in the workbook tools** (round 61,
  r61-merge), as Excel for Mac writes them (measured: `excel/observations/merge-excel.json`):
  - `xlsx_format` `merge: true` merges each target range: only its first cell's value stays and
    the reply lists every value dropped (`dropped`, with a warning); every cell takes the first
    cell's format. `merge: false` splits the merged areas the targets meet, changing no cell, as
    Excel's Unmerge does (`like` with the first cell gives every cell its format). A write into
    a merged area's other cells is refused naming the area and the call that splits it.
  - `xlsx_manage_sheets` `protect` (optional `password`, `allow`: what stays allowed, Excel's
    default selecting cells) writes Excel 365's protection (SHA-512, a random 16-byte salt,
    100,000 spins); `unprotect` takes the password that opens it, Excel's own hash or the legacy
    16-bit one, or `force`. The password is never kept or echoed back.
  - `xlsx_format` `hidden: true|false` hides or shows whole rows and columns; `describe` lists
    each sheet's `hidden_rows` and `hidden_columns`. A row of height 0 reads as hidden, as Excel
    saves it.
