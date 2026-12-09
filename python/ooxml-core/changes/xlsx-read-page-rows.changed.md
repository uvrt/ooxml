- `xlsx_read` of a wide range reads only the rows its page shows. A page's rows are read, typed and given one
  at a time, and reading stops at the row where the page's character budget runs out. Before, every row up to the
  row limit (50 by default) was read and typed, and most of them were then dropped. On a 226-column used range,
  50 rows were typed for a page that showed 2. A sheet whose rows or cells are out of order is still read whole
  first. The reply is unchanged.
