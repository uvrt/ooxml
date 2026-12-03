- `xlsx_read` reads a workbook's cells, as xlsx-agent 0.1 read them, in place of refusing as not supported. A
  cell or range (`Stock!A1:H40`, `Stock!A:C`, `#1!`) is read with a rectangle, whole columns, rows and sheets
  clipped to the used range (`requested` says what was asked); a table, declared table, name or region (`t:...`),
  a column, rows by position, range or key, or one value reads its data rows, `columns` picking columns. Each cell
  comes typed with its address, with `formats` its number format and with `formulas` its formula's text; a declared
  column's cleaned values are marked and counted (`cleaned`, `extract_unmatched`), a cell a declared table hides
  comes as `withheld`, and the array blocks over the rows are listed (`arrays`). Pages hold `limit` rows and
  `max_chars` characters, texts are cut at `text_chars`, and `cut` with `next_cursor` says what was left out. A
  key its table's key column does not find names the columns that hold it, as the options for `key`. Still refused
  as not supported: a dataset (`d:`), `comments`, `hyperlinks`, `merges`, `validations`, `markdown`, `key`, a
  sheet's cells inside a table's data rows (0.1 read the table's rows), and `formulas` where the workbook hides
  cells from the model.
- A chart sheet or dialog sheet named where cells are read (a source, a region) is refused `refused`, as 0.1's
  read tools refused it, where it was an internal error.
