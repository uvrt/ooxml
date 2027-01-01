- A drawing (`ppt_add_svg`) places tables, charts, pictures and other shapes the slide has already: `<use href="$gaps"/>` in a `g` with
  `display:flex` or `grid`, also for a table added earlier in the same batch. The shape itself is moved and sized; a table is as tall as its
  text at its new width, and what stands below it moves down. Outside such a `g` the `use` takes `x`, `y` and `width`.
- `ppt_add_table` works without a `box`: the table is put in the slide's content area, the empty placeholders there are deleted, and the
  reply says where it is.
- `overflow` names the `largest` part of a group that is too small, and of a table its tallest row.
