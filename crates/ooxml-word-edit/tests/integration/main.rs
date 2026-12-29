//! ooxml-word-edit's integration tests as one program: each module is a group of tests. New tests go in
//! a module here, not in a new file in tests/ (each file there is a program of its own, linked
//! again after every change; docs/architecture/README.md, section 12).

mod common;

mod body_lines_reads;
mod chart_target;
mod control_delete;
mod copied_files;
mod copy_writers;
mod cross_references;
mod delta_differential;
mod files_brought;
mod first_find;
mod foreign;
mod history;
mod identity;
mod interleave;
mod kept_facts;
mod kept_lost;
mod kept_numbering;
mod kept_reads;
mod large_spans;
mod list_levels;
mod neighbour_reads;
mod notes_copied;
mod notes_placed;
mod object_bench;
mod object_writers;
mod opened_problems;
mod review_controls;
mod review_reads;
mod review_writers;
mod saving;
mod sections_split;
mod stamp_on_open;
mod stamped;
mod stand_ins;
mod structure_bench;
mod structure_reads;
mod structure_writers;
mod style_bench;
mod style_writers;
mod styled;
mod textbox_sync;
mod touched_sections;
mod truncated_work;
mod undo_cost;
mod validation;
mod window_order;
mod writers;
