- A float is written as Python's `repr` writes it where two shortest digit strings are equally near it: the even one
  (`860439047531113.2`, not `860439047531113.3`). Rust's own formatting broke those ties upward; about 1 double in
  1,400 of a broad sweep was written otherwise than CPython writes it, in messages, Markdown and `round`'s digits.
