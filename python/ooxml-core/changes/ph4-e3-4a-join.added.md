`xlsx_derive` with `join` runs on the Rust core, as xlsx-agent 0.1.43's did: another table's or dataset's columns
added to each row by key (`on`), every row kept once; keys matched by type and value, a list by any of its items; a
row joined by several rows makes every joined cell a list; clashing names renamed `Status (Issues)`; each joined value
with the cells it came from; then the pipeline, or the joined rows themselves; the result's `joined` says what was
matched. A dataset joined with a table needs `doc`, and the result goes stale with the joined side too.
