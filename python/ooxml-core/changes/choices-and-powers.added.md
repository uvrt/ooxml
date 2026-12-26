- 15 more functions are calculated as Excel does: `CHOOSE`, `IFS`, `SWITCH`, `MAXIFS`, `MINIFS`, `MEDIAN`, `N`, `PI`,
  `POWER`, `EXP`, `LN`, `LOG10`, `CEILING`, `FLOOR` and `PROPER`. A formula with one read `unknown_function` before.
- The last number or text of a column out of order is found as Excel finds it: `LOOKUP(9.99E+307,A:A)`,
  `MATCH("zzz",A:A)`, any value greater than all of its kind. It read `lookup_order` before.
- `EXP`, `LN` and `LOG10` give the double nearest to the exact result, the same on every platform. The last
  bit can differ from Excel's in about 2 of 1,000 arguments; rarely that changes the 15th digit.
