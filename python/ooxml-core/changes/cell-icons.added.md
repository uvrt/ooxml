- `ppt_add_picture` places several pictures in one call, in `items`, and an icon in a table's cell: `target: "$t/cell2,0"` puts it
  in the middle of the row as PowerPoint draws it, or where `anchor` says. Without a `size` it is as large as the row's text, the
  same for all icons of a call. `fill` colours an SVG as it is placed, and `tile` puts a shape behind it; the two are one group, whose
  members `$name_icon` and `$name_tile` reach. A tiled icon on a card is one call too (`box` and `tile`). The definition shows
  `items` alone; the arguments of one picture are taken, and answered, as before.
