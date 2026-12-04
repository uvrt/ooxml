- `xlsx_derive` derives from a dataset (`from: "d:by_region"`, with or without `doc`) as xlsx-agent 0.1 did:
  its values before rounding, each value's sources the cells the dataset's came from, merged; its formula caches
  counted; the result going stale with the dataset it came from. `coerce` (`number_as_text`, `date_as_text`)
  reads numbers and dates stored as text, in the workbook's locale, and says which cells it read. A text value
  that came from one cell with bold, italic or struck runs or list lines keeps its Markdown in the dataset, for
  a document that writes it as blocks.
