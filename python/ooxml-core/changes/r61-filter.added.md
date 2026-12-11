- `xlsx_format` sets an AutoFilter (round 61): `autofilter: on` on a header row target (Stock!A1:F1) puts the
  filter buttons over the header and the rows below it; on a table's header row it sets the table's own filter.
  `filter` gives criteria per column (by header or letters): a value list (`values`, `""` the blank cells, dates as
  whole days) or Excel's custom comparison (`op`/`value`, a second `op2`/`value2`, `or`). It is written as Excel for
  Mac writes it (`autoFilter`, `filterMode`, the hidden `_xlnm._FilterDatabase` name; a table's in its part), and the
  rows the criteria exclude are hidden, because Excel does not apply saved criteria when it opens a file. The reply
  lists the hidden and shown rows as runs, bounded with counts. `autofilter: none` takes the filter away and shows its
  rows (a table keeps its buttons; its criteria are cleared).
