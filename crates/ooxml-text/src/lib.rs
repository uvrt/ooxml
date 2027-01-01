//! The shared text engine (docs/architecture/README.md, sections 3 and 8; layer 1).
//!
//! Owns: Word's advances in 1/4096 pt with the legacy kern charged to the left glyph
//! ([`mod@pieces`]), break opportunities and the one break loop with Word's compatibility
//! rules as data ([`breaks`], [`geometry`]), hyphenation ([`hyphenate`], automatic
//! hyphens), and measures memoised by content ([`Measurer`]). A port of docx2svg's
//! former `linebreak`, `measure` and `hyphenate`, once held equal to them on every corpus
//! paragraph (a differential retired with them, lane svg-thin).
//!
//! Must not: know about paragraphs' properties or styles -- its input is runs of text with
//! resolved character formats ([`input`]) and a geometry -- or find faces: it reads them
//! through the [`Glyphs`] port, which the layout adapts the fonts layer (`ooxml-fonts`) to.
//! It holds no global mutable state (the hyphenation tables are parsed once from data
//! compiled in) and relies on no interpreter lock.
//!
//! Also owns DrawingML's table measure ([`table`]): a string's width from a face's measured
//! advance table and kern pairs, read through its own port ([`MeasuredFace`]).
//!
//! The one line-filling loop ([`fill`]) runs under two rule sets: Word's compatibility rules
//! in exact units ([`breaks`]) and DrawingML's in pixels ([`drawing`]), over shared classes
//! of characters ([`script`]).
#![forbid(unsafe_code)]

mod auto;
pub mod breaks;
pub mod capitals;
pub mod drawing;
mod error;
pub mod fill;
pub mod geometry;
pub mod glyphs;
pub mod hyphenate;
pub mod input;
pub mod measure;
pub mod pieces;
pub mod script;
pub mod setting;
pub mod table;
pub mod units;

pub use breaks::{break_from, break_line, break_pieces, Line, WordLines};
pub use drawing::{
    at_breaks, wrap, wrap_lines, BrokenWord, DrawRun, DrawSegment, DrawingMeasure, Faces, LineWidths, Places, TabStops,
    WordBreaks, Wrapped, DASHES, SOFT_HYPHEN,
};
pub use error::TextError;
pub use fill::{fill_line, LineRules, Placement};
pub use geometry::{drawn_width, next_tab, pulled_start, Geometry, TabAlign, TabStop, WordRules};
pub use glyphs::{Advance, Glyphs, ScriptMetrics};
pub use input::{
    BreakKind, CharFormat, FaceKey, Hyphenation, Label, LabelAlign, LabelBody, LabelSuffix, Mark, Paragraph, Run,
    RunFormats, VerticalAlign,
};
pub use measure::{measure, pieces, MeasureKey, Measured, Measurer};
pub use ooxml_base::Style;
pub use pieces::{Piece, PieceKind};
pub use setting::{kerning_on_line, letters, whole_eighths, widths_on_line, Advances, Setting};
pub use table::{measure_width, MeasuredFace};
pub use units::{twips, twips_to_units, Units};
