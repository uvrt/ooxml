- A row named by a key that differs from the record's by leading zeros or a letter prefix alone (`7` for `007`,
  `12` for `R-12`) is found, in `{{...}}` and in `from`, where exactly one record matches; a warning names the key
  asked for and the key used, and the document keeps the key used. Several matches are refused with their keys or
  rows. A table's `sync` still matches keys as its `match` and `loose` say.
