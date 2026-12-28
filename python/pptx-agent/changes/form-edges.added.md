- `collisions` (every changing call, `check`, `save_document`'s `unresolved`) now tell text that lies
  across any drawn form, not only a straight line or a connector: `line` for the outline of a shape
  without a fill (curve, polyline, ring, arc, frame), `edge` for a text half on and half off a
  filled shape (a ring segment, a chevron, a circle, a bar), each with `crossing`. Text wholly
  inside a shape, a label with a fill of its own and pale panels are not told.
- One shape through more than 3 texts is one entry, straight lines too: `others` (at most 12; `more`
  counts the rest) in place of `other`, with the longest `crossing`.
- `ppt_add_svg`'s description says how to turn a shape about a point and keep its text level.
