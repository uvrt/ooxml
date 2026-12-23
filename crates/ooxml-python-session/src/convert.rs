//! Owns: a package read as Markdown where it lies, as Python reads it
//! (`ooxml_core.PackageStream`, `MarkdownChunks`, `PartReader`; the format libraries'
//! converters, `docx_agent.convert`, `pptx_agent.convert` and `xlsx_agent.convert`, are its
//! public face, reached through ooxml-edit): the kinds it reads (`docx`, a Word document's
//! body, through `ooxml_word_model::markdown::stream`; `pptx`, a deck's slides, through
//! `ooxml_tools_slides::read::stream`; `xlsx`, a workbook's sheets, through
//! `ooxml_tools_sheets::stream`), one handle for all; the package's source (a file by
//! path, a file descriptor read by position, or bytes Python holds, never copied), the limits
//! it is read within, the Markdown in chunks, the records of the pictures and embedded
//! objects met (a picture's joined with its part's description and digest; a deck's with its
//! slide, a workbook's with its sheet and anchor cell), the package's pictures described, a picture part prepared, a part streamed as it
//! is inflated; the refusals as `EncryptedDocumentError`, `NotAPackageError` (a Word
//! package's `NotAWordPackageError`, its subclass) and `PackageLimitError`.
//!
//! Every call is made with the interpreter released (`py.detach`); what a handle changes
//! (an iterator's place, the records of an ended reading) is behind a mutex, so a handle
//! can be shared by threads of a free-threaded interpreter.
//!
//! Descriptions of pictures and embedded objects (round 71's supply protocol): asked for, the
//! chunks give `DescriptionRequest`s between the text, answered with `supply` in any order;
//! Python makes the answers (the converters' `picture_text`, `embedded_text`). Asked for
//! the text before each marker (`before_chars`, round 72), each request also carries its
//! record as read so far and that text (`ooxml_base::supply::Before`). A Word table cell's
//! description is written in the cell or after the table as `cell_descriptions` says
//! (round 72); a deck's or workbook's reading has no picture in a table cell.
//!
//! Must not: read the package (the format streams and `ooxml_opc` do), call back into
//! Python, or bound the package's size beyond the limits it is given.

use crate::host::office_tables;
use crate::prepare::{prepare, PictureSource, PyPrepared};
use ooxml_base::supply::{
    Ahead, Asks, Before, CellDescriptions, Described, Piece, Request, SupplyError, MAX_BEFORE_CHARS,
};
use ooxml_base::Limits;
use ooxml_fonts::OfficeTables;
use ooxml_opc::{Media, Relationship, StreamError, StreamedPackage};
use ooxml_prepare::Options;
use ooxml_tools_sheets::stream as sheets;
use ooxml_tools_sheets::stream::{RepeatedRows, XlsxStream, XlsxStreamError};
use ooxml_tools_slides::read::stream as deck;
use ooxml_tools_slides::read::stream::{PptxStream, PptxStreamError};
use ooxml_word_model::markdown::stream as word;
use ooxml_word_model::markdown::stream::{WordStream, WordStreamError};
use ooxml_xml::XmlError;
use ooxml_zip::{InMemory, ReadAt};
use pyo3::exceptions::{PyKeyError, PyOSError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::pybacked::PyBackedBytes;
use pyo3::types::{PyBytes, PyDict, PyList};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, Read};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pyo3::create_exception!(
    ooxml_core,
    EncryptedDocumentError,
    PyValueError,
    "An encrypted (password-protected) file: remove the password and save it again."
);

pyo3::create_exception!(
    ooxml_core,
    NotAPackageError,
    PyValueError,
    "Not a package of the kind asked for: no ZIP archive, no OPC package, a legacy binary \
file (.doc, .ppt, .xls, .xlsb), or a package without that kind's main part."
);

pyo3::create_exception!(
    ooxml_core,
    NotAWordPackageError,
    NotAPackageError,
    "Not a Word package: no ZIP archive, no OPC package, a legacy binary file (.doc), or a \
package without a Word document's main part."
);

pyo3::create_exception!(
    ooxml_core,
    PackageLimitError,
    PyValueError,
    "A limit on untrusted input was exceeded: `limit` names the setting of `limits` to raise \
(None where no setting governs it), `value` its value, `what` what was over it."
);

/// Where a package's bytes lie: a file (by path, or a descriptor reopened) or bytes Python
/// holds.
enum Source {
    File(File),
    Bytes(InMemory<PyBackedBytes>),
}

impl ReadAt for Source {
    fn len(&self) -> io::Result<u64> {
        match self {
            Source::File(file) => ReadAt::len(file),
            Source::Bytes(bytes) => bytes.len(),
        }
    }

    fn read_at(&self, buf: &mut [u8], at: u64) -> io::Result<usize> {
        match self {
            Source::File(file) => ReadAt::read_at(file, buf, at),
            Source::Bytes(bytes) => bytes.read_at(buf, at),
        }
    }
}

/// The settings `limits` may name: each with what its refusal says (`StreamError::Limit`'s
/// and `XmlError::Limit`'s `what`).
const SETTINGS: [(&str, &str); 11] = [
    ("max_entries", "entries"),
    ("max_entry_size", "uncompressed size of an entry"),
    ("max_total_size", "uncompressed size of all entries"),
    ("max_ratio", "compression ratio of an entry"),
    ("ratio_floor", ""),
    ("max_depth", "element depth"),
    ("max_text_len", "text node length"),
    ("max_attribute_len", "attribute value length"),
    ("max_name_len", "name length"),
    ("max_attributes", "attributes on an element"),
    ("max_nodes", "nodes in a part"),
];

/// The setting that bounds what a refusal names; markup longer than a streamed part's
/// window may be is bounded by the text and attribute value lengths.
fn setting_of(what: &str) -> Option<&'static str> {
    if what == "markup length in a streamed part" {
        return Some("max_text_len");
    }
    SETTINGS
        .iter()
        .find(|(_, w)| !w.is_empty() && *w == what)
        .map(|(s, _)| *s)
}

