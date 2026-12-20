//! Owns: a PowerPoint package read as Markdown where it lies, a slide at a time
//! ([`PptxStream`], round 71): each slide of `p:sldIdLst`, in its order, as the outline's
//! writer writes it in its conversion mode ([`crate::read::outline`]'s `Mode::Convert`), in
//! chunks of bounded size ([`Chunks`]) or written to a sink ([`PptxStream::write_markdown`]),
//! with the records of the pictures and embedded objects shown ([`Picture`], [`Embedded`]).
//! Asked for ([`PptxStream::described`]), a description of each, supplied by the caller in any
//! order and framed in after the marker's block (the supply protocol,
//! `ooxml_markdown::supply`, as the Word stream drives it).
//!
//! What it writes, per slide: a label line `Slide 3` (`Slide 3 (hidden)`), then the slide as
//! the outline reads it without its id comments: the title as the heading (none where the
//! slide has no title), each shape's text, table, picture, chart or SmartArt as a block, a
//! picture's marker with its title (the shape's name), an embedded object as a link to its
//! part, an empty placeholder left out, and the speaker notes after `Notes:`. Slides are
//! apart by a blank line. A redline copy (a slide carrying the redline mark and still hidden,
//! [`ooxml_slides::redline::is_copy`]) is left out; any other hidden slide is written,
//! labelled. A slide's number is its place in the list, copies counted.
//!
//! Memory: the deck's structure (its slide list, the templates' parts and their models,
//! within an 8 MiB budget of its own), and the slide being written: each is read through a
//! version of the package whose trees of the parts that are not templates' are kept in a
//! scope of its own ([`ooxml_opc::TreeScope`]), its models forgotten after it, so nothing
//! of a slide stays but its records. What grows with the deck: the records, and the slide
//! list read at open.
//!
//! Must not: write the package, call back into its caller, or keep a slide's parts after
//! its text is written.

use crate::read::outline::{converted, Found, ReadError, Written};
use ooxml_base::supply::{Ahead, Asks, Described, Piece, SupplyError};
use ooxml_fonts::OfficeTables;
use ooxml_markdown::supply::{Frame, Lines, Pieces, Slot, Supplied};
use ooxml_opc::name::rels_for;
use ooxml_opc::{Package, StreamError, StreamedPackage, TreeScope, CONTENT_TYPES_PART};
use ooxml_slides::{Deck, PartKind, PartModels, SlidesError};
use std::collections::HashSet;
use std::io::Write;
use std::sync::Arc;

/// The budget of the deck's models: the templates', and one slide's at a time.
const MODELS_BUDGET: usize = 8 << 20;

/// The main part's content types a deck reading reads (presentation, macro-enabled,
/// template, macro-enabled template, slide show, macro-enabled slide show).
const DECK_MAIN: [&str; 6] = [
    "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
    "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml",
    "application/vnd.openxmlformats-officedocument.presentationml.template.main+xml",
    "application/vnd.ms-powerpoint.template.macroEnabled.main+xml",
    "application/vnd.openxmlformats-officedocument.presentationml.slideshow.main+xml",
    "application/vnd.ms-powerpoint.slideshow.macroEnabled.main+xml",
];

/// Why a package cannot be read as Markdown where it lies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PptxStreamError {
    /// The package, or a part of it ([`StreamError`]: encrypted, legacy binary, not OPC,
    /// damaged, over a limit).
    Package(StreamError),
    /// An OPC package with no presentation part, or another kind's main part.
    NotDeck(String),
    /// A slide that cannot be read as a deck's slide (a chart whose part is missing).
    Slide {
        /// Its number, from 1.
        number: usize,
        /// What is wrong.
        message: String,
    },
}

impl std::fmt::Display for PptxStreamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PptxStreamError::Package(error) => error.fmt(f),
            PptxStreamError::NotDeck(why) => write!(f, "not a PowerPoint deck: {why}"),
            PptxStreamError::Slide { number, message } => write!(f, "slide {number}: {message}"),
        }
    }
}

impl std::error::Error for PptxStreamError {}

impl From<StreamError> for PptxStreamError {
    fn from(error: StreamError) -> PptxStreamError {
        PptxStreamError::Package(error)
    }
}

