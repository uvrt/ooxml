- **A table, chart or reference from a workbook serves saved values Excel may recalculate**
  (round 63, R1). Word's `word_insert_markdown` and `word_edit_table` `from`, a deck's
  `ppt_add_table` and `edit_chart` `from`, and a text's references no longer refuse a workbook
  region with `stale_saved_values` when a formula's saved value is unverified (a workbook the
  tools wrote, one in manual calculation, one asking for a full calculation, one another
  application saved). They place the saved values, as `xlsx_read` serves them. A formula with no
  saved value is placed blank. The reply warns once per source: how many cells by state, as
  `xlsx_read` marks each (`invalidated`, `cached_unverified`, `absent`), the first 10 cells and
  how many more, and the `xlsx_read` that shows each cell's state. Nothing is marked in the
  document. Values are still never recalculated.
