- A cell blanked or written over no longer leaves its old text in `xl/sharedStrings.xml` of the saved
  workbook: the shared strings no cell uses are dropped on save, as Excel drops them, and the cells' indices
  renumbered in every sheet (once cell writes are served by the Rust core).
