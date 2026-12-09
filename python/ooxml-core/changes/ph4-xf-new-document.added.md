- **`new_document` makes a workbook** (lane ph4-xf, PR3), as xlsx-agent 0.1 made one: blank (the nine parts Excel
  writes for a new workbook, `ooxml_sheets::write::blank`, with the title, author and date asked), or from a template
  blob (a `.xltx` or `.xltm` saved as the workbook it makes, any other workbook as it is). A size is refused (a
  workbook has none), with the call without it as the way out. A title or author given with a template is ignored, as
  0.1 ignored it, with a warning (`xlsx-template-ignores-properties-2026-12-09`). The reply names the workbook's
  sheets.