/// The default limits with `given`'s settings (`SETTINGS`' names, each a non-negative int).
fn limits_of(given: Option<&Bound<'_, PyDict>>) -> PyResult<Limits> {
    let mut limits = Limits::default();
    let Some(given) = given else {
        return Ok(limits);
    };
    for (key, value) in given.iter() {
        let name: String = key.extract()?;
        let value: u64 = value.extract().map_err(|_| {
            PyValueError::new_err(format!("limits[{name:?}] must be a non-negative int, not {value:?}"))
        })?;
        let size = usize::try_from(value).unwrap_or(usize::MAX);
        let (zip, xml) = (&mut limits.zip, &mut limits.xml);
        match name.as_str() {
            "max_entries" => zip.max_entries = size,
            "max_entry_size" => zip.max_entry_size = value,
            "max_total_size" => zip.max_total_size = value,
            "max_ratio" => zip.max_ratio = value,
            "ratio_floor" => zip.ratio_floor = value,
            "max_depth" => xml.max_depth = size,
            "max_text_len" => xml.max_text_len = size,
            "max_attribute_len" => xml.max_attribute_len = size,
            "max_name_len" => xml.max_name_len = size,
            "max_attributes" => xml.max_attributes = size,
            "max_nodes" => xml.max_nodes = size,
            _ => {
                let names: Vec<&str> = SETTINGS.iter().map(|(s, _)| *s).collect();
                return Err(PyValueError::new_err(format!(
                    "limits has no setting {name:?}; the settings are {}",
                    names.join(", ")
                )));
            }
        }
    }
    Ok(limits)
}

fn limit_error(py: Python<'_>, message: String, what: &str, value: u64) -> PyErr {
    let error = PackageLimitError::new_err(message);
    let instance = error.value(py);
    let setting = setting_of(what);
    // Attributes on a fresh exception instance: setting them cannot fail but for memory.
    let _ = instance.setattr("limit", setting);
    let _ = instance.setattr("value", value);
    let _ = instance.setattr("what", what);
    error
}

/// The kinds of package a [`PyPackageStream`] reads, by the name the format libraries give.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Word,
    Deck,
    Sheets,
}

const KINDS: [(&str, Kind); 3] = [("docx", Kind::Word), ("pptx", Kind::Deck), ("xlsx", Kind::Sheets)];

impl Kind {
    fn named(name: &str) -> PyResult<Kind> {
        KINDS.iter().find(|(n, _)| *n == name).map(|(_, k)| *k).ok_or_else(|| {
            let names: Vec<String> = KINDS.iter().map(|(n, _)| format!("{n:?}")).collect();
            PyValueError::new_err(format!("kind must be one of {}, not {name:?}", names.join(", ")))
        })
    }

    fn name(self) -> &'static str {
        KINDS.iter().find(|(_, k)| *k == self).map_or("", |(n, _)| n)
    }

    /// The refusal of a file that is no package of this kind.
    fn not_a_package(self, message: String) -> PyErr {
        match self {
            Kind::Word => NotAWordPackageError::new_err(message),
            Kind::Deck | Kind::Sheets => NotAPackageError::new_err(message),
        }
    }
}

fn stream_error(py: Python<'_>, kind: Kind, error: &StreamError) -> PyErr {
    let message = error.to_string();
    match error {
        StreamError::Encrypted => EncryptedDocumentError::new_err(message),
        StreamError::LegacyBinary | StreamError::NotOpc(_) => kind.not_a_package(message),
        StreamError::Limit { what, limit } => limit_error(py, message, what, *limit),
        StreamError::Xml {
            error: XmlError::Limit { what, limit },
            ..
        } => limit_error(py, message, what, *limit as u64),
        StreamError::Io(_) => PyOSError::new_err(message),
        StreamError::NoPart(name) => PyKeyError::new_err(format!(
            "the package has no part {name:?}; part_names() lists its parts, media() its pictures"
        )),
        StreamError::Corrupt { .. }
        | StreamError::Unsupported(_)
        | StreamError::DuplicatePart(_)
        | StreamError::Xml { .. } => PyValueError::new_err(message),
    }
}

/// Why a reading of any kind failed.
#[derive(Debug)]
enum ReadError {
    Word(WordStreamError),
    Deck(PptxStreamError),
    Sheets(XlsxStreamError),
}

