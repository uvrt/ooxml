- **`ppt_compare_slides` compares tables inside** (pptx-agent 0.1.27's, byte-equal on its table tests): the
  header row's drawn height, fill and text size, the body rows' drawn height with their counts, column widths,
  cells' insets and borders, each difference with its `ppt_edit_table` calls or `ppt_format_text` items. A
  slide holding a table is no longer refused. A paragraph's stated `dist`, `justLow` or `thaiDist` alignment
  and a body's stated `just` or `dist` anchor read as written (they were read as `just` and `t`; `thaiDist` as
  unstated).
