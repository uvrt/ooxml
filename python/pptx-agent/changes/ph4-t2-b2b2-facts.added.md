- `ppt_set_text` and `replace_text` keep values written by reference (`{{d:...}}`) on their shape or
  table, and follow the values a shape keeps when its text is rewritten; a table's source record drops
  the columns written without a source. Shapes with tags (`custDataLst`) are no longer refused by
  `ppt_set_text`, `ppt_format_text` and `replace_text`.