impl ReadError {
    fn to_py(&self, py: Python<'_>) -> PyErr {
        match self {
            ReadError::Word(WordStreamError::Package(error)) => stream_error(py, Kind::Word, error),
            ReadError::Word(error @ WordStreamError::NotWord(_)) => Kind::Word.not_a_package(error.to_string()),
            ReadError::Word(
                error @ WordStreamError::Xml {
                    error: XmlError::Limit { what, limit },
                    ..
                },
            ) => limit_error(py, error.to_string(), what, *limit as u64),
            ReadError::Word(error @ WordStreamError::Xml { .. }) => PyValueError::new_err(error.to_string()),
            ReadError::Deck(PptxStreamError::Package(error)) => stream_error(py, Kind::Deck, error),
            ReadError::Deck(error @ PptxStreamError::NotDeck(_)) => Kind::Deck.not_a_package(error.to_string()),
            ReadError::Deck(error @ PptxStreamError::Slide { .. }) => PyValueError::new_err(error.to_string()),
            ReadError::Sheets(XlsxStreamError::Package(error)) => stream_error(py, Kind::Sheets, error),
            ReadError::Sheets(error @ XlsxStreamError::NotWorkbook(_)) => Kind::Sheets.not_a_package(error.to_string()),
            ReadError::Sheets(error @ XlsxStreamError::Sheet { .. }) => PyValueError::new_err(error.to_string()),
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A package being read, of any kind.
enum Reader {
    Word(WordStream),
    Deck(PptxStream),
    Sheets(XlsxStream),
}

/// What a reader of a kind is opened with besides its package.
enum Opening {
    Word { comments: bool },
    Deck(Arc<OfficeTables>),
    Sheets,
}

impl Reader {
    fn open(source: Source, limits: &Limits, opening: Opening) -> Result<Reader, ReadError> {
        match opening {
            Opening::Word { comments } => StreamedPackage::open(source, limits)
                .map_err(WordStreamError::from)
                .and_then(WordStream::open)
                .map(|w| Reader::Word(w.with_comments(comments)))
                .map_err(ReadError::Word),
            Opening::Deck(office) => StreamedPackage::open(source, limits)
                .map_err(PptxStreamError::from)
                .and_then(|p| PptxStream::open(p, office))
                .map(Reader::Deck)
                .map_err(ReadError::Deck),
            Opening::Sheets => StreamedPackage::open(source, limits)
                .map_err(XlsxStreamError::from)
                .and_then(XlsxStream::open)
                .map(Reader::Sheets)
                .map_err(ReadError::Sheets),
        }
    }

    fn kind(&self) -> Kind {
        match self {
            Reader::Word(_) => Kind::Word,
            Reader::Deck(_) => Kind::Deck,
            Reader::Sheets(_) => Kind::Sheets,
        }
    }

    fn package(&self) -> &StreamedPackage {
        match self {
            Reader::Word(w) => w.package(),
            Reader::Deck(d) => d.package(),
            Reader::Sheets(s) => s.package(),
        }
    }

    fn main_part(&self) -> &str {
        match self {
            Reader::Word(w) => w.main_part(),
            Reader::Deck(d) => d.main_part(),
            Reader::Sheets(s) => s.main_part(),
        }
    }

    /// A reading to the end, its text discarded.
    fn pass(&self) -> Result<Pass, ReadError> {
        match self {
            Reader::Word(w) => w
                .write_markdown(&mut io::sink())
                .map(Pass::Word)
                .map_err(ReadError::Word),
            Reader::Deck(d) => d
                .write_markdown(&mut io::sink())
                .map(Pass::Deck)
                .map_err(ReadError::Deck),
            Reader::Sheets(s) => s
                .write_markdown(&mut io::sink())
                .map(Pass::Sheets)
                .map_err(ReadError::Sheets),
        }
    }

    /// The Markdown in chunks, asking for the descriptions `asks` names; with `before`, each
    /// request carrying that many characters before its marker; a Word table cell's
    /// description written as `cells` says (a deck's table cells and a workbook's cells
    /// never hold a picture: nothing changes there); a workbook's runs of identical rows as
    /// `repeated` says (the other kinds have none).
    fn described(
        &self,
        chunk_chars: usize,
        asks: Asks,
        ahead: Ahead,
        before: Option<usize>,
        cells: CellDescriptions,
        repeated: RepeatedRows,
    ) -> Result<Reading, ReadError> {
        Ok(match (self, before) {
            (Reader::Word(w), before) => {
                let chunks = w
                    .described(chunk_chars, asks, ahead)
                    .map_err(ReadError::Word)?
                    .with_cells(cells);
                Reading::Word(Box::new(match before {
                    Some(chars) => chunks.with_before(chars),
                    None => chunks,
                }))
            }
            (Reader::Deck(d), Some(chars)) => {
                Reading::Deck(Box::new(d.described(chunk_chars, asks, ahead).with_before(chars)))
            }
            (Reader::Deck(d), None) => Reading::Deck(Box::new(d.described(chunk_chars, asks, ahead))),
            (Reader::Sheets(s), before) => {
                let chunks = s.described(chunk_chars, asks, ahead, repeated);
                Reading::Sheets(Box::new(match before {
                    Some(chars) => chunks.with_before(chars),
                    None => chunks,
                }))
            }
        })
    }

    /// The external pictures the read parts link to (the main part's, each slide's, or each
    /// sheet's drawings'), each URI once, never fetched.
    fn external_pictures(&self) -> Result<Vec<Relationship>, Later> {
        let package = self.package();
        let sources: Vec<String> = match self {
            Reader::Word(w) => vec![w.main_part().to_owned()],
            Reader::Deck(d) => d.slide_parts().map(str::to_owned).collect(),
            Reader::Sheets(s) => s.drawing_parts().map_err(|e| Later::Read(ReadError::Sheets(e)))?,
        };
        let mut seen = HashSet::new();
        let mut links = Vec::new();
        for source in &sources {
            for link in package.image_links(source).map_err(Later::Stream)? {
                if link.external && seen.insert(link.target.clone()) {
                    links.push(link);
                }
            }
        }
        Ok(links)
    }
}

/// What a reading to its end met, of any kind.
#[derive(Clone)]
enum Pass {
    Word(word::Pass),
    Deck(deck::Pass),
    Sheets(sheets::Pass),
}

/// Where a record's format places it beyond its part: nowhere (a Word document), on a
/// slide, or on a sheet at an anchor cell (`None`: an absolute anchor).
enum Place<'a> {
    Nowhere,
    Slide(usize),
    Cell { sheet: &'a str, anchor: Option<&'a str> },
}

impl Place<'_> {
    fn set_on(&self, d: &Bound<'_, PyDict>) -> PyResult<()> {
        match self {
            Place::Nowhere => Ok(()),
            Place::Slide(slide) => d.set_item("slide", slide),
            Place::Cell { sheet, anchor } => {
                d.set_item("sheet", sheet)?;
                d.set_item("anchor", anchor)
            }
        }
    }
}

/// A picture record's fields, whichever kind met it.
struct Pic<'a> {
    ordinal: usize,
    offset: Option<usize>,
    target: &'a str,
    rel_id: &'a Option<String>,
    source_part: &'a str,
    alt: &'a str,
    title: &'a Option<String>,
    size_emu: Option<(i64, i64)>,
    size_px: Option<(i64, i64)>,
    external: bool,
    caption: Option<&'a str>,
    heading: &'a Option<String>,
    place: Place<'a>,
}

/// An embedded object record's fields, whichever kind met it.
struct Emb<'a> {
    ordinal: usize,
    offset: Option<usize>,
    prog_id: &'a str,
    target: &'a str,
    rel_id: &'a Option<String>,
    source_part: &'a str,
    external: bool,
    heading: &'a Option<String>,
    place: Place<'a>,
}

