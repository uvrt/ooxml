- **A look gives an icon its colour, size and tile.** With the look `fill accent2; corner 4; icon bg1 20 tile 30` an SVG that `ppt_add_picture`
  adds with `look` is 20 points in `bg1` on a tile of 30 points, also in a table's cell; a photo has the look's line, corner and shadow. An SVG
  `<image>` in a group with a look in `ppt_add_svg` takes the icon's colour and size. A look changed later changes them all, images too.
