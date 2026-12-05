`xlsx_derive` with `fill` and `split` runs on the Rust core, as xlsx-agent 0.1.43's did. `fill` gives a column's blank
cells the same row's value of another column (after a join, a joined one too), in order, never overwriting; `coerce`
takes numbers or dates, text stored as one included; each filled value keeps the cells it came from and is marked
`filled` with its column; the result's `filled` counts the cells filled and those left blank, by reason. `split` makes
a column's text one row per part, cut at line breaks or at `by` (a list's items as they are), each part trimmed, the
row's other cells repeated; the result's `split` says how many rows came from how many. Both come after a join and
before the pipeline, or give the rows themselves.
