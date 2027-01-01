- **A drawing and tiles take the deck's named looks.** In `ppt_add_svg` `look="card"` on a shape, a text or a `g` gives it that look under what the
  element says itself: a `g` with `display:flex` becomes a card in it, and its texts have the look's size, weight and colour, which their heights
  count. `ppt_tiles` has `look` for its new shapes. A look changed later with `ppt_set_theme` changes them all.
