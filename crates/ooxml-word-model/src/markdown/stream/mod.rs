//! Owns: a Word package read as Markdown where it lies, its body a block at a time
//! ([`WordStream`]): what a whole reading's plain Markdown of every story in the final view
//! (Accept All) says -- [`crate::markdown::read::project`] with [`crate::markdown::Stories::All`],
//! ids off -- with memory that does not grow with the main part: the side parts (styles,
//! numbering, settings, theme, the main part's relationships) and the other stories
//! (headers, footers, footnotes, endnotes, comments) read whole, the main part scanned from
//! its archive entry as it is inflated, one paragraph or table built at a time; lists and
//! quotes written as their items come. The Markdown comes as chunks of bounded size
//! ([`Chunks`]) or written to a sink ([`WordStream::write_markdown`]), with the records of
//! the pictures and embedded objects met in any story ([`Picture`], [`Embedded`]), with
//! the heading each comes under and a picture's caption. Asked for
//! ([`WordStream::described`]), a description of each picture or embedded object whose marker
//! it shows, supplied by the caller in any order and framed in after the block that holds the
//! marker, or after the marker in a table cell (the supply protocol, `supply`).
//!
//! What it writes:
//! - the body; then each header and footer with content once (headers first, in the order
//!   of the main part's relationships), each under a label line naming where a section
//!   first uses it: `Header (section 1)`, `Header (first page, section 2)`,
//!   `Footer (even pages, section 3)`, or `Header` / `Footer` where no section names it;
//! - footnotes and endnotes as `[^n]`, numbered in the order of their first reference (the
//!   body, then the headers and footers), the notes no story references numbered after
//!   them (footnotes first, each part in its order); their definitions after the headers
//!   and footers, in that order;
//! - asked for ([`WordStream::with_comments`]; off by default), the comments last, in the
//!   comments part's order, each a quote: `> Comment (author): text`, then, where it is
//!   anchored to text, a hard line break and `> On: "anchored text"` (the final view's text
//!   from its range's start to its end, spaces collapsed, at most 200 characters, an ellipsis
//!   where cut); `Comment: text` where it names no author;
//! - a picture as a Markdown image to its media part, `![alt](word/media/image3.png "title")`
//!   (an external picture to its URI);
//! - an embedded object as a link to its part, `[Embedded object: Excel.Sheet.12](word/embeddings/x.xlsx)`
//!   (a whole reading shows none);
//! - standard Markdown escaping, no id comments.
//!
//! Where it differs from a whole reading (each a lookup across the whole document, or a
//! choice the whole of a large block makes; each listed with its rule and a made-up input in
//! tests/stream-known-differences.toml, which the differential tests read: a difference not
//! listed there fails them):
//! - the label lines; the notes' labels (a whole reading writes `[^fn:2]`, named by the
//!   note's id; the definitions come in the same order);
//! - a table whose XML is over 1 MiB is read in row windows of about 1 MiB (a window ends
//!   only before a row none of whose cells continues a vertical merge). Each window is read
//!   as a whole reading reads a table of its rows (its cells' table-style regions counted in
//!   the whole table), and its rows go on the table before where both are GFM with the same
//!   columns and column alignments, or both HTML with the same columns. Otherwise the table
//!   ends there and the window's rows are another table: so a column whose alignment differs
//!   in a later window (a whole reading aligns it nowhere), a window GFM cannot say after
//!   GFM ones (a whole reading writes all of it as HTML), or a later window with other
//!   column edges (a whole reading's grid takes every row's edges) makes two tables of the
//!   same text. A single run of rows joined by vertical merges is held whole, whatever its
//!   size ([`Counters::table_held`]);
//! - bookmarks are not looked up (no bookmark pass): they show only in id comments, which
//!   the stream does not write; internal links are written with their `#name` target;
//! - charts and diagrams are not read (they show only in id comments);
//! - a block's id, a control's, a revision record's and a drawing's are not looked up (they
//!   show only in id comments);
//! - a run of code-block paragraphs longer than 1 MiB of text has the fence its first MiB
//!   needs (a whole reading's fence is one backtick longer than the longest run of backticks
//!   in all of it): where a later line would close that fence (up to three spaces, at least
//!   as many backticks, nothing else), the block ends before the line and a code block with
//!   a longer fence goes on from it. The text is the same; it is in two blocks.
//!
//! Memory: the side parts and the other stories, the archive's directory, the scanner's
//! window (about 1 MiB of the main part's text), the paragraph being read (with the
//! paragraphs whose deleted marks join it) and the lines of the item being written; a table
//! up to 1 MiB of its XML, or a window of its rows (and the rows of a vertical merge); a run
//! of code-block paragraphs up to 1 MiB of its text (past that its lines are written as they
//! come); the notes' numbers; with the comments, their anchors' text; the formatting
//! resolved, once per style, properties and table region (a cell's band, not its row: a
//! table's rows share it, round 67). A table read in windows gives each window's Markdown
//! on a call of its own. What grows with the document: the records of the pictures and
//! embedded objects met ([`Pass`]), about 400 bytes each (a [`Picture`] is 248 bytes and its
//! strings; more where its alt text, caption or heading is long); while a block is read,
//! its pictures' frames and the caption runs of the containers on the way to it.
//!
//! Must not: write the package, read a part it does not need, or hold the main part.