impl From<SlidesError> for PptxStreamError {
    fn from(error: SlidesError) -> PptxStreamError {
        match error {
            SlidesError::Package(error) => PptxStreamError::Package(error.into()),
            SlidesError::NoPresentation => PptxStreamError::NotDeck("the package has no presentation part".into()),
            SlidesError::Unwritable(message) => PptxStreamError::Package(StreamError::Corrupt { part: None, message }),
        }
    }
}

/// A picture a slide shows: where its marker is, what it shows and from where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Its place among the pictures, from 1.
    pub ordinal: usize,
    /// Where its marker (`![`) starts in the Markdown, in characters.
    pub offset: Option<usize>,
    /// What the marker links to: the media part, or an external picture's URI (empty where
    /// the picture names none).
    pub target: String,
    /// The relationship that names it (`r:embed`, or `r:link` for a linked picture).
    pub rel_id: Option<String>,
    /// The slide part it is on.
    pub source_part: String,
    /// Its alternative text (`p:cNvPr/@descr`).
    pub alt: String,
    /// Its title, the shape's name (`p:cNvPr/@name`).
    pub title: Option<String>,
    /// Its size in EMU, as its own frame gives it (`a:xfrm/a:ext`; a group's scale not
    /// applied).
    pub size_emu: Option<(i64, i64)>,
    /// That size in pixels at 96 dpi.
    pub size_px: Option<(i64, i64)>,
    /// Whether it is outside the package (`TargetMode="External"`; never fetched).
    pub external: bool,
    /// The slide's number, from 1.
    pub slide: usize,
    /// The slide's title as plain text (at most 1,000 characters); `None` without one.
    pub heading: Option<String>,
}

/// An embedded object a slide shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Embedded {
    /// Its place among the embedded objects, from 1.
    pub ordinal: usize,
    /// Where its marker (`[Embedded object: `) starts in the Markdown, in characters.
    pub offset: Option<usize>,
    /// Its ProgID (`Excel.Sheet.12`).
    pub prog_id: String,
    /// The part it embeds, or an external URI (empty where none is named).
    pub target: String,
    /// The relationship that names it.
    pub rel_id: Option<String>,
    /// The slide part it is on.
    pub source_part: String,
    /// Whether it is outside the package.
    pub external: bool,
    /// The slide's number, from 1.
    pub slide: usize,
    /// The slide's title, as [`Picture::heading`].
    pub heading: Option<String>,
}

/// What a reading held at most, and what it read.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    /// The slides written.
    pub slides: usize,
    /// The redline copies left out.
    pub copies: usize,
    /// The largest slide's Markdown, in bytes.
    pub largest_slide: usize,
    /// Where descriptions are asked for: the most requests outstanding at once.
    pub outstanding_peak: usize,
    /// Where descriptions are asked for: the most Markdown held at once behind an
    /// unanswered request, in bytes.
    pub held_peak: usize,
}

/// What a reading met, once it has ended.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pass {
    /// The pictures, in the order of their markers.
    pub pictures: Vec<Picture>,
    /// The embedded objects, in the order of their markers.
    pub embedded: Vec<Embedded>,
    /// What it held at most.
    pub counters: Counters,
}

/// A PowerPoint package read where it lies: its structure read, its slides read as
/// Markdown on demand ([`PptxStream::markdown`], [`PptxStream::write_markdown`]).
pub struct PptxStream {
    package: StreamedPackage,
    deck: Deck,
    office: Arc<OfficeTables>,
    /// The parts every slide reads (the templates'): parsed once and kept.
    shared: Arc<HashSet<String>>,
}

impl std::fmt::Debug for PptxStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PptxStream")
            .field("slides", &self.deck.slides().len())
            .finish_non_exhaustive()
    }
}

