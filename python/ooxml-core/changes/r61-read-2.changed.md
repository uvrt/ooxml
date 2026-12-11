- A page of `xlsx_read`, `xlsx_query` or a dataset read ends at a row's end: a row that does not fit after others
  starts the next page whole. Only a row alone wider than a page is split between its cells, and says so
  (`cut.cells`).
- `describe`'s `more_columns` is always `{"count": n, "names": [...]}`: every name, or the first five when the
  catalogue is tight. It was a list of names at some sizes and a number at others.