mod body;
mod source;
mod stories;
mod supply;
#[cfg(test)]
mod tests;

use crate::markdown::read::Reading;
use crate::view::View;
use body::Body;
use ooxml_base::supply::{Ahead, Asks, Described, Piece, SupplyError};
use ooxml_opc::{StreamError, StreamedPackage};
use ooxml_xml::XmlError;
use ooxml_zip::ReadAt;
use source::{Side, StreamSource};
use std::io::Write;
use std::sync::Arc;
use stories::Stories;
use supply::Queue;

/// The main part's content types a Word reading reads (document, macro-enabled document,
/// template, macro-enabled template).
const WORD_MAIN: [&str; 4] = [
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
    "application/vnd.ms-word.document.macroEnabled.main+xml",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.template.main+xml",
    "application/vnd.ms-word.template.macroEnabledTemplate.main+xml",
];

/// The officeDocument relationship type (transitional).
const REL_OFFICE_DOCUMENT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";

/// Why a package cannot be read as Markdown where it lies.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WordStreamError {
    /// The package, or a part of it ([`StreamError`]: encrypted, legacy binary, not OPC,
    /// damaged, over a limit).
    #[error(transparent)]
    Package(#[from] StreamError),
    /// An OPC package with no Word main part.
    #[error("not a Word document: {0}")]
    NotWord(String),
    /// The main part's XML.
    #[error("{part}: {error}")]
    Xml {
        /// The part.
        part: String,
        /// What its parser said.
        error: XmlError,
    },
}

/// A picture met in the body: where its marker is, what it shows and from where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Its place among the pictures, from 1.
    pub ordinal: usize,
    /// Where its marker starts in the Markdown, in characters: its `![`, or its `<img` in a
    /// table written as HTML; `None` where the Markdown shows no marker (a picture in a code
    /// block).
    pub offset: Option<usize>,
    /// What the marker links to: the media part, or an external picture's URI (empty where
    /// the picture names none).
    pub target: String,
    /// The relationship that names it (`r:embed`, or `r:link` for a linked picture).
    pub rel_id: Option<String>,
    /// The part it is in.
    pub source_part: String,
    /// Its alternative text (`wp:docPr/@descr`).
    pub alt: String,
    /// Its title, the drawing's name (`wp:docPr/@name`).
    pub title: Option<String>,
    /// Its displayed size in EMU (`wp:extent`).
    pub size_emu: Option<(i64, i64)>,
    /// Its displayed size in pixels at 96 dpi.
    pub size_px: Option<(i64, i64)>,
    /// Whether it is outside the package (`TargetMode="External"`; never fetched).
    pub external: bool,
    /// Its caption's text (at most 1,000 characters): the caption paragraph directly after
    /// its paragraph, else directly before it, in the same story, table cell or text box; a
    /// floating picture's, first, a caption paragraph in a text box anchored in its
    /// paragraph. A caption paragraph's style is named `caption` (in any case, whatever its
    /// id), or it holds a `SEQ` field.
    pub caption: Option<String>,
    /// The text of the body's last heading before it, or of its own paragraph where that
    /// is a heading (at most 1,000 characters); `None` in the other stories.
    pub heading: Option<String>,
}

