//! Test support (docs/architecture/README.md, section 3: `ooxml-oracle`, the differential
//! harness): what checks the Rust core against the Python packages it replaces.
//!
//! Owns: the adapters the harnesses run the engines through -- the fonts layer as the text
//! engine's [`Glyphs`](ooxml_text::Glyphs) port ([`glyphs::WordGlyphs`]) and a fonts record
//! read as Word's fonts ([`fonts_record`]); the Word model as JSON ([`export`]) and the
//! model's open and reopen benchmark ([`bench`](mod@bench)); the Word layout's benchmark
//! ([`layout_bench`]); the DrawingML model as JSON ([`dml`]: the form the frozen models are
//! in); and the charts' ([`chart`]: `tests/integration/chart_layout.rs` holds them to frozen
//! answers); the Word reads' ([`ids`]: block ids and the id ledger;
//! `python/word_reads_diff.py` compares them with docx-agent's); and the PNG differential's
//! ([`raster`]: `python/raster_record.py`'s calls to resvg-py drawn again by
//! `ooxml-raster`). The differentials against docx2svg's Python layout, text engine, model
//! and painter were retired with it (lane svg-thin).
//!
//! Each format is a feature, all on by default (`slides`, `word`, `sheets`): with one alone, the
//! others' crates are not compiled (README.md, "Building one format"). Which format a module
//! belongs to is said once, in the lists here, in `src/bin/ooxml-oracle/main.rs` and in
//! `tests/integration/main.rs`.
//!
//! Must not: be depended on by a shipped crate.
#![forbid(unsafe_code)]

// The tests reach it with any format, this library with Word's alone: said here, or cargo calls it
// an unused dependency in the other formats' builds.
use ooxml_host as _;

// Every format's.
pub mod chart;
pub mod decisions;
pub mod dml;
pub mod drawing;
pub mod markdown;
pub mod metafile;
pub mod pixels;
pub mod raster;
pub mod scene_data;

cfg_select! {
    feature = "slides" => {
        pub mod slides_attribute;
        mod slides_baselines;
        pub mod slides_diagram_drawing;
        pub mod slides_diagram_geometry;
        pub mod slides_diagrams;
        pub mod slides_faces;
        mod slides_letters;
        pub mod slides_model;
        pub mod slides_svg;
        pub mod slides_text;
    }
    _ => {}
}

// Word's, with the replay of the host goldens: they were recorded on Word documents.
cfg_select! {
    feature = "word" => {
        pub mod bench;
        mod case_values;
        pub mod edits;
        pub mod edits_bench;
        pub mod edits_markdown;
        pub mod edits_styled;
        pub mod export;
        mod export_parts;
        pub mod facts;
        pub mod find_regex;
        pub mod fonts_record;
        pub mod frozen;
        pub mod frozen_numbers;
        pub mod glyphs;
        pub mod host_replay;
        pub mod ids;
        pub mod laid_facts;
        pub mod layout_bench;
        pub mod object_bench;
        mod panics;
        mod part_texts;
        pub mod reads;
        pub mod reads_bench;
        pub mod review_bench;
        pub mod review_tools;
        pub mod structure_tools;
    }
    _ => {}
}

cfg_select! {
    feature = "sheets" => {
        pub mod xlsx_declare;
        pub mod xlsx_edits;
        pub mod xlsx_reads;
        pub mod xlsx_sources;
    }
    _ => {}
}
