- `render` with `sheet` tiles a deck's slides into one image again, each tile labelled `3 · s:258`. Without a width,
  the tiles are as wide as the slides' smallest text needs (the width rule, the least over the slides); a width over
  the slide's ceiling is narrowed and `sheet.shrunk` says so.
- Every deck render carries the check's facts of the slides it drew (fit, collisions, nearly aligned shapes, new
  validation problems, text below 4.5:1 contrast) in `data.check`, and its summary ends `check: no issues` only when
  the check found none.
