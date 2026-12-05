`xlsx_validate_data` runs on the Rust core, as xlsx-agent 0.1.43's did: a workbook checked against a schema (required
sheets; tables, defined names, detected regions or a region declared for the check; keys never blank and unique
together; per column type, required, unique, min/max, step on the decimals, enum, the column's own drop-down list,
case and pattern), problems by code and address in runs over adjacent cells, never a cell's content; counts always,
formula caches counted, paged with `next_cursor` and `cut`. A bad schema is refused at its path with what is valid
there, or `describe` as the way out. A pattern Python takes but the core cannot match as Python does is refused at
the pattern rather than approximated.
