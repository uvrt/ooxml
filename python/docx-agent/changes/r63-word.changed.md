- A Word table `from` a workbook region places formula values Excel may recalculate (a workbook
  the tools wrote and saved, among others) instead of refusing them with `stale_saved_values`.
  The reply warns once, counting the cells by state as `xlsx_read` marks them and naming the
  first 10; a formula with no saved value is placed blank and named `absent` (round 63, R1).
