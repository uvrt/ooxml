- `ppt_add_table` runs on the Rust core: a table added to a slide with its data, styled as PowerPoint inserts one
  (a header row, banded rows, the default style or one named by name or id), its columns `widths` wide, its text
  `size`, its rows at their text's height (`fill_box` shares the box among the body rows); and its `measure` form,
  which says each row's height and the pages the rows take. `from`, `continue`, and a table on a layout or master
  are refused as not supported yet.
