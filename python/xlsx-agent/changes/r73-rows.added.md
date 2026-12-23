`open_xlsx(...).markdown(repeated_rows="once")`, and `write_markdown` with it: a run of
identical rows (formulas or default values filled down past a register's last entry) is written
as its first row and one row that says which of the sheet's rows it stands for:
`| (rows 303–10301: the same as row 302) |  |  |`. It takes at least 3 repeats, in rows whose
numbers follow each other. The default, `"all"`, writes the text as before. `counters()` has
`rows_repeated`, the rows the notes stand for. [docs/convert.md](docs/convert.md) has the rules.
