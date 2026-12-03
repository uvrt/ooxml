- Deck text tools on slides with a table or a chart: `ppt_set_text` writes a table cell
  (`256.3/cell1,2`), `ppt_format_text` formats a table (every cell), a row (`/row0`), a column (`/col1`)
  or a cell (a cell's insets and anchor are its margins; a cell always wraps), and `replace_text`
  replaces in table cells. Their checks list `row_slack` (rows stored taller than their text, from the
  measured row heights), `chart_title_font` (a chart title that states no font, with its `edit_chart`
  fix), and `small_text` for table cells (one entry per table) and chart text (one entry per chart,
  each part's smallest size).