impl Pass {
    fn pictures(&self) -> Vec<Pic<'_>> {
        match self {
            Pass::Word(pass) => pass
                .pictures
                .iter()
                .map(|p| Pic {
                    ordinal: p.ordinal,
                    offset: p.offset,
                    target: &p.target,
                    rel_id: &p.rel_id,
                    source_part: &p.source_part,
                    alt: &p.alt,
                    title: &p.title,
                    size_emu: p.size_emu,
                    size_px: p.size_px,
                    external: p.external,
                    caption: p.caption.as_deref(),
                    heading: &p.heading,
                    place: Place::Nowhere,
                })
                .collect(),
            Pass::Deck(pass) => pass
                .pictures
                .iter()
                .map(|p| Pic {
                    ordinal: p.ordinal,
                    offset: p.offset,
                    target: &p.target,
                    rel_id: &p.rel_id,
                    source_part: &p.source_part,
                    alt: &p.alt,
                    title: &p.title,
                    size_emu: p.size_emu,
                    size_px: p.size_px,
                    external: p.external,
                    caption: None,
                    heading: &p.heading,
                    place: Place::Slide(p.slide),
                })
                .collect(),
            Pass::Sheets(pass) => pass
                .pictures
                .iter()
                .map(|p| Pic {
                    ordinal: p.ordinal,
                    offset: p.offset,
                    target: &p.target,
                    rel_id: &p.rel_id,
                    source_part: &p.source_part,
                    alt: &p.alt,
                    title: &p.title,
                    size_emu: p.size_emu,
                    size_px: p.size_px,
                    external: p.external,
                    caption: None,
                    heading: &p.heading,
                    place: Place::Cell {
                        sheet: &p.sheet,
                        anchor: p.anchor.as_deref(),
                    },
                })
                .collect(),
        }
    }

    fn embedded(&self) -> Vec<Emb<'_>> {
        match self {
            Pass::Word(pass) => pass
                .embedded
                .iter()
                .map(|e| Emb {
                    ordinal: e.ordinal,
                    offset: e.offset,
                    prog_id: &e.prog_id,
                    target: &e.target,
                    rel_id: &e.rel_id,
                    source_part: &e.source_part,
                    external: e.external,
                    heading: &e.heading,
                    place: Place::Nowhere,
                })
                .collect(),
            Pass::Deck(pass) => pass
                .embedded
                .iter()
                .map(|e| Emb {
                    ordinal: e.ordinal,
                    offset: e.offset,
                    prog_id: &e.prog_id,
                    target: &e.target,
                    rel_id: &e.rel_id,
                    source_part: &e.source_part,
                    external: e.external,
                    heading: &e.heading,
                    place: Place::Slide(e.slide),
                })
                .collect(),
            // a sheet shows no embedded object (ooxml_tools_sheets::stream)
            Pass::Sheets(_) => Vec::new(),
        }
    }

    fn counters<'py>(&self, py: Python<'py>) -> PyResult<Bound<'py, PyDict>> {
        let d = PyDict::new(py);
        match self {
            Pass::Word(pass) => {
                let c = pass.counters;
                d.set_item("window_peak", c.window_peak)?;
                d.set_item("largest_block", c.largest_block)?;
                d.set_item("code_held", c.code_held)?;
                d.set_item("paragraphs", c.paragraphs)?;
                d.set_item("pictures", c.pictures)?;
                d.set_item("outstanding_peak", c.outstanding_peak)?;
                d.set_item("held_peak", c.held_peak)?;
            }
            Pass::Deck(pass) => {
                let c = pass.counters;
                d.set_item("slides", c.slides)?;
                d.set_item("copies", c.copies)?;
                d.set_item("largest_slide", c.largest_slide)?;
                d.set_item("outstanding_peak", c.outstanding_peak)?;
                d.set_item("held_peak", c.held_peak)?;
            }
            Pass::Sheets(pass) => {
                let c = pass.counters;
                d.set_item("sheets", c.sheets)?;
                d.set_item("rows", c.rows)?;
                d.set_item("rows_repeated", c.rows_repeated)?;
                d.set_item("tables_widened", c.tables_widened)?;
                d.set_item("formulas_unsaved", c.formulas_unsaved)?;
                d.set_item("largest_piece", c.largest_piece)?;
                d.set_item("outstanding_peak", c.outstanding_peak)?;
                d.set_item("held_peak", c.held_peak)?;
            }
        }
        Ok(d)
    }
}

/// A reading's chunks, of any kind.
enum Reading {
    // boxed: each reading's state is hundreds of bytes, and of very different sizes
    Word(Box<word::Chunks<'static>>),
    Deck(Box<deck::Chunks>),
    Sheets(Box<sheets::Chunks>),
}

impl Reading {
    fn next_piece(&mut self) -> Option<Result<Piece, ReadError>> {
        match self {
            Reading::Word(c) => c.next_piece().map(|r| r.map_err(ReadError::Word)),
            Reading::Deck(c) => c.next_piece().map(|r| r.map_err(ReadError::Deck)),
            Reading::Sheets(c) => c.next_piece().map(|r| r.map_err(ReadError::Sheets)),
        }
    }

    fn pass(&self) -> Pass {
        match self {
            Reading::Word(c) => Pass::Word(c.pass()),
            Reading::Deck(c) => Pass::Deck(c.pass()),
            Reading::Sheets(c) => Pass::Sheets(c.pass()),
        }
    }

    /// The record of `kind` `ordinal` as read so far (its offset `None`), alone in a pass.
    fn record(&self, kind: Described, ordinal: usize) -> Option<Pass> {
        Some(match (self, kind) {
            (Reading::Word(c), Described::Picture) => Pass::Word(word::Pass {
                pictures: vec![c.picture(ordinal)?],
                ..word::Pass::default()
            }),
            (Reading::Word(c), Described::Embedded) => Pass::Word(word::Pass {
                embedded: vec![c.embedded(ordinal)?],
                ..word::Pass::default()
            }),
            (Reading::Deck(c), Described::Picture) => Pass::Deck(deck::Pass {
                pictures: vec![c.picture(ordinal)?],
                ..deck::Pass::default()
            }),
            (Reading::Deck(c), Described::Embedded) => Pass::Deck(deck::Pass {
                embedded: vec![c.embedded(ordinal)?],
                ..deck::Pass::default()
            }),
            (Reading::Sheets(c), Described::Picture) => Pass::Sheets(sheets::Pass {
                pictures: vec![c.picture(ordinal)?],
                ..sheets::Pass::default()
            }),
            (Reading::Sheets(_), Described::Embedded) => return None,
        })
    }

