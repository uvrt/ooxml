- `ppt_add_svg` lists every shape it made in `data.made`, one short row each: its `$ref` or the start of its
  text, its id, what it is, its box, and its text's size, weight and lines. Until now most shapes came back as
  a bare id, so the slide was read again after each drawing. At most 60 rows; `made_left_out` counts the rest.
- `ppt_add_svg` no longer gives `data.wrapped`. For a text that wraps, `lines` is in the last column of its row
  in `data.made` (`"14, 2 lines"`), `box` is the row's box, and `fits: false` is `does not fit` in that column;
  `fits: true` is no longer said: a row without `does not fit` fits. A text moved into its shape is told in that
  shape's row, with the shape's box and not its own.
