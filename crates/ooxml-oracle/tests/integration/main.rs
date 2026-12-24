//! ooxml-oracle's integration tests as one program: each module is a group of tests. New tests go in
//! a module here, not in a new file in tests/ (each file there is a program of its own, linked
//! again after every change; docs/architecture/README.md, section 12).

mod builtin_formats;
mod chart_goldens;
mod chart_layout;
mod frozen_numbers;
mod frozen_values;
mod grid_values;
mod host_batch_bench;
mod host_batch_tracking;
mod host_goldens;
mod host_min_text_size;
mod host_read_batch;
mod host_read_cells;
mod host_typed_fields;
mod italic_cuts;
mod metafile_cases;
mod named_cuts;
mod number_text;
mod open_sans;
mod pull_parts;
mod scene_goldens;
mod slides_agent;
mod slides_batch_refs;
mod slides_checked;
mod slides_diagrams;
mod slides_effects;
mod slides_faces;
mod slides_follow;
mod slides_from_workbook;
mod slides_host;
mod slides_many;
mod slides_model;
mod slides_paths;
mod slides_placeholder_refs;
mod slides_scales;
mod slides_svg;
mod slides_targets;
mod slides_text;
mod slides_tiles;
mod synthetic_bold;
mod text_dates;
mod word_from_workbook;
mod word_observed;
mod xlsx_edits;
mod xlsx_reads;
