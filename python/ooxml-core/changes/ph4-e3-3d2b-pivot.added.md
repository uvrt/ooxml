`xlsx_derive` with `pivot` and `pivot_values` runs on the Rust core, as xlsx-agent 0.1.43's did: each value of the
pivot column a column per measure (`North`, `North sum Amount`), in the order met or as listed; names that clash get
the type (`1 (text)`), the blank cells' `(blank)` never; rows of a value not listed left out (`not_listed`) and named
in `pivot_unlisted`; from a table, name, region or dataset.