impl PptxStream {
    /// `package` as a deck: its presentation part found (the package's officeDocument
    /// relationship, else `ppt/presentation.xml`) and its structure read (the slide list,
    /// the templates and their links), measuring text with `office`'s tables.
    ///
    /// # Errors
    /// [`PptxStreamError::NotDeck`] where the package has no presentation part, or one
    /// declared another kind's main part; the parts' errors.
    pub fn open(package: StreamedPackage, office: Arc<OfficeTables>) -> Result<PptxStream, PptxStreamError> {
        let rels = package.relationships("")?;
        let main = rels
            .iter()
            .find(|r| !r.external && r.rel_type.ends_with("/officeDocument"))
            .and_then(|r| r.target_part.clone())
            .unwrap_or_else(|| "ppt/presentation.xml".to_owned());
        if !package.has_part(&main) {
            return Err(PptxStreamError::NotDeck("the package has no presentation part".into()));
        }
        let other = |t: &&str| t.ends_with(".main+xml") && !DECK_MAIN.contains(t);
        if let Some(declared) = package.content_type(&main).filter(other) {
            return Err(PptxStreamError::NotDeck(format!("its main part {main} is {declared}")));
        }
        let models = Arc::new(PartModels::within(MODELS_BUDGET));
        // the structure read in a scope of its own: nothing of the slides stays in the parts
        let opening = package.package().scoped(TreeScope::new(|_| false));
        let read = Deck::read_with(opening, Arc::clone(&models))?;
        for slide in read.slides() {
            models.forget(read.package(), &slide.part);
        }
        let shared = Arc::new(shared_parts(&read)?);
        let deck = Deck::read_from(scoped(package.package(), &shared), &read)?;
        Ok(PptxStream {
            package,
            deck,
            office,
            shared,
        })
    }

    /// The package read.
    #[must_use]
    pub fn package(&self) -> &StreamedPackage {
        &self.package
    }

    /// The slides listed, redline copies included.
    #[must_use]
    pub fn slide_count(&self) -> usize {
        self.deck.slides().len()
    }

    /// The presentation part's name.
    #[must_use]
    pub fn main_part(&self) -> &str {
        self.deck.presentation()
    }

    /// The slide parts listed, in their order, redline copies included.
    pub fn slide_parts(&self) -> impl Iterator<Item = &str> {
        self.deck.slides().iter().map(|s| s.part.as_str())
    }

    /// The slides as Markdown in chunks of at most `chunk_chars` characters (at least 1).
    /// The chunks hold nothing of the stream: they can outlive it and move to another thread.
    #[must_use]
    pub fn markdown(&self, chunk_chars: usize) -> Chunks {
        self.described(chunk_chars, Asks::default(), Ahead::default())
    }

    /// As [`PptxStream::markdown`], asking for the descriptions of the records `asks` names:
    /// each marker shown gives a request, right after the slide that holds it
    /// ([`Chunks::next_piece`]), answered in any order ([`Chunks::supply`]) while the reading
    /// reads on within `ahead`. With nothing asked, no request comes and the text is
    /// [`PptxStream::markdown`]'s.
    #[must_use]
    pub fn described(&self, chunk_chars: usize, asks: Asks, ahead: Ahead) -> Chunks {
        Chunks(Supplied::new(self.slides(asks), chunk_chars, ahead))
    }

    /// The slides as Markdown written to `sink`, a slide at a time; what the reading met.
    ///
    /// # Errors
    /// As [`Chunks`], and `sink`'s ([`PptxStreamError::Package`] [`StreamError::Io`]).
    pub fn write_markdown(&self, sink: &mut dyn Write) -> Result<Pass, PptxStreamError> {
        let mut slides = self.slides(Asks::default());
        while let Some(text) = slides.next_text()? {
            sink.write_all(text.as_bytes())
                .map_err(|e| StreamError::Io(e.to_string()))?;
        }
        Ok(slides.pass())
    }

    fn slides(&self, asks: Asks) -> Slides {
        Slides {
            deck: self.deck.clone(),
            office: Arc::clone(&self.office),
            shared: Arc::clone(&self.shared),
            next: 0,
            asks,
            written: 0,
            slots: Vec::new(),
            pictures: Vec::new(),
            embedded: Vec::new(),
            counters: Counters::default(),
        }
    }
}

/// `package` with the trees of the parts `shared` does not name kept in a scope of its own.
fn scoped(package: &Package, shared: &Arc<HashSet<String>>) -> Package {
    let shared = Arc::clone(shared);
    package.scoped(TreeScope::new(move |name| shared.contains(name)))
}

