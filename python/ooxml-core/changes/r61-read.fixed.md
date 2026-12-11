- `xlsx_read` gives a cell's whole text, up to Excel's 32,767 characters: a text alone longer than a page comes in
  parts, one a page, each with `from` and `length`, and `next_cursor` continues inside the text (`cut.continues`
  names the cell). Every read gave the same prefix of about 11,500 characters before, and the call `cut.text`
  suggested (`text_chars` as long as the text) gave that prefix again. `xlsx_query` and dataset reads page the same.
- A declared table's rows under a merged group label (a merged area of one column in its data rows) read the
  label's value, and `describe` flags it `merged_cells_filled`, as a detected region's always did. A read of the
  sheet's cells as cells is as stored.
