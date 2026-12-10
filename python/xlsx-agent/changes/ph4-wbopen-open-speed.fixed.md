- Opening a workbook with a large calculation chain is fast again: the structure baseline taken at the open no
  longer reads `xl/calcChain.xml`, and a save reads the chain once per workbook rather than at every save
  (again only when an edit wrote it). The check's answers are unchanged; a workbook whose calculation chain is
  not well-formed XML now opens, and a save that checks a changed sheet refuses it as `unreadable_part`.
