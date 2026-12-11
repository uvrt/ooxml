- Workbook notes, properties and PivotTable refresh (round 61): `xlsx_set_cells` writes, replaces and removes a
  cell's note (`comment: {text, author}`, text `""` removing it) with or without a value, in one step, as Excel
  writes a note (comments part, VML shape, `legacyDrawing`); `set_properties` serves workbooks: title, author,
  subject, custom properties typed text, number, bool or date (`custom`, a property with no value removed) and
  `refresh_pivots` (all PivotTables or `pivots` by name) marking their caches to refresh when Excel opens the file
  (Excel for Windows; Excel for Mac keeps the flag but does not refresh); `describe` of a workbook gives its
  properties as a deck's does. Decks and workbooks now share one core-and-custom properties writer.
