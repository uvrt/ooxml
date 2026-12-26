- 15 more functions are calculated as Excel does: `CHOOSE`, `IFS`, `SWITCH`, `MAXIFS`, `MINIFS`, `MEDIAN`, `N`, `PI`,
  `POWER`, `EXP`, `LN`, `LOG10`, `CEILING`, `FLOOR` and `PROPER`. A formula with one read `unknown_function` before.
- The last number or text of a column out of order is found as Excel finds it: `LOOKUP(9.99E+307,A:A)`,
  `MATCH("zzz",A:A)`, any value greater than all of its kind. It read `lookup_order` before.
- `EXP`, `LN` and `LOG10` are not calculated (`last_digit`) where Excel's last digit is not sure: about one argument of
  25 for `EXP` and `LOG10` and one of 50 for `LN`, and `LOG10` of every number from 0.9 to 1.1 but 1.
