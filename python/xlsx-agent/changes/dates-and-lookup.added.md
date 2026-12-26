- 12 more functions are calculated as Excel does: `LOOKUP`, `WEEKNUM`, `ISOWEEKNUM`, `DATEDIF`, `NETWORKDAYS`, `WORKDAY`,
  `YEARFRAC`, `DATEVALUE`, `HOUR`, `MINUTE`, `SECOND` and `TIME`. A formula with one read `unknown_function` before.
- `DATEDIF` has Excel's faults too: `"md"` may be negative (31 January to 1 March gives -2), and `"yd"` may be a day off.
- `DATEVALUE` reads `2026-01-31` and `2026/01/31`, with a time or without, which are the same in every region; a date
  whose order of day and month is the region's is `text_number`.
