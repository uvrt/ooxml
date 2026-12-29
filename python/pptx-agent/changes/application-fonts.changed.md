- **Your own fonts now go first.** A font in a folder you name (`font_dirs`, else `OOXML_FONT_DIRS`) is used before the same font in the
  `ooxml-fonts` package, for line breaks and for pictures. Until now the two could disagree: with a Raleway of your own a line was
  measured 284 pt wide and drawn 371 pt wide. It goes by face: with only the regular in your folder, the bold is still the package's. Your
  own Calibri or Aptos is measured from your file too. Nothing changes where you name no folder, or where your files are the same versions.
- Chart text is now measured with the fonts in your folders. It was drawn in them, but measured without them, so labels, legends and titles of
  charts can move for those who supply fonts.
- Of two copies of a font in your folders, the same one is now measured and drawn.