/// The parts every slide reads: the package's relationships, content types and core
/// properties; the presentation part, its masters, layouts, notes master and themes, the
/// other parts they relate to (presentation and table-style properties), and their
/// relationships.
fn shared_parts(deck: &Deck) -> Result<HashSet<String>, SlidesError> {
    let mut shared: HashSet<String> = [CONTENT_TYPES_PART, "_rels/.rels", "docProps/core.xml"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let kinds = [
        PartKind::Presentation,
        PartKind::Master,
        PartKind::Layout,
        PartKind::NotesMaster,
        PartKind::Theme,
    ];
    let templates: Vec<String> = kinds.iter().flat_map(|k| deck.parts(*k)).map(str::to_owned).collect();
    for part in templates {
        for rel in deck.relationships(&part)?.iter().filter(|r| !r.external) {
            if let Some(target) = rel
                .target_part
                .as_ref()
                .filter(|t| deck.kind_of(t) != Some(PartKind::Slide))
            {
                shared.insert(target.clone());
            }
        }
        shared.insert(rels_for(&part));
        shared.insert(part);
    }
    Ok(shared)
}

/// The slides read one at a time.
struct Slides {
    deck: Deck,
    office: Arc<OfficeTables>,
    shared: Arc<HashSet<String>>,
    /// The next slide's place in the list.
    next: usize,
    asks: Asks,
    /// The characters written so far.
    written: usize,
    slots: Vec<Slot>,
    pictures: Vec<Picture>,
    embedded: Vec<Embedded>,
    counters: Counters,
}

impl Slides {
    fn pass(&self) -> Pass {
        Pass {
            pictures: self.pictures.clone(),
            embedded: self.embedded.clone(),
            counters: self.counters,
        }
    }

    /// The next slide's text, a copy skipped; `None` past the last.
    fn slide(&mut self) -> Result<Option<String>, PptxStreamError> {
        while let Some(entry) = self.deck.slides().get(self.next).cloned() {
            self.next += 1;
            let number = self.next;
            // this slide's parts parsed in a scope of its own, dropped with `deck`
            let deck = Deck::read_from(scoped(self.deck.package(), &self.shared), &self.deck)?;
            let parts = own_parts(&deck, &entry.part, &self.shared);
            let read = if ooxml_slides::redline::is_copy(deck.package(), &entry.part)? {
                None
            } else {
                Some(converted(&deck, &self.office, &entry, number))
            };
            for part in &parts {
                deck.models().forget(deck.package(), part);
            }
            let Some(read) = read else {
                self.counters.copies += 1;
                continue;
            };
            let written = read.map_err(|error| match error {
                ReadError::Deck(error) => error.into(),
                ReadError::MissingChart(address) => PptxStreamError::Slide {
                    number,
                    message: format!("the chart {address} has no part"),
                },
            })?;
            return Ok(Some(self.placed(written, number)));
        }
        Ok(None)
    }

    /// A slide's lines as its text, its records numbered and placed, its descriptions asked
    /// for where asked.
    fn placed(&mut self, written: Written, number: usize) -> String {
        let Written { mut lines, found } = written;
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        let mut text = String::new();
        if self.counters.slides > 0 {
            text.push('\n');
        }
        // each line's start in the text, in bytes and characters
        let mut starts = Vec::with_capacity(lines.len());
        let mut chars = text.len();
        for line in &lines {
            starts.push((text.len(), chars));
            text.push_str(line);
            text.push('\n');
            chars += line.chars().count() + 1;
        }
        for (line, record) in found {
            let Some(&(byte, char)) = starts.get(line) else {
                continue;
            };
            let offset = Some(self.written + char);
            let end = byte + lines.get(line).map_or(0, |l| l.len() + 1);
            let (kind, ordinal) = match record {
                Found::Picture(mut picture) => {
                    picture.ordinal = self.pictures.len() + 1;
                    (picture.offset, picture.slide) = (offset, number);
                    self.pictures.push(picture);
                    (Described::Picture, self.pictures.len())
                }
                Found::Embedded(mut object) => {
                    object.ordinal = self.embedded.len() + 1;
                    (object.offset, object.slide) = (offset, number);
                    self.embedded.push(object);
                    (Described::Embedded, self.embedded.len())
                }
            };
            if self.asks.asks(kind) {
                self.slots.push(Slot {
                    kind,
                    ordinal,
                    at: end,
                    marker: byte,
                    frame: Frame::Block(Lines::Top),
                });
            }
        }
        self.written += chars;
        self.counters.slides += 1;
        self.counters.largest_slide = self.counters.largest_slide.max(text.len());
        text
    }
}

/// The parts of slide `part` no other slide shares: itself, its notes and the other parts
/// it relates to that are not the templates', with their relationships.
fn own_parts(deck: &Deck, part: &str, shared: &HashSet<String>) -> Vec<String> {
    let mut parts = vec![part.to_owned()];
    if let Ok(rels) = deck.package().relationships(part) {
        parts.extend(
            rels.iter()
                .filter(|r| !r.external)
                .filter_map(|r| r.target_part.clone())
                .filter(|t| !shared.contains(t) && t != part),
        );
    }
    parts
}

impl Pieces for Slides {
    type Error = PptxStreamError;

    fn next_text(&mut self) -> Result<Option<String>, PptxStreamError> {
        self.slide()
    }

    fn take_slots(&mut self) -> Vec<Slot> {
        std::mem::take(&mut self.slots)
    }

    fn written(&self) -> usize {
        self.written
    }

    fn inserted(&mut self, at: usize, chars: usize) {
        self.written += chars;
        let later = |offset: &mut Option<usize>| {
            if let Some(o) = offset.as_mut().filter(|o| **o >= at) {
                *o += chars;
            }
        };
        self.pictures.iter_mut().for_each(|p| later(&mut p.offset));
        self.embedded.iter_mut().for_each(|e| later(&mut e.offset));
    }
}

/// The slides' Markdown in chunks of at most a given number of characters, read as they are
/// asked for; what the reading met, once it has ended ([`Chunks::pass`]). Asked for
/// descriptions ([`PptxStream::described`]), its pieces ([`Chunks::next_piece`]) are text and
/// requests.
pub struct Chunks(Supplied<Slides>);

impl std::fmt::Debug for Chunks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chunks").finish_non_exhaustive()
    }
}

