- `ppt_add_svg` places the children of a `g` (or of the `svg`) with `display:flex` or `display:grid`: it measures their texts, so
  a heading stands under a text of two lines or of three, and cards in a row are as tall as the tallest. `gap`, `padding`,
  `flex:1`, `align-items`, `justify-content`, `margin` and `grid-template-columns` are read as CSS has them; `background`,
  `border` and `border-radius` make the panel behind them. The new `overflow` in the reply names a group with less room than
  it needs. A drawing without such a group is made as before.
