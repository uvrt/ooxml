- `xlsx_query` queries a workbook's table or region as xlsx-agent 0.1 did, in place of refusing as not
  supported: the rows that meet every filter (`eq`, `in`, `gte`, `lte`, `contains`, `contains_any`,
  `words_gt`, `blank`, `not_blank`, `is_true`, `is_false`, with `loose`), each checked against its column's
  type, sorted, with the columns asked for, paged and cut as `xlsx_read` pages a table; `types`,
  `not_compared` and `loosened` per column, and a hint when `loose` would match. A dataset (`d:`) is refused
  as not supported for now.
