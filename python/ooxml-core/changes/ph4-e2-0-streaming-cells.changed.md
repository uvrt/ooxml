- A workbook's cells are read straight from the sheet's XML, row by row, without building an element tree for
  each row; the shared strings likewise. The first read of a workbook table (a document's or deck's `from`, one
  of its values, a check of numbers) is about a quarter faster: 10,000 rows in 146 ms instead of 192 ms, 2,571
  rows in 76 ms instead of 104 ms. What is read is unchanged.