/// An embedded object met in the body.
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
    /// The part it is in.
    pub source_part: String,
    /// Whether it is outside the package.
    pub external: bool,
    /// The heading it comes under, as [`Picture::heading`].
    pub heading: Option<String>,
}

/// What a reading held at most: the measure of its memory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counters {
    /// The most text of the main part the scanner held at once, in bytes.
    pub window_peak: usize,
    /// The largest block built, in bytes of its XML (paragraphs joined by deleted marks
    /// together).
    pub largest_block: usize,
    /// The most text of a run of code-block paragraphs held at once, in bytes (at most
    /// 1 MiB and a paragraph).
    pub code_held: usize,
    /// The body's paragraphs read, those in its tables' cells (a row the final view removes
    /// not counted) with them.
    pub paragraphs: usize,
    /// The pictures met.
    pub pictures: usize,
    /// The most XML of a table held at once, in bytes (a table up to 1 MiB whole; past it, a
    /// window of its rows: about 1 MiB, or a longer run of rows a vertical merge joins).
    pub table_held: usize,
    /// Where descriptions are asked for: the most requests outstanding at once (at most
    /// [`Ahead::requests`]).
    pub outstanding_peak: usize,
    /// Where descriptions are asked for: the most Markdown held at once behind an
    /// unanswered request, in bytes ([`Ahead::held_bytes`], passed by at most one piece).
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

/// A Word package read where it lies: its side parts read, its body read as Markdown on
/// demand ([`WordStream::markdown`], [`WordStream::write_markdown`]).
pub struct WordStream<R: ReadAt> {
    package: StreamedPackage<R>,
    side: Arc<Side>,
    comments: bool,
    /// The most XML of a table held whole ([`body::TABLE_HOLD`]; smaller in tests).
    table_hold: usize,
}

impl<R: ReadAt> std::fmt::Debug for WordStream<R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WordStream")
            .field("main", &self.side.main)
            .finish_non_exhaustive()
    }
}

impl<R: ReadAt> WordStream<R> {
    /// `package` as a Word document: its main part found (the package's officeDocument
    /// relationship, else `word/document.xml`, as a whole reading finds it) and its side
    /// parts read.
    ///
    /// # Errors
    /// [`WordStreamError::NotWord`] where the package has no main part, or one declared
    /// another kind's main part (a workbook's, a presentation's); the side parts' errors.
    pub fn open(package: StreamedPackage<R>) -> Result<WordStream<R>, WordStreamError> {
        let rels = package.relationships("")?;
        let main = rels
            .iter()
            .find(|r| !r.external && crate::parts::rel_type_is(&r.rel_type, REL_OFFICE_DOCUMENT))
            .and_then(|r| r.target_part.clone())
            .or_else(|| Some("word/document.xml".to_owned()))
            .filter(|p| package.has_part(p))
            .ok_or_else(|| WordStreamError::NotWord("the package has no main document part".into()))?;
        // Another kind's main part (a workbook's, a presentation's); a part declared as plain
        // XML is read, as a whole reading reads it.
        let other = |t: &&str| t.ends_with(".main+xml") && !WORD_MAIN.contains(t);
        if let Some(declared) = package.content_type(&main).filter(other) {
            return Err(WordStreamError::NotWord(format!("its main part {main} is {declared}")));
        }
        let side = Arc::new(Side::read(&package, &main)?);
        Ok(WordStream {
            package,
            side,
            comments: false,
            table_hold: body::TABLE_HOLD,
        })
    }

    /// The reading with the comments listed after the other stories (`on`), each with the
    /// text it is anchored to; off by default.
    #[must_use]
    pub fn with_comments(mut self, on: bool) -> WordStream<R> {
        self.comments = on;
        self
    }

    /// The main part's name.
    #[must_use]
    pub fn main_part(&self) -> &str {
        &self.side.main
    }

