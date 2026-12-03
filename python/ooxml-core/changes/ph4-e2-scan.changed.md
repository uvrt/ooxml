- A workbook's cells and shared strings are scanned rather than pulled: the XML reader hands out names, values and
  text borrowed from the part, nothing interned and no element built, with the tree parser's own rules, limits and
  errors (one reading core for both). The first read of a workbook table is about a third faster: 2,571 rows in
  58 ms instead of 78 ms, its first 100 rows in 27 ms instead of 47 ms, 10,000 rows in 102 ms instead of 147 ms.
  What is read is unchanged.
