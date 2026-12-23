- `ppt_set_shape` and `ppt_format_text` take `targets`: one change for several shapes, in place of
  an item per shape. `name`, and `x` with `y`, stay one shape's. A list in one string
  (`"256.4,256.5"`) is read as the list, with a note.
- `ppt_arrange` `duplicate` takes `count`: that many copies of each target, each offset from the
  one before, at most 200 a call. `move` shifts its targets by `dx`, `dy`: a group once, with
  its members, and what is glued follows.
- A reply says what did not change: `unchanged` lists the shapes and properties that already had
  the value given. `changed` no longer names a shape left as it was.