    /// The body as Markdown in chunks of at most `chunk_chars` characters (at least 1).
    ///
    /// # Errors
    /// The main part's reader, or the start of its XML.
    pub fn markdown(&self, chunk_chars: usize) -> Result<Chunks<'_>, WordStreamError> {
        self.chunks(chunk_chars, Asks::default(), Ahead::default())
    }

    /// The body as Markdown written to `sink`, a block at a time; what the reading met.
    ///
    /// # Errors
    /// As [`WordStream::markdown`], the main part's XML, and `sink`'s
    /// ([`WordStreamError::Package`] [`StreamError::Io`]).
    pub fn write_markdown(&self, sink: &mut dyn Write) -> Result<Pass, WordStreamError> {
        let mut body = self.body()?;
        while let Some(text) = body.next_text().map_err(|e| self.xml(e))? {
            sink.write_all(text.as_bytes())
                .map_err(|e| StreamError::Io(e.to_string()))?;
        }
        Ok(pass(&body))
    }

    /// The package read.
    #[must_use]
    pub fn package(&self) -> &StreamedPackage<R> {
        &self.package
    }

    /// As [`WordStream::markdown`], the chunks holding nothing of the stream (the main
    /// part's reader holds the package's archive): they can outlive it and move to another
    /// thread.
    ///
    /// # Errors
    /// As [`WordStream::markdown`].
    pub fn markdown_owned(&self, chunk_chars: usize) -> Result<Chunks<'static>, WordStreamError>
    where
        R: 'static,
    {
        self.chunks(chunk_chars, Asks::default(), Ahead::default())
    }

    /// As [`WordStream::markdown_owned`], asking for the descriptions of the records `asks`
    /// names: each marker shown gives a request, right after the block that holds it
    /// ([`Chunks::next_piece`]), answered in any order ([`Chunks::supply`]) while the reading
    /// reads on within `ahead`. With nothing asked, no request comes and the text is
    /// [`WordStream::markdown_owned`]'s.
    ///
    /// # Errors
    /// As [`WordStream::markdown`].
    pub fn described(&self, chunk_chars: usize, asks: Asks, ahead: Ahead) -> Result<Chunks<'static>, WordStreamError>
    where
        R: 'static,
    {
        self.chunks(chunk_chars, asks, ahead)
    }

    fn chunks<'r>(&self, chunk_chars: usize, asks: Asks, ahead: Ahead) -> Result<Chunks<'r>, WordStreamError>
    where
        R: 'r,
    {
        let mut body = self.body()?;
        body.asks = asks;
        Ok(Chunks {
            body,
            buffer: String::new(),
            chars: 0,
            chunk_chars: chunk_chars.max(1),
            failed: false,
            queue: Queue::new(ahead),
            ended: false,
        })
    }

    fn body<'r>(&self) -> Result<Body<'r>, WordStreamError>
    where
        R: 'r,
    {
        let reader = self.package.reader(&self.side.main)?;
        let scan = ooxml_xml::scan_stream(reader, &self.package.limits().xml).map_err(|e| self.xml(e))?;
        let stories = Arc::new(Stories::read(&self.package, &self.side, self.comments)?);
        let mut reading = Reading::over(StreamSource::new(Arc::clone(&self.side), stories), View::Final);
        reading.ids = false;
        let mut body = Body::new(scan, reading, self.side.main.clone(), self.comments);
        body.table_hold = self.table_hold;
        Ok(body)
    }

    fn xml(&self, error: XmlError) -> WordStreamError {
        xml_error(&self.side.main, error)
    }
}

/// The main part's XML error, or its reader's as the package's.
fn xml_error(part: &str, error: XmlError) -> WordStreamError {
    match error {
        XmlError::Read { message, .. } => WordStreamError::Package(StreamError::Io(message)),
        error => WordStreamError::Xml {
            part: part.to_owned(),
            error,
        },
    }
}

fn pass(body: &Body<'_>) -> Pass {
    let found = body.source().found();
    Pass {
        pictures: found.0.clone(),
        embedded: found.1.clone(),
        counters: body.counters,
    }
}