    fn supply(&mut self, kind: Described, ordinal: usize, text: Option<&str>) -> Result<(), SupplyError> {
        match self {
            Reading::Word(c) => c.supply(kind, ordinal, text),
            Reading::Deck(c) => c.supply(kind, ordinal, text),
            Reading::Sheets(c) => c.supply(kind, ordinal, text),
        }
    }
}

/// A package read where it lies (`ooxml_core.PackageStream`), of the kind named when it is
/// opened by [`PyPackageStream::from_path`], [`PyPackageStream::from_bytes`] or
/// [`PyPackageStream::from_fd`]: `docx` (a Word document's body), `pptx` (a deck's slides) or
/// `xlsx` (a workbook's sheets).
#[pyclass(frozen, name = "PackageStream", module = "ooxml_core")]
pub struct PyPackageStream {
    stream: Arc<Reader>,
    /// What the last reading to its end met.
    pass: Arc<Mutex<Option<Pass>>>,
}

/// Threads of a free-threaded interpreter share the handles: what they hold must be.
const _: () = {
    const fn shared<T: Send + Sync>() {}
    shared::<Reader>();
    shared::<Pass>();
    const fn sent<T: Send>() {}
    sent::<Reading>();
};

impl PyPackageStream {
    fn open(
        py: Python<'_>,
        kind: &str,
        source: impl FnOnce() -> io::Result<Source> + Send,
        limits: Option<&Bound<'_, PyDict>>,
        comments: bool,
    ) -> PyResult<Self> {
        let limits = limits_of(limits)?;
        let kind = Kind::named(kind)?;
        let opening = match kind {
            Kind::Word => Opening::Word { comments },
            Kind::Deck | Kind::Sheets if comments => {
                return Err(PyValueError::new_err(format!(
                    "comments are listed for kind \"docx\" only; open a {:?} package without them",
                    kind.name()
                )))
            }
            Kind::Deck => Opening::Deck(office_tables(py)?),
            // a workbook's values are shown as text: no font's measures are needed
            Kind::Sheets => Opening::Sheets,
        };
        let opened = py.detach(move || match source() {
            Ok(source) => Reader::open(source, &limits, opening).map_err(Later::Read),
            Err(error) => Err(Later::Stream(StreamError::Io(error.to_string()))),
        });
        let stream = opened.map_err(|later| later.into_py(py, kind))?;
        Ok(PyPackageStream {
            stream: Arc::new(stream),
            pass: Arc::new(Mutex::new(None)),
        })
    }

    /// What a reading to the end meets: the last one's, else one read now, its Markdown
    /// discarded.
    fn pass(&self, py: Python<'_>) -> PyResult<Pass> {
        if let Some(pass) = lock(&self.pass).clone() {
            return Ok(pass);
        }
        let pass = py.detach(|| self.stream.pass()).map_err(|e| e.to_py(py))?;
        *lock(&self.pass) = Some(pass.clone());
        Ok(pass)
    }

    fn stream_error(&self, py: Python<'_>, error: &StreamError) -> PyErr {
        stream_error(py, self.stream.kind(), error)
    }
}

/// An error made while detached, made a Python one once attached again.
enum Later {
    Stream(StreamError),
    Read(ReadError),
}

impl Later {
    fn into_py(self, py: Python<'_>, kind: Kind) -> PyErr {
        match self {
            Later::Stream(error) => stream_error(py, kind, &error),
            Later::Read(error) => error.to_py(py),
        }
    }
}

/// A digest as lower-case hex.
fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn picture<'py>(py: Python<'py>, p: &Pic<'_>, part: Option<&Media>) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("ordinal", p.ordinal)?;
    d.set_item("offset", p.offset)?;
    d.set_item("target", p.target)?;
    d.set_item("rel_id", p.rel_id)?;
    d.set_item("source_part", p.source_part)?;
    d.set_item("alt", p.alt)?;
    d.set_item("title", p.title)?;
    d.set_item("size_emu", p.size_emu)?;
    d.set_item("size_px", p.size_px)?;
    d.set_item("external", p.external)?;
    d.set_item("sha256", part.and_then(|m| m.sha256.as_ref()).map(hex))?;
    d.set_item("pixels", part.and_then(|m| m.pixels))?;
    d.set_item("format", part.and_then(|m| m.format).map(|f| f.name()))?;
    d.set_item("content_type", part.and_then(|m| m.content_type.as_deref()))?;
    d.set_item("caption", p.caption)?;
    d.set_item("heading", p.heading)?;
    p.place.set_on(&d)?;
    Ok(d)
}

fn embedded<'py>(py: Python<'py>, e: &Emb<'_>, sha256: Option<&[u8; 32]>) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("ordinal", e.ordinal)?;
    d.set_item("offset", e.offset)?;
    d.set_item("prog_id", e.prog_id)?;
    d.set_item("target", e.target)?;
    d.set_item("rel_id", e.rel_id)?;
    d.set_item("source_part", e.source_part)?;
    d.set_item("external", e.external)?;
    d.set_item("sha256", sha256.map(hex))?;
    d.set_item("heading", e.heading)?;
    e.place.set_on(&d)?;
    Ok(d)
}

fn media<'py>(py: Python<'py>, m: &Media) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("part", &m.part)?;
    d.set_item("target", &m.part)?;
    d.set_item("content_type", &m.content_type)?;
    d.set_item("compressed_size", m.compressed_size)?;
    d.set_item("size", m.size)?;
    d.set_item("pixels", m.pixels)?;
    d.set_item("format", m.format.map(|f| f.name()))?;
    d.set_item("sha256", m.sha256.as_ref().map(hex))?;
    d.set_item("external", false)?;
    Ok(d)
}

#[pymethods]
impl PyPackageStream {
    /// The package of kind `kind` (`docx`, `pptx` or `xlsx`) in the file at `path`, read by position
    /// as asked for; with `comments` (`docx` only), its reading lists the comments after the
    /// other stories (off by default).
    #[staticmethod]
    #[pyo3(signature = (path, kind, limits=None, comments=false))]
    fn from_path(
        py: Python<'_>,
        path: std::path::PathBuf,
        kind: &str,
        limits: Option<&Bound<'_, PyDict>>,
        comments: bool,
    ) -> PyResult<Self> {
        PyPackageStream::open(py, kind, move || File::open(path).map(Source::File), limits, comments)
    }

    /// The package in `data`, read where Python holds it (not copied); `kind` and `comments`
    /// as [`PyPackageStream::from_path`]'s.
    #[staticmethod]
    #[pyo3(signature = (data, kind, limits=None, comments=false))]
    fn from_bytes(
        py: Python<'_>,
        data: PyBackedBytes,
        kind: &str,
        limits: Option<&Bound<'_, PyDict>>,
        comments: bool,
    ) -> PyResult<Self> {
        PyPackageStream::open(py, kind, move || Ok(Source::Bytes(InMemory(data))), limits, comments)
    }

