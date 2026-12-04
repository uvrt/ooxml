- A workbook profile's mean of a column holding only negative zeros is `0.0`, as xlsx-agent 0.1 gives it, not
  `-0.0`: sums are read as CPython's `math.fsum` reads its partials, which keeps no zero. The exact sums, rationals
  and `round` that `xlsx_derive` will use are in place (E3-3a).
