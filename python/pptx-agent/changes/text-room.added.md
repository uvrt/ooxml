- Text that does not fit says how much of it does: `room` (`characters`, `lines`, `at` a size) and `cut`, the
  characters to lose, in `checks`, `check` and `ppt_set_text`'s `fits`. The text cut there fits. Where no number
  can be told, `no_room` says why.
- `set_cells`, and `ppt_set_text` on table cells, tell the rows whose height the text changed (`row_changes`): the
  height PowerPoint draws, what it was, the cell that sets it, the height without that cell, and the characters
  to lose for the old height.
- `ppt_edit_table` `set_cells` takes `fit_rows: true`: the written rows fitted to their text in the same call and
  undo step, answered without the whole table.
- `ppt_read_slides` `detail: "room"` with `targets` (shapes, cells, table columns) and `size` tells about how much
  text fits before anything is written.
