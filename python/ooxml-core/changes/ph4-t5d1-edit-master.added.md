- The Rust core serves `ppt_edit_master`'s `set_prompt`, `set_footer` and `add_placeholder` (tools-slides
  `slides::edit_master`), written as 0.1 writes them; new layout placeholders come from one shared placeholder function,
  `ooxml_slides::new_shapes::placeholder`, which the draft's placeholders now use too. The layout actions are refused
  as not supported yet.
