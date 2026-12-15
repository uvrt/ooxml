- **Slide text in a face the render lacks** (decision glyph-positions-absent-faces-2026-12-15): text in a face that is
  neither embedded nor metric-compatible with a bundled face, but whose PowerPoint widths are measured (Aptos,
  Trebuchet MS, Gill Sans MT, Tahoma, Verdana, ...), is drawn with each glyph where PowerPoint puts it, instead of at
  the stand-in face's own advances. Lines no longer end short or, when justified, run past their box. The SVG gives
  such a span one `x` for each character, about 8 bytes a character. Underlined or struck-through text, a face that
  only a stand-in's table measures (such as Open Sans), Word's pages and the agent view are unchanged.