    /// The package in the open file `fd`, reopened (`/dev/fd/<fd>`: a descriptor of its
    /// own, read by position, so the caller's position and descriptor are left as they
    /// are); `kind` and `comments` as [`PyPackageStream::from_path`]'s. Unix only: elsewhere
    /// an `OSError` (ooxml-edit's `open_stream` reads such a file whole instead).
    #[staticmethod]
    #[pyo3(signature = (fd, kind, limits=None, comments=false))]
    fn from_fd(
        py: Python<'_>,
        fd: u32,
        kind: &str,
        limits: Option<&Bound<'_, PyDict>>,
        comments: bool,
    ) -> PyResult<Self> {
        if !cfg!(unix) {
            return Err(PyOSError::new_err("a file descriptor is read on Unix only"));
        }
        PyPackageStream::open(
            py,
            kind,
            move || File::open(format!("/dev/fd/{fd}")).map(Source::File),
            limits,
            comments,
        )
    }

    /// The kind read: `docx`, `pptx` or `xlsx`.
    #[getter]
    fn kind(&self) -> &'static str {
        self.stream.kind().name()
    }

    /// The main part's name.
    #[getter]
    fn main_part(&self) -> &str {
        self.stream.main_part()
    }

    /// The package's part names, in archive order.
    fn part_names(&self) -> Vec<String> {
        self.stream.package().part_names().to_vec()
    }

    /// The Markdown in chunks of at most `chunk_chars` characters (at least 1); with
    /// `pictures` or `embedded`, a `DescriptionRequest` for each of their markers shown,
    /// at most `ahead` outstanding and `max_held_bytes` of text held behind the oldest; with
    /// `before_chars` (at most 65,536), each carrying its record as read so far and the
    /// last `before_chars` characters of the Markdown before its marker, written without
    /// descriptions; `cell_descriptions` (`inline`, `after_table`, `auto`) says where the
    /// description of a marker in a Word table cell is written; `repeated_rows` (`all`,
    /// `once`) how a workbook's runs of identical rows are written (`once` for kind `xlsx`
    /// only).
    #[pyo3(signature = (chunk_chars, pictures=false, embedded=false, ahead=64, max_held_bytes=8 << 20, before_chars=None, cell_descriptions="inline", repeated_rows="all"))]
    #[allow(clippy::too_many_arguments)]
    fn markdown(
        &self,
        py: Python<'_>,
        chunk_chars: usize,
        pictures: bool,
        embedded: bool,
        ahead: usize,
        max_held_bytes: usize,
        before_chars: Option<usize>,
        cell_descriptions: &str,
        repeated_rows: &str,
    ) -> PyResult<PyMarkdownChunks> {
        if ahead < 1 {
            return Err(PyValueError::new_err(format!("ahead must be at least 1, not {ahead}")));
        }
        if let Some(chars) = before_chars.filter(|c| *c > MAX_BEFORE_CHARS) {
            return Err(PyValueError::new_err(format!(
                "before_chars is at most {MAX_BEFORE_CHARS} characters, not {chars}: send {MAX_BEFORE_CHARS} or fewer"
            )));
        }
        let Some(cells) = CellDescriptions::named(cell_descriptions) else {
            return Err(PyValueError::new_err(format!(
                "cell_descriptions is one of {}, not {cell_descriptions:?}",
                CellDescriptions::NAMES.map(|n| format!("{n:?}")).join(", ")
            )));
        };
        let Some(repeated) = RepeatedRows::named(repeated_rows) else {
            return Err(PyValueError::new_err(format!(
                "repeated_rows is one of {}, not {repeated_rows:?}",
                RepeatedRows::NAMES.map(|n| format!("{n:?}")).join(", ")
            )));
        };
        let kind = self.stream.kind();
        if repeated == RepeatedRows::Once && kind != Kind::Sheets {
            return Err(PyValueError::new_err(format!(
                "repeated_rows=\"once\" is for kind \"xlsx\" only; read a {:?} package without it",
                kind.name()
            )));
        }
        let asks = Asks { pictures, embedded };
        let ahead = Ahead {
            requests: ahead,
            held_bytes: max_held_bytes,
        };
        let chunks = py
            .detach(|| {
                self.stream
                    .described(chunk_chars, asks, ahead, before_chars, cells, repeated)
            })
            .map_err(|e| e.to_py(py))?;
        Ok(PyMarkdownChunks {
            chunks: Mutex::new(Some(chunks)),
            pass: Arc::clone(&self.pass),
            stream: Arc::clone(&self.stream),
        })
    }

    /// The pictures met, in the order of their markers, as dicts: each joined with its
    /// part's description (pixels, format, content type) and, with `hash`, its SHA-256
    /// digest (the parts hashed in archive order on the first call, kept after); a deck's
    /// with its slide, a workbook's with its sheet and anchor cell.
    #[pyo3(signature = (hash=true))]
    fn pictures<'py>(&self, py: Python<'py>, hash: bool) -> PyResult<Bound<'py, PyList>> {
        let pass = self.pass(py)?;
        let pictures = pass.pictures();
        let package = self.stream.package();
        let parts = pictures.iter().filter(|p| !p.external).map(|p| p.target);
        let described = py
            .detach(|| package.describe(parts, hash))
            .map_err(|e| self.stream_error(py, &e))?;
        let by_part: HashMap<&str, &Media> = described.iter().map(|m| (m.part.as_str(), m)).collect();
        let items = pictures
            .iter()
            .map(|p| picture(py, p, by_part.get(p.target).copied().filter(|_| !p.external)))
            .collect::<PyResult<Vec<_>>>()?;
        PyList::new(py, items)
    }

    /// The embedded objects met, in the order of their markers, as dicts; with `hash`, each
    /// embedded part's SHA-256 digest (kept after the first call).
    #[pyo3(signature = (hash=true))]
    fn embedded<'py>(&self, py: Python<'py>, hash: bool) -> PyResult<Bound<'py, PyList>> {
        let pass = self.pass(py)?;
        let objects = pass.embedded();
        let package = self.stream.package();
        let digests = py
            .detach(|| {
                objects
                    .iter()
                    .map(|e| {
                        if hash && !e.external {
                            package.digest(e.target)
                        } else {
                            Ok(None)
                        }
                    })
                    .collect::<Result<Vec<_>, StreamError>>()
            })
            .map_err(|e| self.stream_error(py, &e))?;
        let items = objects
            .iter()
            .zip(&digests)
            .map(|(e, digest)| embedded(py, e, digest.as_ref()))
            .collect::<PyResult<Vec<_>>>()?;
        PyList::new(py, items)
    }

    /// What the last reading to its end held at most, as a dict (`None` before one ended).
    fn counters<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyDict>>> {
        let pass = lock(&self.pass).clone();
        pass.map(|p| p.counters(py)).transpose()
    }

    /// The package's pictures (parts declared `image/...`) described without decoding them,
    /// in archive order, with `hash` each with its SHA-256 digest (kept after the first
    /// call); then the external pictures the main part (a deck: its slides; a workbook: its
    /// sheets' drawings) links to, each
    /// URI once, never fetched.
    #[pyo3(signature = (hash=true))]
    fn media<'py>(&self, py: Python<'py>, hash: bool) -> PyResult<Bound<'py, PyList>> {
        let package = self.stream.package();
        let read = py.detach(|| {
            let parts = package.media_parts(hash).map_err(Later::Stream)?;
            Ok::<_, Later>((parts, self.stream.external_pictures()?))
        });
        let (parts, links) = read.map_err(|e| e.into_py(py, self.stream.kind()))?;
        let mut items = parts.iter().map(|m| media(py, m)).collect::<PyResult<Vec<_>>>()?;
        for link in &links {
            let d = PyDict::new(py);
            d.set_item("part", py.None())?;
            d.set_item("target", &link.target)?;
            d.set_item("content_type", py.None())?;
            d.set_item("compressed_size", py.None())?;
            d.set_item("size", py.None())?;
            d.set_item("pixels", py.None())?;
            d.set_item("format", py.None())?;
            d.set_item("sha256", py.None())?;
            d.set_item("external", true)?;
            items.push(d);
        }
        PyList::new(py, items)
    }

    /// The picture part `part` prepared for a vision model (`crate::prepare`): its overview
    /// made now, its tiles planned; ooxml-edit's `Converter.prepare` checks the arguments.
    #[pyo3(signature = (part, max_side, tile, min_shrink, overlap, formats, quality, max_tiles, min_detail))]
    #[allow(clippy::too_many_arguments)]
    fn prepare(
        &self,
        py: Python<'_>,
        part: &str,
        max_side: u32,
        tile: u32,
        min_shrink: f64,
        overlap: u32,
        formats: Vec<String>,
        quality: u8,
        max_tiles: u32,
        min_detail: Option<f64>,
    ) -> PyResult<PyPrepared> {
        if self.stream.package().entry(part).is_none() {
            return Err(self.stream_error(py, &StreamError::NoPart(part.to_owned())));
        }
        let options = Options {
            max_side,
            tile,
            min_shrink,
            overlap,
            formats,
            quality,
            max_tiles,
            min_detail,
            ..Options::default()
        };
        let source = PackagePicture {
            stream: Arc::clone(&self.stream),
            part: part.to_owned(),
        };
        prepare(py, Arc::new(source), options)
    }

    /// A reader of the part `name`, inflating it as it is read.
    fn open_part(&self, py: Python<'_>, name: &str) -> PyResult<PyPartReader> {
        let package = self.stream.package();
        let size = package.entry(name).map(|m| m.size);
        let reader = py
            .detach(|| package.reader(name))
            .map_err(|e| self.stream_error(py, &e))?;
        Ok(PyPartReader {
            reader: Mutex::new(Some(reader)),
            size,
            kind: self.stream.kind(),
        })
    }
}

