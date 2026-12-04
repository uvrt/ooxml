- `xlsx_read` and `xlsx_query` of a dataset (`d:by_region`) answer as xlsx-agent 0.1 did, with or without a
  `doc`, in place of refusing as not supported: its values paged with their `d:` addresses, rows by position,
  range, key or key set (`key` naming the key column), `columns` picked, a value's `sources` paged by unit,
  `dataset` saying where it came from and whether it is stale; a query filters and sorts its rows as a
  table's. Until `xlsx_derive` is ported, the datasets read are those the application keeps.
