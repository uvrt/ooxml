- A declared table is a source: a deck's or document's `from: "t:<name>"` (and a reference to one
  of its values) reads it as xlsx-agent 0.1 did, over several sheets, its hidden columns left out,
  a field derived from another reading that column's cells, a key-value table by its fields. A
  value its column's `clean` rules changed is placed cleaned (a list as its items, one per line),
  and the tool's result says so after its own warnings (`CleanedWarning: t:<name>: N values were
  cleaned ...`, and one for an extract whose label was found without a value). A workbook whose
  declarations clean a column now opens.
