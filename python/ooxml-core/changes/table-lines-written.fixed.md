- `ppt_edit_table`'s borders are seen along the whole edge asked for, merged cells included: a line is written on the cell that
  PowerPoint asks and on every cell on the other side of the edge, never on a cell that a merge covers. Width 0 writes no fill,
  where it left a line of width 0 that PowerPoint may still draw, and a width without a color takes the edge's color, or the text's.
- `insert_row`, `insert_column`, `delete_row`, `delete_column`, `merge` and `split` keep the lines around what they change: every
  edge has one line, stated alike by the cells on both sides. A table keeps its closing line when its last row is deleted, which
  goes further than PowerPoint.
- `check` lists `hidden_lines`: a line that PowerPoint does not draw because only a cell it does not ask states it, one covered by a
  merge, or the lower or right one of two, with the call that draws it.
- Pictures draw a line of width 0 that has a color, a table's or a shape's outline, as thin as PowerPoint for Windows does,
  0.14 pt; it was left out.
