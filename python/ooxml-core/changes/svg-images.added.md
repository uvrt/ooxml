- `ppt_add_svg` makes pictures: `<image href="asset:key" width="24" height="24" fill="var(--accent1)"/>` is an icon of your
  catalogue, `href="b1"` an image blob. It takes its place in rows, columns and grids like a text or a shape, so a card with
  an icon and a text is one call and one group. An SVG takes the `fill`'s colour; `preserveAspectRatio`, `opacity`, turned
  and mirrored groups and `border-radius` are PowerPoint's own crop, transparency, turn and corners. A name that is not there
  refuses the call with the nearest there are; a web address, a file and `data:` are told and the rest is made.
  `object-fit:cover` and HTML's `<img src>` are read as well.
- In `ppt_add_svg`'s reply `edges` judges a text over a photo by the photo's edge.
