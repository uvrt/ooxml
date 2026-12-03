- `ppt_set_text` (a run's `color`) and `ppt_format_text` (`color`, on a shape, paragraph, run or the notes)
  write text colours on the Rust core, as 0.1 writes them: a solid fill in the run's properties, a theme
  colour kept a theme colour. A colour that is not one is `invalid_arguments`.
