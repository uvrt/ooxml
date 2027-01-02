- **`inherit` gives a table's cells back to its style**: `ppt_edit_table` `format_cells` with `fill: "inherit"` takes a cell's own fill away, and a
  border with `color: "inherit"` its own line, on both cells of the edge. `ppt_format_text` takes `color: "inherit"`: the text has the colour of its
  table style, its shape or its look again. Where a cell's fill goes and its text still has a colour of its own, the reply names the call for it. `check` with
  `include: ["template"]` gives that call for cells with a fill or lines of their own.
