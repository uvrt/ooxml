- `ppt_edit_table` runs on the Rust core for a table's sizes and look too: `set_widths` and `set_heights` (the frame
  follows), `fit_rows` (rows set to their text's height, the rows changed listed), `format_cells` (fill and borders,
  a shared edge styled on both cells), `set_style` and `set_flags`. `from` is still refused as not supported, and so
  is `fit_rows` on a layout's or master's table.
