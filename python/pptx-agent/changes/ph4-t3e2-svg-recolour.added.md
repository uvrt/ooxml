- `ppt_set_shape` recolours an SVG picture on the Rust core, as PowerPoint's Graphics Fill and Graphics Outline
  do: `fill` and `line` `color`/`width` rewrite the SVG's own colours (a theme colour with PowerPoint's class, a
  transparency from `alpha`, an outline weight in the SVG's units at the picture's size) and its PNG fallback is
  drawn again at the picture's size and 300 dpi, as 0.1 recoloured it. `none`, `inherit`, a dash or arrowheads
  still set the picture's own fill and border.
