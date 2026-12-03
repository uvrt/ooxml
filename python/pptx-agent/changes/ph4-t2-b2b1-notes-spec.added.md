- Deck text tools in the speaker notes and with a text spec: `ppt_set_text` writes a slide's notes
  (`256/notes`; a slide without notes gets its notes page, and the deck its notes master and theme, as
  0.1 makes them) and takes `paragraphs` (runs with bold, italic, underline, size and font; each
  paragraph's alignment, level, spacing and bullet) and `frame`; `ppt_format_text` formats the notes
  (`256/notes`) and `replace_text` replaces in them. A run's colour or hyperlink is still refused as
  not supported yet.
