- `xlsx_profile` profiles a table's or region's columns, or one column, as xlsx-agent 0.1 did, in place of
  refusing as not supported: per column its cells, fill and formula share, each type with its first addresses
  and the majority type, min/max/mean over that type (an exact sum), distinct values (listed with counts when
  12 or fewer), text lengths in characters and words, dates stored as text, its validation lists' allowed
  values, its flags and its formulas' cache statuses. Columns are paged within the result's characters, with a
  `columns` choice and a cursor; texts over 200 characters and lists over 100 values are cut and counted.
