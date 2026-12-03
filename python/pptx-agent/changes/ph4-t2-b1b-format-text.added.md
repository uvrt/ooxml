- `ppt_format_text` runs on the Rust core for a shape's text on a slide, layout or master -- all of it,
  one paragraph (`/p1`) or one run (`/p1/r0`): bold, italic, underline, strike, size (0 removes the
  sizes set), font, alignment, level, bullets (a `•` hung by the amount PowerPoint gives its size),
  spacing, and the frame's insets, anchor, wrap, autofit and stored font scale. A colour, a hyperlink,
  a table's cells, rows and columns, notes and SmartArt nodes still wait.
