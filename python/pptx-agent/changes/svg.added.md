- `ppt_add_svg` makes a drawing written as SVG into the slide's own editable shapes, in one call
  and one undo step: rectangles, ellipses, lines, freeforms, groups and text, with gradients,
  dashes, arrowheads and drop shadows. Text centred over a shape goes into it, a hex that is a
  theme colour becomes that colour, and each id is a `$ref` for later calls and ops. The reply
  lists what was not made. `ppt_add_picture` still places an SVG as a picture.
