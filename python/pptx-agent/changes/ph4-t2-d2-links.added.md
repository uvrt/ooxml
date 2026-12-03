- `ppt_set_text` (a run's `hyperlink`) and `ppt_format_text` (`hyperlink`; empty takes it off) write click
  hyperlinks on the Rust core as 0.1 writes them: an external hyperlink relationship from the part that holds
  the text, one to the same address reused, one no run uses any more let go. A link in the speaker notes is
  related to the notes page (0.1 related it to the slide, leaving the notes' link pointing nowhere).
