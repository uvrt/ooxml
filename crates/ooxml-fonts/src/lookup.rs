//! Owns: the order Word looks a family's face up in, as data ([`WORD_LOOKUP`], what
//! [`crate::WordFonts`] walks). PowerPoint's is [`crate::FaceResolver`]'s.
//!
//! PowerPoint takes a family the host has installed from the host, not from the deck, even
//! where the deck embeds it and the embedded copy claims a newer version: measured,
//! `crates/ooxml-oracle/powerpoint/observations/font-embedded-vs-installed.json`. No host's
//! faces are in use here, so the deck's come first.
//!
//! Must not: read a font file or a document.

/// Where a family's face is looked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FaceSource {
    /// The document's embedded faces.
    Embedded,
    /// The installed faces Word indexes (its bundle, the system's, the user's).
    Installed,
    /// The substitutes named for an absent family.
    Substitutes,
    /// The advances recorded for an absent Symbol or Wingdings.
    RecordedSymbols,
    /// A default or generic substitute (an approximation, reported).
    Fallbacks,
}

/// Word's order (docx2svg's `InstalledFonts.face`).
pub const WORD_LOOKUP: [FaceSource; 5] = [
    FaceSource::Installed,
    FaceSource::Embedded,
    FaceSource::Substitutes,
    FaceSource::RecordedSymbols,
    FaceSource::Fallbacks,
];
