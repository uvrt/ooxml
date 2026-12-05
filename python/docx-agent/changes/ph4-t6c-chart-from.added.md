- `edit_chart` `from` on a Word chart on the Rust core (the deck's engine): `add`, `set_values` and `add_series`
  take rows of a `d:` dataset or an open workbook's `t:` table, saved values only, with the chart's source record
  kept in `prov:source`. `word_edit_table`'s `from` naming one value of a workbook's table (not a dataset) is
  refused as rows, as 0.1 refused it; its `cells[].from` and `word_insert_markdown`'s `from` still read one value.
