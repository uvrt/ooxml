//! ooxml-tools-word's integration tests as one program: each module is a group of tests. New tests go in
//! a module here, not in a new file in tests/ (each file there is a program of its own, linked
//! again after every change; docs/architecture/README.md, section 12).

mod common;

mod check;
mod check_contrast;
mod check_layout;
mod check_warm;
mod compare;
mod controls;
mod describe;
mod design;
mod document;
mod drawings;
mod edit_reflow;
mod edit_table;
mod fields_bench;
mod follow;
mod held_targets;
mod inspect_pages;
mod keeps;
mod markdown_like;
mod moved_cells;
mod no_head;
mod objects;
mod picture_tint;
mod pictures;
mod reads;
mod relayout_report;
mod replace_keeps;
mod review;
mod structure;
mod style;
mod template_bench;
mod text;
mod text_box_fields;
mod tracked_rows;
mod word_read;
mod word_read_pages;
