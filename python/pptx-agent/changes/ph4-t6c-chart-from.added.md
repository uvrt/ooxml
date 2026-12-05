- `edit_chart` `from` on a deck and in a Word document, built once in the chart engine: `add`, `set_values` and
  `add_series` take a dataset's (`d:`) or an open workbook's table's (`t:`) rows, saved values only (a workbook
  Excel would recalculate is refused), date categories written as dates; the chart and its frame keep a record of
  where each series came from, which `read` gives as `from`. A `set_values` that changes nothing makes no new
  version. A deck's table or chart `from` naming one value is refused as rows, in the workbook's words, as 0.1
  refused it.
