- `Host` takes `deck_font_dirs` (`(folders, bundle)`): the application's own font folders, which a deck's text is
  measured with (its checks' fit facts, fitted heights, a table's rows), and the pptx2svg-fonts bundle's folder
  (`None` where it is not installed). A deck's SVG pictures' PNG fallbacks are drawn with both, the system's fonts
  after them only without a bundle. The faces are read once per process for each set, each family's measure table
  built when first asked for.
