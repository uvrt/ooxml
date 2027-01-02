//! ooxml-oracle's integration tests as one program: each module is a group of tests. New tests go in
//! a module here, among those of its format, not in a new file in tests/ (each file there is a
//! program of its own, linked again after every change; docs/architecture/README.md, section 12).

// Every format's.
mod chart_layout;
mod italic_cuts;
mod metafile_cases;
mod named_cuts;
mod number_text;
mod open_sans;
mod pull_parts;
mod synthetic_bold;

cfg_select! {
    feature = "slides" => {
        mod anchor_insets;
        mod chart_goldens;
        mod scene_goldens;
        mod slides_add_svg;
        mod slides_add_svg_text;
        mod slides_agent;
        mod slides_align_to_cell;
        mod slides_as_written;
        mod slides_baselines;
        mod slides_batch_refs;
        mod slides_batch_replies;
        mod slides_breaks;
        mod slides_bullets;
        mod slides_broken_word;
        mod slides_caps;
        mod slides_cell_icons;
        mod slides_centred;
        mod slides_chart_labels;
        mod slides_chart_lines;
        mod slides_chart_pairs;
        mod slides_chart_scale;
        mod slides_chart_titles;
        mod slides_checked;
        mod slides_contrast_charts;
        mod slides_contrast_told;
        mod slides_diagrams;
        mod slides_drawn_text;
        mod slides_draft_references;
        mod slides_effects;
        mod slides_dates;
        mod slides_eighths;
        mod slides_line_count;
        mod slides_look_readable;
        mod slides_face_lines;
        mod slides_fallback_symbols;
        mod slides_faces;
        mod slides_field_face;
        mod slides_follow;
        mod slides_follow_boxes;
        mod slides_follow_found;
        mod slides_follow_revision;
        mod slides_follow_text;
        mod slides_foreign_refs;
        mod slides_form_edges;
        mod slides_host;
        mod slides_icons_follow;
        mod slides_lying_dots;
        mod slides_many;
        mod slides_model;
        mod slides_new_looks;
        mod slides_old_texts;
        mod slides_paths;
        mod slides_placeholder_refs;
        mod slides_references;
        mod slides_repeated_gaps;
        mod slides_room;
        mod slides_row_heights;
        mod slides_run_edges;
        mod slides_same;
        mod slides_scales;
        mod slides_shared_offsets;
        mod slides_spacing;
        mod slides_superscript;
        mod slides_svg;
        mod slides_svg_groups;
        mod slides_svg_listing;
        mod slides_svg_objects;
        mod slides_svg_once;
        mod slides_svg_pictures;
        mod slides_table_columns;
        mod slides_table_end;
        mod slides_table_lines;
        mod slides_table_places;
mod slides_table_plain;
        mod slides_targets;
        mod slides_over_cells;
        mod slides_template_text;
        mod slides_text;
        mod slides_table_styles;
        mod slides_tiles;
        mod slides_tiles_look;
        mod slides_word_runs;
    }
    _ => {}
}

cfg_select! {
    feature = "word" => {
        mod frozen_numbers;
        mod grid_values;
        mod host_batch_bench;
        mod host_batch_tracking;
        mod host_goldens;
        mod host_min_text_size;
        mod word_observed;
    }
    _ => {}
}

cfg_select! {
    feature = "sheets" => {
        mod builtin_formats;
        mod host_read_cells;
        mod text_dates;
        mod xlsx_edits;
        mod xlsx_reads;
    }
    _ => {}
}

// What takes something from one format to another needs each of them.
#[cfg(all(feature = "slides", feature = "sheets"))]
mod arguments_as_meant;
#[cfg(all(feature = "slides", feature = "word"))]
mod frozen_values;
#[cfg(all(feature = "slides", feature = "word"))]
mod host_read_batch;
#[cfg(all(feature = "slides", feature = "word", feature = "sheets"))]
mod host_typed_fields;
#[cfg(all(feature = "slides", feature = "sheets"))]
mod slides_from_workbook;
#[cfg(all(feature = "word", feature = "sheets"))]
mod word_from_workbook;
