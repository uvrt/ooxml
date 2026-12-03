- `ppt_format_text` formats one paragraph or one run of a slide's speaker notes (`256/notes/p0`,
  `256/notes/p0/r1`) on the Rust core as 0.1 does. `ppt_set_text` on a paragraph or a run (of a shape, a
  cell or the notes) is refused as 0.1 refuses it, once the address is read with 0.1's words; the message
  names the address and the whole text to write instead of 0.1's Python form (`<Paragraph 256.2/p0 'Plan'>
  holds no text`), and a table's paragraph is refused as a step the table does not know (0.1 failed inside).
