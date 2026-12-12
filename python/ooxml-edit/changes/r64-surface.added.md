- `ooxml_edit.tools.data.PROMPT`: the data tools' system-prompt fragment. It covers registered
  names and zip members, tables and child tables, readings, `text_because` and `blank_values`,
  opening again with `read` or `delimiter`, `data_join`'s `right_where`, `anti`, `group_by` and
  measures, paging and keeping with `id`. `Toolbox.system_prompt` adds it
  wherever a data tool is offered (round 64, F1).
- `ooxml_edit.tools.data.LOCALES` (`DataLocale(tag, decimal, group, date_order)` each) and
  `LANGUAGES`: the locale tags the data tools know by their tag alone, taken from the Rust
  table (round 64, F2).
