- A number placed from a source without a format is written as people read it: with the digits it was written with, in plain
  decimals (0.00001, not 1e-05), and a calculated one shorter (0.333333333, not 0.333333333333333; 123456789012, not
  123456789012.345). An exponent is written only from 1E+15 and under 0.000000001. This holds for table cells, chart categories
  and references; a calculated value of a percent column has at most two decimals (33.33%), and a very small one two
  significant digits (0.0033%).
- A number that is not finite is refused as a table cell, a chart category or a reference, and the message says so.
- A reference with a number format rounds as Excel does: 0.285 * 100 through `0` is 29, not 28.
- `edit_chart` finds the rows of categories that were made from logical values (TRUE) or fractions (1/3), which it refused.
- `word_edit_table` `sync` leaves a number written the earlier way as it is: only a changed value is a change.
