- **Text laid out in one cut of a font is no longer drawn in another.** With fonts of your own (`font_dirs`, `OOXML_FONT_DIRS`) that hold a
  family's regular and its Display, Text or Small cut, a slide's picture used whichever file came first for both: text in the wrong cut, too
  narrow or too wide, with odd gaps inside words. Line breaks and `check` were already right. Each cut is now drawn as itself, also where the
  deck writes the name in other capitals.
- A Display cut of your own no longer takes the place of the regular of the same family in the `ooxml-fonts` package.
- Letters stand closer to where they are laid out in a font of your own, or one a deck embeds, whose newer and older kerning tables differ or
  are both there.
