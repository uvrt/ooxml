- `ppt_edit_table` runs on the Rust core for a table's cells and structure: `set_cells` (each cell by position or by
  its row's and column's labels), `insert_row`, `delete_row`, `insert_column`, `delete_column` (a merged region grown
  or shrunk with them, the frame kept in step), `merge` and `split`. `from`, and the sizing, formatting, style and
  flag actions, are refused as not supported yet.
- `ppt_add_table` gives a new table the deck's default table style (`tableStyles.xml`'s `def`), as PowerPoint does,
  instead of always Medium Style 2 - Accent 1.
