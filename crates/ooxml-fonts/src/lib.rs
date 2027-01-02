//! The fonts layer of the shared text engine (docs/architecture/README.md, sections 3 and
//! 8; layer 1).
//!
//! Owns: the one sfnt reader ([`Face`], on read-fonts), Office's measured face data (the
//! recorded symbol faces and what a symbol face's codes stand for in Unicode ([`symbols`]),
//! the substitution table, PowerPoint's measured tables ([`office`]), each measured face's
//! cap-height ratio) -- read through the one handle every measure is handed
//! ([`OfficeTables`], made from the font bundle) -- the `font-family` stack a drawing names a face with
//! ([`css`]), Word's font lookup order as data ([`lookup`]) and PowerPoint's as the one answer to a deck's
//! face name ([`FaceResolver`]), Word's substitution grades
//! ([`WordFonts`], [`Grade`]), embedded faces -- Word's obfuscated ones and PowerPoint's EOT
//! containers ([`eot`], [`mtx`]) -- which of an application's own faces and the font package's is
//! used (`application`: decided once, for measuring and drawing) -- the measure table built at
//! run time from a face or from recorded advances ([`measured`]), the tables a set of font folders gives, built per
//! family as asked ([`FolderTables`]), which font folders Word's layout searches on a machine
//! ([`machine`]) and whether one is on a slow file system ([`slowfs`]), the fonts epoch a cached measure is keyed by
//! ([`WordFonts::epoch`]), and the font bundle a build is pinned to, opened only where its
//! files are the pinned ones ([`FontBundle`]).
//!
//! Must not: know about paragraphs, runs or styles; do I/O itself (files are read through
//! the [`FontStore`] port, whose adapters live in leaf crates); hold global mutable state
//! (its only statics are tables parsed once from data compiled in).
//!
//! Not here yet: the keys a rasteriser files faces under -- they come with the render phase.
#![forbid(unsafe_code)]

mod application;
mod be;
mod bold;
pub mod bundle;
mod cap;
pub mod catalogue;
mod cmap;
pub mod css;
pub mod drawing;
pub mod embedded;
pub mod eot;
mod error;
pub mod fallback;
pub mod folders;
mod gpos;
pub mod ink;
pub mod invisible;
mod kern;
pub mod lookup;
pub mod machine;
pub mod measured;
pub mod mtx;
pub mod names;
pub mod office;
mod on_slides;
pub mod outlines;
mod pack;
pub mod plan;
mod reach;
pub mod recorded;
pub mod relabel;
pub mod resolver;
pub mod scan;
pub mod sfnt;
pub mod slowfs;
pub mod store;
pub mod substitutes;
pub mod symbols;
mod tables;
#[cfg(feature = "testing")]
pub mod testing;
pub mod word;

pub use application::{DrawnFile, Filing};
pub use bold::{bold_line_pt, BOLD_LINE_HUNDREDTHS};
pub use bundle::{bundle_pin, BundleError, BundlePin, FontBundle, PinnedFile};
pub use catalogue::{application_files, Catalogue, FaceLoc, Folder, FontScan, Location, WORD_PREFER_BUNDLE};
pub use css::{font_family_names, font_family_value, FontMapping};
pub use drawing::{DrawingFonts, DrawingIndex, DrawingName};
pub use embedded::{deobfuscate, embedded_face, EmbeddedPart};
pub use eot::{decode_eot, embedding_refusal, read_eot_header, EotError, EotHeader};
pub use error::FontError;
pub use fallback::{
    covers, fallback_cluster, fallback_script, script_advance, Fallback, FallbackOrder, FallbackScript, Probe,
    ScriptAdvance, Slot,
};
pub use folders::{has_own_table, with_subfolders, CutName, FileCuts, FolderTables};
pub use lookup::{FaceSource, WORD_LOOKUP};
pub use machine::{FolderWalks, Machine, Platform, WordPlaces, FONT_DIRS_ENV, WORD_FONTS};
pub use measured::{face_fs_type, metrics_from_faces, metrics_from_sources, recorded_symbol_metrics, Source};
pub use mtx::{decode_mtx, MtxError};
pub use office::{english_family, table_advance, CharPairs, KernTable, KerningSource, OfficeFace};
pub use recorded::{recorded_face, RecordedFace};
pub use relabel::relabel;
pub use resolver::{FaceResolver, NamedFace, Standing};
pub use sfnt::{face_offsets, Decorations, Face, FaceMetrics};
pub use store::{FileStamp, FontFile, FontStore};
pub use substitutes::{FaceClass, FontTable, FontTableEntry, SubstitutionKind};
pub use tables::OfficeTables;
pub use word::{GlyphAdvance, Grade, LayoutFace, Resolution, Substitution, WordFontOptions, WordFonts};
