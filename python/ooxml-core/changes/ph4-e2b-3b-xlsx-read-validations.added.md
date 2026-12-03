- `xlsx_read` with `validations` gives, on its first page, the data-validation rules over the whole target (a
  range as asked, before it is clipped to the used range) as xlsx-agent 0.1 did, in place of refusing as not
  supported: each rule's sheet, origin (`standard` or `x14`), type, operator, `allow_blank` and cells, and for a
  list where its values come from (`inline`, `range`, `name`, `table`, `indirect`, `offset`, `formula`,
  `external`), whether that resolves without evaluating anything, and how many values it allows; its formulas
  with `formulas`; at most `limit` rules, the rest counted in `more_validations`.
