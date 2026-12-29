//! `ooxml-oracle <command> [args...]`: the oracle's programs as one binary. Each command keeps
//! the flags and output it had as its own binary (`word-edits`, `xlsx-reads`, ...); its module
//! names what it does. `ooxml-oracle` alone lists the commands.

use std::process::ExitCode;

// Every format's.
mod chart_model;
mod drawing_svg;
mod drawingml_model;
mod markdown_tokens;
mod metafile_bench;
mod metafile_diff;
mod raster_diff;

/// A command's entry: its arguments after the command's name, and its exit code.
enum Entry {
    Coded(fn(Vec<String>) -> ExitCode),
    /// A command that exits by itself on failure.
    Plain(fn(Vec<String>)),
}

/// Commands, each by the name it is called by.
type Commands = &'static [(&'static str, Entry)];

const SHARED: Commands = &[
    ("chart-model", Entry::Coded(chart_model::main)),
    ("drawing-svg", Entry::Coded(drawing_svg::main)),
    ("drawingml-model", Entry::Coded(drawingml_model::main)),
    ("markdown-tokens", Entry::Coded(markdown_tokens::main)),
    ("metafile-bench", Entry::Plain(metafile_bench::main)),
    ("metafile-diff", Entry::Plain(metafile_diff::main)),
    ("raster-diff", Entry::Plain(raster_diff::main)),
];

cfg_select! {
    feature = "slides" => {
        mod diagram_drawing;
        mod diagram_geometry;
        mod diagram_trees;
        mod faces_diff;
        mod slides_attribute;
        mod slides_model_diff;
        mod slides_render_bench;
        mod slides_resolve_bench;
        mod slides_svg_diff;
        mod slides_text_diff;

        const SLIDES: Commands = &[
            ("diagram-drawing", Entry::Coded(diagram_drawing::main)),
            ("diagram-geometry", Entry::Coded(diagram_geometry::main)),
            ("diagram-trees", Entry::Coded(diagram_trees::main)),
            ("faces-diff", Entry::Plain(faces_diff::main)),
            ("slides-attribute", Entry::Plain(slides_attribute::main)),
            ("slides-model-diff", Entry::Plain(slides_model_diff::main)),
            ("slides-render-bench", Entry::Plain(slides_render_bench::main)),
            ("slides-resolve-bench", Entry::Plain(slides_resolve_bench::main)),
            ("slides-svg-diff", Entry::Plain(slides_svg_diff::main)),
            ("slides-text-diff", Entry::Plain(slides_text_diff::main)),
        ];
    }
    _ => { const SLIDES: Commands = &[]; }
}

cfg_select! {
    feature = "word" => {
        mod layout_bench;
        mod paint_bench;
        mod word_bench;
        mod word_edits;
        mod word_edits_bench;
        mod word_ids;
        mod word_objects_bench;
        mod word_reads;
        mod word_reads_bench;
        mod word_review_bench;

        const WORD: Commands = &[
            ("layout-bench", Entry::Plain(layout_bench::main)),
            ("paint-bench", Entry::Plain(paint_bench::main)),
            ("word-bench", Entry::Coded(word_bench::main)),
            ("word-edits", Entry::Coded(word_edits::main)),
            ("word-edits-bench", Entry::Coded(word_edits_bench::main)),
            ("word-ids", Entry::Coded(word_ids::main)),
            ("word-objects-bench", Entry::Coded(word_objects_bench::main)),
            ("word-reads", Entry::Coded(word_reads::main)),
            ("word-reads-bench", Entry::Coded(word_reads_bench::main)),
            ("word-review-bench", Entry::Coded(word_review_bench::main)),
        ];
    }
    _ => { const WORD: Commands = &[]; }
}

cfg_select! {
    feature = "sheets" => {
        mod xlsx_declare;
        mod xlsx_edits;
        mod xlsx_reads;
        mod xlsx_sources;

        const SHEETS: Commands = &[
            ("xlsx-declare", Entry::Coded(xlsx_declare::main)),
            ("xlsx-edits", Entry::Coded(xlsx_edits::main)),
            ("xlsx-reads", Entry::Coded(xlsx_reads::main)),
            ("xlsx-sources", Entry::Coded(xlsx_sources::main)),
        ];
    }
    _ => { const SHEETS: Commands = &[]; }
}

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let name = args.next();
    let commands = || [SHARED, SLIDES, WORD, SHEETS].into_iter().flatten();
    let Some((_, entry)) = commands().find(|(command, _)| Some(*command) == name.as_deref()) else {
        let mut names: Vec<&str> = commands().map(|(command, _)| *command).collect();
        names.sort_unstable();
        match name {
            Some(name) => eprintln!("ooxml-oracle: no command {name}; the commands: {}", names.join(", ")),
            None => eprintln!(
                "usage: ooxml-oracle <command> [args...]; the commands: {}",
                names.join(", ")
            ),
        }
        return ExitCode::from(2);
    };
    let args: Vec<String> = args.collect();
    match entry {
        Entry::Coded(run) => run(args),
        Entry::Plain(run) => {
            run(args);
            ExitCode::SUCCESS
        }
    }
}
