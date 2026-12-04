- `xlsx_record_values` keeps values judged from a column's text, one per row by key, as dataset `d:<id>`, as
  xlsx-agent 0.1 did: each value traced to the cell judged, the rows with text and no value listed with the call
  that reads them, keys matched among the rows with text (a key two such rows hold refused alone), every problem
  refused at once with the rows whose key is loosely equal, `type: "number"`, and `add` to extend a recorded
  dataset.
- Keys match loosely by one rule for every tool (Word's table sync and a workbook's recorded values), its letters
  case folded as Python's `str.casefold` folds them (`ſ`, `µ`, `ς`, `ẞ`), where Word's table sync folded them as
  lower case alone.
