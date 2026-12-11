- Every tool call checks its arguments with less work: a path such as `cells[4321].number` is written out only when
  a refusal or a note names it, the arguments are no longer copied whole to keep them for a refusal or to read
  them as the tool's types, and a call's dates classify each cell format once. On a made-up workbook, the CPU of a
  5,000-cell call went from about 71 to 50 ms (`xlsx_write_table` appending to a table) and from about 144 to
  102 ms (`xlsx_set_cells`). Refusals, notes and the cells written are as before.
