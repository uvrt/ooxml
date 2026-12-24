- `ppt_tiles` makes a shape per row of a dataset or a workbook's table, in a grid: a heatmap or
  a set of cards in one call and one undo step. Its text is a pattern over the row's columns
  (`"{name}\n{score}"`), each value keeps its source, so `style_by_value` and `check` colour
  and check the tiles; `like` takes a shape's format, `group_by` starts a line per group. It
  returns the shapes' ids in row order and the ones whose text does not fit. With `targets` in
  place of `slide` and `grid` it fills shapes the deck has, row k into the k-th: each keeps its
  place, look and text format, and its old text and that text's sources go.
