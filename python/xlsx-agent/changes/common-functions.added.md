- 26 more functions are calculated as Excel does: `XLOOKUP`, `SUBTOTAL`, `TEXT`, `VALUE`, `LEFT`, `RIGHT`, `MID`, `LEN`,
  `TRIM`, `UPPER`, `LOWER`, `FIND`, `SEARCH`, `SUBSTITUTE`, `REPLACE`, `REPT`, `EXACT`, `CONCATENATE`, `CONCAT`,
  `TEXTJOIN`, `RANK`, `SMALL`, `LARGE`, `WEEKDAY`, `SQRT` and `SIGN`. A formula with one read `unknown_function` before.
- `SUBTOTAL` leaves out the rows a filter hides, and from 101 on those hidden by hand too; a filter set in the session
  changes it at once. Over a range with a cell hidden from the model it is `withheld`, as any other formula.
- `TEXT` is calculated for a session whose locale is English with `.` and `,` (`application_locale` otherwise: another
  language's Excel reads other letters in a code), and for the format codes measured (`text_format` otherwise).
