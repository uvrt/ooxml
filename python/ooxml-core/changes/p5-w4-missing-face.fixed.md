- **A face the machine lacks is laid out as Word lays it out**: a run in a face that is neither installed nor
  embedded, and has no substitute named, is now laid out and drawn in Calibri (its open twin Carlito where Calibri is
  absent), or Cambria (Caladea) where the document's font table calls the face roman or does not list it, as measured
  in Word -- whatever the document's default face, theme or styles say. A face the font table gives an installed
  `w:altName` is drawn in that face. Before, such a face was laid out in Liberation Sans or Liberation Serif, so
  documents in an absent script or display face broke lines and pages differently from Word. The coverage report names
  these substitutions `word_default` and `alt_name`. Measured in Word for Mac; Windows Word is not yet probed.
- **Symbol bullets are drawn without the Symbol face**: a list bullet (or any text) in Symbol, Wingdings or another
  symbol face the machine has no copy of is now drawn as the Unicode character it stands for (the U+F0B7 bullet as
  •), in the body and in table cells alike. Before, nothing was drawn where the face was missing, and a wrong glyph
  where an installed copy lacked the code.
