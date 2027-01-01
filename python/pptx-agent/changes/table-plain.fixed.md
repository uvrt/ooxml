- **A table without a table style is drawn as PowerPoint draws it**: a thin black grid, no fill, no bold header. It was drawn in the deck's
  default style, and one with a style nobody has without any lines, so a picture and `check` showed another table than people see. Common in
  decks made by other programs. New tables still get the deck's default style. `ppt_set_theme` no longer counts such tables among those that
  follow the default.
- "No Style, Table Grid" has light lines and text on a dark master, as in PowerPoint.
- A table whose style id is empty or no GUID, with which PowerPoint does not open the file, is reported as a problem (`table-style`).
