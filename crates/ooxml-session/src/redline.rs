//! Owns: what a session says of a document's redline (round 68): how one is asked for as the
//! document opens ([`RedlineOpen`]), what a save says it wrote ([`FormatSaved`],
//! [`RedlineSaved`]), and the application's own asks of it ([`RedlineAsk`]). A deck's
//! redline is hidden copies of its changed slides, written as it is saved
//! (`ooxml-session-slides`); no other format keeps one.
//!
//! Must not: write a copy, or decide which slides changed (the deck's format does).

use std::sync::Arc;

/// The one redline mode there is: each changed slide's copy, hidden, at the end of the deck.
pub const HIDDEN_SLIDES: &str = "hidden-slides";

/// A redline asked for as a document opens.
#[derive(Debug, Clone, Default)]
pub struct RedlineOpen {
    /// The bytes of the version its changes are shown against; `None`: the version opened.
    pub base: Option<Arc<[u8]>>,
}

/// What a save of a document with a redline wrote.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RedlineSaved {
    /// The copies this save wrote.
    pub copies: usize,
    /// The copies the file it opened from (or a refresh's file) held, taken out.
    pub removed: usize,
    /// The slides marked as copies in that file that a person had shown again, kept as
    /// slides of the deck.
    pub kept_from_file: usize,
}

/// What a format says of one save beside its bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SaveFacts {
    /// Its redline's, where the document has one.
    pub redline: Option<RedlineSaved>,
}

/// A document's bytes as its format saved them, and what it says of the save.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FormatSaved {
    /// The bytes.
    pub data: Vec<u8>,
    /// What it says of them.
    pub facts: SaveFacts,
}

impl FormatSaved {
    /// `data`, with nothing said beside.
    #[must_use]
    pub fn bytes(data: Vec<u8>) -> FormatSaved {
        FormatSaved {
            data,
            facts: SaveFacts::default(),
        }
    }
}

/// The application's ask of a document's redline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RedlineAsk {
    /// What the next save would write, and what was taken out of the file opened.
    List,
    /// The head becomes the base: of every slide (`of` `None`), or of the slides `of`
    /// names (`s:<sldId>`).
    Accept {
        /// The slides, by address; `None`: all.
        of: Option<Vec<String>>,
    },
    /// No copies from now on; what was taken out of the file is forgotten.
    Off,
}
