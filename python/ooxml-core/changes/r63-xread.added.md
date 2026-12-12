- `xlsx_read` of a range, whole columns or rows lists, on its first page, the cells past the
  values (the used range) inside the range asked for that hold a note or link asked for
  (`annotated`, at most 100, the rest counted in `cut.annotated`), and with `merges` the
  merged areas there (round 63, R2).
- `describe` gives each sheet's AutoFilter (`autofilter`, `filtered` while it has criteria), a
  table's own (`autofilter: false` for a table without one, `filtered`), and a protected
  sheet's `allow` list in `xlsx_manage_sheets protect`'s words, with `password: true` where it
  has one; never the hash (round 63, R2, R3.4).
- `HostSession::read_cells`: every cell of a workbook target, whole, over `xlsx_read`'s pages,
  one version's (round 63, R3.7).
- Every workbook tool's `details.code` refusal reasons are listed in one place
  (`ooxml_tools_sheets::codes`), checked in debug builds (round 63, R3.10).
