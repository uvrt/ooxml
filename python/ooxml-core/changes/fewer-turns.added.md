- A deck's tools read a placeholder on its slide where they take a shape's address: `s:257/title`,
  `s:257/2` (idx) or by name, and `s:257.2` for the shape; so a batch writes `$page/title` of a
  slide it makes.
- `xlsx_derive` with `sort` or `top` alone gives the rows; without them it stays a count.
