- `data_join` counts parents by their children in one call (round 64, D2): `right_where`
  filters the right's rows before they join (a left join keeps every left row, matched only
  with the rows that pass), `kind: "anti"` gives the left rows without a match, and
  `group_by` and `measures` group the joined rows as `data_group` does, with paging, caps and
  `id` (each kept group sourced at its joined rows). An anti join's `where` on a right column
  is read as `right_where`, with a note.
- `count_distinct` is a measure of `data_group` and `data_join` (`distinct` read as it).
- `HostSession::with_tools`: the tools the application sends the session's model; a refusal
  names another tool as its way out only where the session offers it
  (`HostSession::offered`, `ooxml_tools::offered::Offered`). A data tool's refusal of a
  dataset named where an export goes names `xlsx_read`/`xlsx_derive` only where they are
  offered; with the data tools alone, its way out is the data call that kept the dataset.
