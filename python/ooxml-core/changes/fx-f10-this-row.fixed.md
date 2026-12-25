- A formula `xlsx_set_cells` or `xlsx_write_table` writes with a table's own row as a person types
  it (`=[@Qty]*2`) is stored as Excel stores it, `Sales[[#This Row],[Qty]]*2`. The text was stored
  as given before, and Excel showed `#REF!`.
