- Text in a font whose name carries its weight, such as Open Sans Light or Semibold, is laid out,
  checked and drawn in the same face.
  - Before, `check` measured it in one face and `render` drew another: a line that fitted could be
    drawn too wide, with no fact about it.
  - A weight's file in `font_dirs` is found by its own name, in either spelling (`Semibold`,
    `SemiBold`), as is a weight of a variable font. It is drawn in that weight, and in the live
    view too. Bold on a semibold with no bold of its own stays semibold, as in PowerPoint.
  - A weight that is nowhere is drawn in the family's regular. A family that is nowhere is now
    drawn in the face it is measured in (Carlito, for Calibri), not in Arial's.
  - "Open Sans Bold" given as a font name is drawn regular, unless a file in `font_dirs` carries
    that name. Use Open Sans with bold.
- `render` and `check` say in one line which fonts are not on the server and what stands in for
  each: "face 'Lato Medium' is not on this server: measured and drawn as Lato". `render` gave a
  line per font, and `check` said nothing.
- Raleway and Noto Sans JP Regular are measured at their regular weight. They were measured as Thin,
  so lines came out up to 6 % too short.
- Where `font_dirs` holds another copy of a font the font package has, the package's copy is
  drawn, as it is measured.
- `off_slide` also names a shape whose text runs past the slide's edge while its box is inside, with
  `text: true`: a title that does not wrap, or a body whose last lines fall below the slide. The
  text is what to shorten or shrink; moving the box does not help. Vertical text and text in
  columns are still judged by their box.
