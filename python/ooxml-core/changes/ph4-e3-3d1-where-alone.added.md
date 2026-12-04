`xlsx_derive` with `where` alone (no `group_by`, `measures`, `bins` or pivot) runs on the Rust core, as xlsx-agent
0.1.43's did: the rows that pass, every column, in the table's order (`sort` and `top` apply; `round` is refused),
each value with its own cell as its source (by key where the table's keys are unique), kept as a dataset; from a
table, name, region or dataset.
