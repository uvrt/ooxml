- A workbook's defined names and detected regions are sources, as xlsx-agent 0.1 read them. `t:Prices` (a
  workbook-wide name over a range) and `t:Stock!Prices` (a name local to a sheet) read the range with no header
  row, its columns named by letter (`Column C`). `t:Stock!A1` reads the region detected at that header cell: a
  single-row header over rows of data, a two-column key-value block, a title above it, merged cells of one column
  in its data rows filled. A header that is not simple is refused with why (`header_unclear`, details `reason`:
  `merged_header`, `rows_above`, `header_not_text` or `multi_row_header`). So are a name that is not a range
  (`not_a_range`, its reason) and a name over a column a declared table hides (`declared`). Deck and document
  `from`, `{{t:...}}` references, a check of numbers and a write policy naming a name or region now read them
  instead of refusing them as not supported. Like a table's, a
  name's or region's formula values Excel recalculates on open are refused (`stale_saved_values`), where 0.1
  served them marked `cached_unverified`.