impl Chunks {
    /// As it is, each request carrying the last `chars` characters (at most) of the
    /// Markdown before its marker, written without descriptions, and where the marker starts
    /// in it (`ooxml_markdown::supply::Supplied::with_before`).
    #[must_use]
    pub fn with_before(self, chars: usize) -> Chunks {
        Chunks(self.0.with_before(chars))
    }

    /// Picture `ordinal`'s record (its offset `None`).
    #[must_use]
    pub fn picture(&self, ordinal: usize) -> Option<Picture> {
        let mut picture = self.0.reading().pictures.get(ordinal.checked_sub(1)?)?.clone();
        picture.offset = None;
        Some(picture)
    }

    /// Embedded object `ordinal`'s record (its offset `None`).
    #[must_use]
    pub fn embedded(&self, ordinal: usize) -> Option<Embedded> {
        let mut object = self.0.reading().embedded.get(ordinal.checked_sub(1)?)?.clone();
        object.offset = None;
        Some(object)
    }

    /// What the reading met so far (all of it once the chunks have ended).
    #[must_use]
    pub fn pass(&self) -> Pass {
        let mut pass = self.0.reading().pass();
        (pass.counters.outstanding_peak, pass.counters.held_peak) = self.0.peaks();
        pass
    }

    /// The next piece: a request, a wait or text, as the Word stream's
    /// (`ooxml_markdown::supply::Supplied::next_piece`). `None` at the end.
    pub fn next_piece(&mut self) -> Option<Result<Piece, PptxStreamError>> {
        self.0.next_piece()
    }

    /// The answer to the request for the description of `kind` `ordinal`: `None` or empty
    /// text, the marker alone; else the text, a block of its own after the marker's.
    ///
    /// # Errors
    /// [`SupplyError`]: no such request is outstanding, or it was answered.
    pub fn supply(&mut self, kind: Described, ordinal: usize, text: Option<&str>) -> Result<(), SupplyError> {
        self.0.supply(kind, ordinal, text)
    }
}

impl Iterator for Chunks {
    type Item = Result<String, PptxStreamError>;

    /// The next chunk of text. A reading asked for descriptions ([`PptxStream::described`])
    /// is read with [`Chunks::next_piece`]: here it ends at its first request.
    fn next(&mut self) -> Option<Self::Item> {
        self.0.next_text()
    }
}

#[cfg(test)]
mod tests;