/// A part of a package read again for each pass of `prepare` (crate::prepare).
struct PackagePicture {
    stream: Arc<Reader>,
    part: String,
}

impl PictureSource for PackagePicture {
    fn open(&self) -> io::Result<Box<dyn Read + Send>> {
        let reader = self.stream.package().reader(&self.part);
        Ok(Box::new(reader.map_err(io::Error::other)?))
    }

    fn read_error(&self, py: Python<'_>, error: io::Error) -> PyErr {
        stream_error(py, self.stream.kind(), &StreamError::read_error(error))
    }
}

/// A description asked for (`ooxml_core.DescriptionRequest`): the marker of picture or
/// embedded object `ordinal` was read; `waiting`, the reading waits for its answer. Asked
/// for the text before markers, a request (not a wait) also carries the record, the text
/// and the marker's offset in it.
#[pyclass(frozen, name = "DescriptionRequest", module = "ooxml_core", get_all)]
pub struct PyDescriptionRequest {
    /// `picture` or `embedded`.
    kind: &'static str,
    /// Its ordinal among the records of its kind, from 1.
    ordinal: usize,
    /// `block` (written after the block holding the marker), `cell` (inline in a table
    /// cell; with `cell_descriptions="auto"`, after the table where the answer is more than
    /// a line) or `after_table` (of a table cell's marker, written after the table, a note
    /// the cell points to).
    context: &'static str,
    /// Whether the reading waits on it: nothing more comes until it is answered.
    waiting: bool,
    /// The record as read so far (a dict as `pictures()` or `embedded()` gives it, its
    /// offset `None`, a picture's part described but not hashed); the converters give their
    /// record type.
    record: Option<Py<PyAny>>,
    /// The last characters (at most `before_chars`) of the Markdown before the marker,
    /// written without descriptions.
    before: Option<String>,
    /// Where the marker starts in that Markdown, in characters.
    plain_offset: Option<usize>,
}

#[pymethods]
impl PyDescriptionRequest {
    /// The same request with `record` as its record (the converters give their record
    /// type).
    fn with_record(&self, record: Py<PyAny>) -> PyDescriptionRequest {
        PyDescriptionRequest {
            kind: self.kind,
            ordinal: self.ordinal,
            context: self.context,
            waiting: self.waiting,
            record: Some(record),
            before: self.before.clone(),
            plain_offset: self.plain_offset,
        }
    }

    fn __repr__(&self) -> String {
        format!(
            "DescriptionRequest(kind={:?}, ordinal={}, context={:?}, waiting={})",
            self.kind,
            self.ordinal,
            self.context,
            if self.waiting { "True" } else { "False" }
        )
    }
}

fn request(r: Request, waiting: bool) -> PyDescriptionRequest {
    PyDescriptionRequest {
        kind: r.kind.name(),
        ordinal: r.ordinal,
        context: r.context.name(),
        waiting,
        record: None,
        before: None,
        plain_offset: None,
    }
}

