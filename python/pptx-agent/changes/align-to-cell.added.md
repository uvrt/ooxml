- `ppt_arrange` `align` takes a table's cell or row as `to`: `$t/cell2,0` puts a shape in the middle of the cell, `$t/row2` each of several
  in the middle of the row in its own column, or on the `edge` given. The shape is tied to its cell from then on, as an icon
  placed by `ppt_add_picture` is: it moves along with the row and goes with it. The reply names the `cells`, and what is
  `not_tied` (a table, a connector, a placeholder, a member of a group); a warning names shapes the call put on each other in one
  cell. `to` is a string now.
- `check`'s `fix` for an icon off its row is that call where it puts the icon right, so one call repairs it and ties it.
- `ppt_read_slides` `geometry` says of a tied icon which `cell` it is in.
- Icons stay tied when they are duplicated in one call with their table as separate targets, and `ppt_follow_sample` ties the icons it
  brings to a copy to the copy's own table and puts them in their rows there.