/// What a reading yields next, its text taken in chunks.
fn text_or(piece: Option<Result<Piece, WordStreamError>>) -> Option<Result<String, WordStreamError>> {
    match piece? {
        Ok(Piece::Text(text)) => Some(Ok(text)),
        Ok(_) => None,
        Err(error) => Some(Err(error)),
    }
}

/// The body's Markdown in chunks of at most a given number of characters, read as they
/// are asked for; what the reading met, once it has ended ([`Chunks::pass`]). Asked for
/// descriptions ([`WordStream::described`]), its pieces ([`Chunks::next_piece`]) are text and
/// requests.
pub struct Chunks<'a> {
    body: Body<'a>,
    buffer: String,
    /// The characters in `buffer`.
    chars: usize,
    chunk_chars: usize,
    failed: bool,
    /// The pieces held for descriptions, and the requests in flight.
    queue: Queue,
    /// Whether the body is read to its end.
    ended: bool,
}

impl std::fmt::Debug for Chunks<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Chunks")
            .field("chunk_chars", &self.chunk_chars)
            .finish_non_exhaustive()
    }
}

impl Chunks<'_> {
    /// What the reading met so far (all of it once the chunks have ended).
    #[must_use]
    pub fn pass(&self) -> Pass {
        let mut pass = pass(&self.body);
        pass.counters.outstanding_peak = self.queue.outstanding_peak;
        pass.counters.held_peak = self.queue.held_peak;
        pass
    }

    /// The next piece: a request (the description of a marker just read, to answer in any
    /// order with [`Chunks::supply`]); a wait (a bound, or the end, is reached: nothing more
    /// comes until that request, the oldest outstanding, is answered; it comes again until
    /// then); or text, at most the chunk size, released in document order with the
    /// descriptions answered framed in. `None` at the end.
    pub fn next_piece(&mut self) -> Option<Result<Piece, WordStreamError>> {
        if self.failed {
            return None;
        }
        loop {
            if let Some(request) = self.queue.ask() {
                return Some(Ok(Piece::Request(request)));
            }
            self.chars += self.queue.release(&mut self.body, &mut self.buffer);
            if self.chars >= self.chunk_chars {
                return Some(Ok(Piece::Text(self.take())));
            }
            if self.queue.must_wait(self.ended) {
                if !self.buffer.is_empty() {
                    return Some(Ok(Piece::Text(self.take())));
                }
                return self.queue.oldest().map(|r| Ok(Piece::Wait(r)));
            }
            if self.ended {
                return (!self.buffer.is_empty()).then(|| Ok(Piece::Text(self.take())));
            }
            match self.body.next_text() {
                Ok(Some(text)) => {
                    let slots = self.body.take_slots();
                    if let Some(text) = self.queue.take(text, slots, &self.body) {
                        self.chars += text.chars().count();
                        self.buffer.push_str(&text);
                    }
                }
                Ok(None) => self.ended = true,
                Err(error) => {
                    self.failed = true;
                    return Some(Err(xml_error(self.body.part(), error)));
                }
            }
        }
    }

    /// The answer to the request for the description of `kind` `ordinal`: `None` or empty
    /// text, the marker alone; else the text, framed where it goes.
    ///
    /// # Errors
    /// [`SupplyError`]: no such request is outstanding, or it was answered.
    pub fn supply(&mut self, kind: Described, ordinal: usize, text: Option<&str>) -> Result<(), SupplyError> {
        self.queue.answer(kind, ordinal, text)
    }

    /// The first `chunk_chars` characters of the buffer, taken.
    fn take(&mut self) -> String {
        let cut = self
            .buffer
            .char_indices()
            .nth(self.chunk_chars)
            .map_or(self.buffer.len(), |(at, _)| at);
        let rest = self.buffer.split_off(cut);
        self.chars = self.chars.saturating_sub(self.chunk_chars);
        std::mem::replace(&mut self.buffer, rest)
    }
}

impl Iterator for Chunks<'_> {
    type Item = Result<String, WordStreamError>;

    /// The next chunk of text. A reading asked for descriptions ([`WordStream::described`])
    /// is read with [`Chunks::next_piece`]: here it ends at its first request.
    fn next(&mut self) -> Option<Self::Item> {
        text_or(self.next_piece())
    }
}
