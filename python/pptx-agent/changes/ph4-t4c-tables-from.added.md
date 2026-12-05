- `ppt_add_table` (its `measure` form included) and `ppt_edit_table`'s `set_cells` take `from` on the Rust core: a
  dataset (`d:`), a run of its rows, or a table of another open document (`t:`), a workbook's saved values among
  them (refused, with what to do, where Excel would recalculate them on open), placed as the Word tools place them
  (`from_columns`, `header`, `date_format`, the table limits), the frame keeping where its values came from.
  `continue` is still refused as not supported yet.