/// A request carrying the text before its marker and its record (`record`, alone in a
/// pass; `part`, a picture's part described).
fn request_before(
    py: Python<'_>,
    r: Request,
    before: Before,
    record: Option<&Pass>,
    part: Option<&Media>,
) -> PyResult<PyDescriptionRequest> {
    let record = match (record, r.kind) {
        (Some(pass), Described::Picture) => pass.pictures().first().map(|p| picture(py, p, part)).transpose()?,
        (Some(pass), Described::Embedded) => pass.embedded().first().map(|e| embedded(py, e, None)).transpose()?,
        (None, _) => None,
    };
    Ok(PyDescriptionRequest {
        record: record.map(|d| d.into_any().unbind()),
        before: Some(before.text),
        plain_offset: Some(before.plain_offset),
        ..request(r, false)
    })
}

/// The body's Markdown, a chunk at a time (`ooxml_core.MarkdownChunks`), with the requests
/// for the descriptions asked for between; at its end the reading's records are kept by its
/// stream. Threads may share it: each chunk is handed out once. Re-entry is refused by its
/// reader (the converter's generator).
#[pyclass(frozen, name = "MarkdownChunks", module = "ooxml_core")]
pub struct PyMarkdownChunks {
    chunks: Mutex<Option<Reading>>,
    pass: Arc<Mutex<Option<Pass>>>,
    /// The package read, to describe a picture's part for a request carrying its record.
    stream: Arc<Reader>,
}

#[pymethods]
impl PyMarkdownChunks {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        let (next, record) = py.detach(|| {
            let mut held = lock(&self.chunks);
            let Some(chunks) = held.as_mut() else {
                return (None, None);
            };
            let next = chunks.next_piece();
            // the record of a request carrying the text before it, a picture's part described
            // (not hashed; a part whose header cannot be read is described as nothing)
            let record = match &next {
                Some(Ok(Piece::Request(r, Some(_)))) => chunks.record(r.kind, r.ordinal).map(|pass| {
                    let part = pass
                        .pictures()
                        .first()
                        .filter(|p| !p.external)
                        .and_then(|p| self.stream.package().describe([p.target], false).ok())
                        .and_then(|mut d| d.pop());
                    (pass, part)
                }),
                _ => None,
            };
            if next.is_none() {
                *lock(&self.pass) = Some(chunks.pass());
                *held = None;
            }
            if matches!(next, Some(Err(_))) {
                *held = None;
            }
            (next, record)
        });
        match next {
            None => Ok(None),
            Some(Ok(Piece::Text(text))) => Ok(Some(text.into_pyobject(py)?.into_any())),
            Some(Ok(Piece::Request(r, None))) => Ok(Some(Bound::new(py, request(r, false))?.into_any())),
            Some(Ok(Piece::Request(r, Some(before)))) => {
                let (pass, part) = record.map_or((None, None), |(pass, part)| (Some(pass), part));
                let made = request_before(py, r, before, pass.as_ref(), part.as_ref())?;
                Ok(Some(Bound::new(py, made)?.into_any()))
            }
            Some(Ok(Piece::Wait(r))) => Ok(Some(Bound::new(py, request(r, true))?.into_any())),
            Some(Err(error)) => Err(error.to_py(py)),
        }
    }

    /// The answer to the request for `kind` (`picture` or `embedded`) `ordinal`: a str
    /// (Markdown, framed where it goes) or None (the marker alone); requests are answered in
    /// any order, each once.
    fn supply(&self, py: Python<'_>, kind: &str, ordinal: usize, value: &Bound<'_, PyAny>) -> PyResult<()> {
        let kind = match kind {
            "picture" => Described::Picture,
            "embedded" => Described::Embedded,
            _ => {
                return Err(PyValueError::new_err(format!(
                    "kind must be 'picture' or 'embedded', not {kind:?}"
                )))
            }
        };
        let text: Option<String> = if value.is_none() {
            None
        } else {
            Some(value.extract().map_err(|_| {
                let given = value
                    .get_type()
                    .name()
                    .map_or_else(|_| "?".to_owned(), |n| n.to_string());
                PyTypeError::new_err(format!(
                    "the description of {} {ordinal} must be a str or None, not {given}",
                    kind.name()
                ))
            })?)
        };
        let answered = py.detach(|| -> PyResult<_> {
            let mut held = lock(&self.chunks);
            let Some(chunks) = held.as_mut() else {
                return Err(PyValueError::new_err(
                    "the Markdown chunks have ended: nothing is asked for",
                ));
            };
            Ok(chunks.supply(kind, ordinal, text.as_deref()))
        })?;
        answered.map_err(|e| PyValueError::new_err(e.to_string()))
    }
}

/// A part's bytes as they are inflated (`ooxml_core.PartReader`), its CRC-32 checked at
/// its end.
#[pyclass(frozen, name = "PartReader", module = "ooxml_core")]
pub struct PyPartReader {
    reader: Mutex<Option<ooxml_opc::PartReader>>,
    size: Option<u64>,
    /// The kind of the package it reads (what its refusals name).
    kind: Kind,
}

#[pymethods]
impl PyPartReader {
    /// The part's size, uncompressed.
    #[getter]
    fn size(&self) -> Option<u64> {
        self.size
    }

    /// At most `n` bytes (all that is left where `n` is negative); empty at the end.
    #[pyo3(signature = (n=-1))]
    fn read<'py>(&self, py: Python<'py>, n: i64) -> PyResult<Bound<'py, PyBytes>> {
        let read = py.detach(|| -> Option<io::Result<Vec<u8>>> {
            let mut held = lock(&self.reader);
            let reader = held.as_mut()?;
            let mut out = Vec::new();
            let read = match u64::try_from(n) {
                Ok(n) => reader.by_ref().take(n).read_to_end(&mut out),
                Err(_) => reader.read_to_end(&mut out),
            };
            Some(read.map(|_| out))
        });
        match read {
            None => Err(PyValueError::new_err("read from a closed part reader")),
            Some(Ok(bytes)) => Ok(PyBytes::new(py, &bytes)),
            Some(Err(error)) => Err(stream_error(py, self.kind, &StreamError::read_error(error))),
        }
    }

    /// Let the part's reader go.
    fn close(&self) {
        *lock(&self.reader) = None;
    }
}
