- `ppt_add_shape`'s `measure` form and `fit_height` on the Rust core, as 0.1 measures: the text built in a shape of
  the item's preset (or a copy of its `like` shape) on a scratch copy of the deck and grown to the least height it
  fits at; lines, text height, box height, widest line, insets and wrap margin in points. A shape whose text needs
  nothing keeps its height under `fit_height` (0.1 shrank it to under half a point).
