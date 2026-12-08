- A workbook whose `t="s"` cells name no shared-string item (its table missing or not related) is written:
  `xlsx_set_cells` no longer fails with an internal error there. Such a cell reads as no value, as the reader
  reads it, and a write over it replaces it. A part the save's structure check cannot read is reported as a new
  problem, `unreadable_part`, naming the part, and the save is refused; the check is never skipped.
