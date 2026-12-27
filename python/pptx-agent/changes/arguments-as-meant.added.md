- `ppt_add_shape`, `ppt_add_picture` and `ppt_add_table` take `alt_text`, so it needs no second call.
- `ppt_add_table` takes `rows` and `columns` from `data` when they are left out.
- `ppt_add_connector` takes a group as an end: the line is glued to the member that faces the other end and
  follows it when the group moves. `data.joined` names that member, or says that the end is a free point at the
  group's edge, where no member can be joined.
- A row named by a key that differs from the record's by leading zeros or a letter prefix alone (`7` for `007`,
  `12` for `R-12`) is found, in `{{...}}` and in `from`, where exactly one record matches; a warning names the key
  asked for and the key used, and the slide keeps the key used. Several matches are refused with their keys or rows.
