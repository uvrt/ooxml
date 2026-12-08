- The Rust core serves `ppt_edit_master`'s layout actions (`add_layout`, `duplicate_layout`, `rename_layout`,
  `delete_layout`; tools-slides `slides::edit_master::layouts`) and `ppt_set_theme` (`slides::set_theme`), written as
  0.1 writes them. A master's list of layouts has one home, `ooxml_slides::layout_list`, which an imported layout is
  listed by too; a custom layout is `ooxml_slides::new_parts::layout`, a theme change `ooxml_slides::theme_change`.
