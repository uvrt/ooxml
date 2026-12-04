- A workbook written cell by cell by the Rust workbook writer (a chart's embedded workbook too) now saves its
  shared strings as Excel saves them: the items no cell uses any more are dropped, the others kept as they are
  (rich text and phonetic runs with them) in their order, every sheet's indices renumbered, written or not, and
  `count` and `uniqueCount` brought up to date. Before, a text blanked or written over stayed in
  `xl/sharedStrings.xml`. A workbook nothing was written to still saves as the bytes it was opened from. The
  items are only recounted where a cell could be misread (a macro sheet, shared-workbook revisions, a strict or
  non-UTF-8 worksheet).
