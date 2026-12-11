- Appending rows to an Excel table again and again (`xlsx_write_table` at `t:<table>`) no longer grows memory and
  time with the table. The rows the writer makes share their element and attribute names and the heads of
  elements without attributes. A sheet's rows are spliced into its data, so a version shares all but its last
  chunk of rows with the one before. The row index each version carries is shared in chunks too. On a made-up
  100,000 × 8 table grown in 5,000-cell calls, resident memory went from about 15 KB to 3 KB per row, and the CPU
  of an append went from 150 ms near 10k rows and 230 ms near 100k to about 120 ms at both. Undo is exact as before.
