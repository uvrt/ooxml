- `xlsx_read` with `formulas` where the workbook hides cells from the model (a declared table's hidden column,
  a withheld sheet) gives each formula whose text reaches such a cell without its text
  (`"formula_withheld": true`), as xlsx-agent 0.1 did, in place of refusing as not supported. It reaches one by
  a reference over it, a structured reference to the hidden column or the whole table, a defined name over it
  or whose formula reaches it, `INDIRECT` or `OFFSET`, a reference that cannot be placed, or the withheld
  sheet's name anywhere in the text; a shared formula is judged by its group's text and the range it fills.
