- `ppt_add_svg`: one dash on a circle or an ellipse (a progress ring) is an arc with the right start,
  end and direction, after a turn or a flip too; other `stroke-dasharray` patterns keep their own
  lengths, where the nearest preset stood in. `stroke-dashoffset` and `pathLength` are read. A dash 0
  long draws nothing, and the reply names the element.
- `ppt_add_svg`: a gradient on an outline is one, where it became its middle colour.
- `ppt_add_svg`: a radial gradient has its own middle, focus and radius, where it always lay in the
  middle of the shape, and gradients of two colours mix as the SVG's.
- `ppt_add_svg`: a blur (`feGaussianBlur` alone, or `blur()`) on a filled shape is a soft edge on a
  shape as much larger, where it was left out.
- Rendered slides: a gradient's circles and rectangles reach the box its `a:tileRect` states, as
  PowerPoint draws them; and a soft edge as wide as a small shape no longer fades nearly all of it.
