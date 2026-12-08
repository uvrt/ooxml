- `Host` takes `deck_font_dirs` (a list of folders): the application's own font folders, which a deck's text is
  measured with (its checks' fit facts, fitted heights, a table's rows). A deck's SVG pictures' PNG fallbacks are
  drawn with them and then the font bundle (ooxml-fonts), the system's fonts after them only without a bundle.
  The faces are read once per process for each set, each family's measure table built when first asked for.
