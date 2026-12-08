A workbook's save is held to the structure check (19 codes, as xlsx-agent 0.1 checks them: rows and cells in order,
references, shared strings and their counts, styles, the dimension, tables, defined names, relationships, content
types and the calculation chain). `save_document` refuses a structure issue the workbook did not open with, and its
reply's `validate` lists the issues (`new`, `fixed`, `baseline`); `open_document`'s `baseline_problems` counts those
it opened with.
