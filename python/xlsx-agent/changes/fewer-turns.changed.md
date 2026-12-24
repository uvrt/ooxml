- `xlsx_derive` with `sort` or `top`, and nothing grouped or measured, gives the rows, sorted and
  cut. Before, `top` alone (with or without `round`) and `sort: count` alone gave the count of the
  rows; for a count give `measures: [{fn: count}]`. `round` is now refused beside them, as beside
  `where`, and a sort by `count` as by any other column the rows do not have.
- `xlsx_read` and `xlsx_trace` say to leave `max_chars` out for the largest page, not its number.
