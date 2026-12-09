- **`ppt_compare_slides` on the Rust host** (pptx-agent 0.1.27's, byte-equal on 0.1's own compare tests and
  made-up decks): a run of like slides compared shape by shape -- box, text size per level, colour, face, text
  layout (alignment, spacing, bullets, anchor, insets, autofit, direction), fill and outline -- against the
  majority or a reference slide in this deck or another, near-misses and layout differences with their
  `ppt_set_shape` / `ppt_format_text` fixes, paged by shape. A slide holding a table is refused as not
  supported until tables are compared inside (T7c).
