- `xlsx_derive` derives from a workbook's table, name or region as xlsx-agent 0.1 did, in place of refusing
  as not supported: the rows that meet `where`, grouped by `group_by`, with `count`, `distinct`, `sum`,
  `mean`, `median`, `min`, `max`, `first`, `last` and `share` computed exactly from the cells' stored values
  and rounded once, sorted, cut to `top`, rounded half away from zero for the reported rows; every value with
  its source cells, by key where the table has one; what was left out, excluded, not compared, loosened,
  cleaned, hidden and read from formula caches; the result kept as dataset `d:<id>`, paged as `xlsx_read`
  pages a dataset. A dataset as `from` and `coerce` (next), `where` alone, `bins`, `pivot`, `pivot_values`,
  `join`, `fill` and `split` are refused as not supported for now.
