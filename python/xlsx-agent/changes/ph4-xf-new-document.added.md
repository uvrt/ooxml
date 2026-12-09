`xlsx_agent.tools.NEW_DOCUMENT`: `new_document` makes a workbook, served by the Rust core as xlsx-agent 0.1 made one: blank
(the parts Excel writes for a new workbook, with the title and author given), or from a template blob (a `.xltx` or
`.xltm` saved as the workbook it makes, any other workbook as it is). A title or author given with a template is
ignored, as 0.1 ignored it, and now said in a warning. An application that offers new workbooks adds it:
`Toolbox([*TOOLS, NEW_DOCUMENT], ...)`.
