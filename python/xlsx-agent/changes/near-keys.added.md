- `xlsx_read`, `xlsx_trace` and `find_text` find a row by a key that differs from the record's by leading zeros or
  a letter prefix alone (`t:Parts/7` for `007`, `t:Parts/12` for `R-12`) where exactly one row matches, with a
  warning that names the row by its position. Several matches are refused with their rows. Writes
  (`xlsx_set_cells`, `xlsx_record_values`), joins, filters and compares still match keys exactly.
- `xlsx_query` takes `max_chars` for its `text_chars` (characters per text), with a warning. In `xlsx_read`
  `max_chars` is still the size of a page.
