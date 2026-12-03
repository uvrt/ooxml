- A workbook opens with the application's declared tables (`format(tables=...)`, a session's `declare`): every
  declaration is checked against the workbook as xlsx-agent 0.1 checks it, with its refusals (code, path, words
  and options), and whole sheets are withheld from the model (`{"sheets": ..., "hidden": true}`). An Excel table
  a declared table covers is refused as a source toward it, and tables on withheld sheets are left out. A
  declared table is served as a source in the next release; until then, and until terms are redacted and
  columns cleaned, a workbook whose declarations redact terms or clean a column is refused at open by name.
