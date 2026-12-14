- **A long field no longer refuses its whole export** (data tools, round 65 L1). A field (a CSV
  field, a JSON value) is read whole up to `max_field_bytes`, now 2 MiB (was 32 KiB). The
  application raises or lowers it with its `Limits.max_field_bytes`. Past it, the export is
  refused with the field's whole length (read on to its end, nothing kept), its record and its
  column's name. The refusal's details give `limit`, `given`, `setting`, `record` and `column`
  (the message used to give the bytes read when reading stopped, and no column name).
- A record (a CSV line, a JSON item) is bounded by `max_record_bytes`, 32 MiB, and never by less
  than `max_field_bytes`. That is the bound JSON records had before (`max_columns x
  max_field_bytes`), now under its own name and applied to CSV records too. A record past it is
  refused with its whole length.
- `data_query` marks a text cut in its reply with a final `…`. `cut.long` lists up to 5 cut
  texts as `[row, column, whole length in characters]`. A row longer than the whole reply's
  budget has its texts cut to fit, where it used to be given whole past the budget.
  `data_distinct`, `data_search`, `data_profile`, `data_group` and `data_join` mark their cut
  values the same way.
