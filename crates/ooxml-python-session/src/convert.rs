//! Owns: a Word package read as Markdown where it lies, as Python reads it
//! (`ooxml_core.WordStream`, `MarkdownChunks`, `PartReader`; docx-agent's
//! `docx_agent.convert` is its public face): the package's source (a file by path, a file
//! descriptor read by position, or bytes Python holds, never copied), the limits it is read
//! within, the body's Markdown in chunks, the records of the pictures and embedded objects
//! met (a picture's joined with its part's description and digest), the package's pictures
//! described, a part streamed as it is inflated; the refusals
//! as `EncryptedDocumentError`, `NotAWordPackageError` and `PackageLimitError`.
//!
//! Every call is made with the interpreter released (`py.detach`); what a handle changes
//! (an iterator's place, the records of an ended reading) is behind a mutex, so a handle
//! can be shared by threads of a free-threaded interpreter.
//!
//! Descriptions of pictures and embedded objects (round 71's supply protocol): asked for, the
//! chunks give `DescriptionRequest`s between the text, answered with `supply` in any order;
//! Python makes the answers (docx-agent's `picture_text`, `embedded_text`).
//!
//! Must not: read the package (`ooxml_word_model::markdown::stream` and `ooxml_opc` do),
//! call back into Python, or bound the package's size beyond the limits it is given.

use crate::prepare::{prepare, PictureSource, PyPrepared};
use ooxml_base::supply::{Ahead, Asks, Described, Piece, Request};
use ooxml_base::Limits;
use ooxml_opc::{Media, StreamError, StreamedPackage};
use ooxml_prepare::Options;
use ooxml_word_model::markdown::stream::{Chunks, Embedded, Pass, Picture, WordStream, WordStreamError};
use ooxml_xml::XmlError;
use ooxml_zip::{InMemory, OwnedEntryReader, ReadAt};
use pyo3::exceptions::{PyKeyError, PyOSError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::pybacked::PyBackedBytes;
use pyo3::types::{PyBytes, PyDict, PyList};
use std::collections::HashMap;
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
    NotAWordPackageError,
    PyValueError,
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

fn stream_error(py: Python<'_>, error: &StreamError) -> PyErr {
    let message = error.to_string();
    match error {
        StreamError::Encrypted => EncryptedDocumentError::new_err(message),
        StreamError::LegacyBinary | StreamError::NotOpc(_) => NotAWordPackageError::new_err(message),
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

fn word_error(py: Python<'_>, error: &WordStreamError) -> PyErr {
    match error {
        WordStreamError::Package(error) => stream_error(py, error),
        WordStreamError::NotWord(_) => NotAWordPackageError::new_err(error.to_string()),
        WordStreamError::Xml {
            error: XmlError::Limit { what, limit },
            ..
        } => limit_error(py, error.to_string(), what, *limit as u64),
        WordStreamError::Xml { .. } => PyValueError::new_err(error.to_string()),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A Word package read where it lies (`ooxml_core.WordStream`): opened by
/// [`PyWordStream::from_path`], [`PyWordStream::from_bytes`] or [`PyWordStream::from_fd`].
#[pyclass(frozen, name = "WordStream", module = "ooxml_core")]
pub struct PyWordStream {
    stream: Arc<WordStream<Source>>,
    /// What the last reading to its end met.
    pass: Arc<Mutex<Option<Pass>>>,
}

impl PyWordStream {
    fn open(
        py: Python<'_>,
        source: impl FnOnce() -> io::Result<Source> + Send,
        limits: Limits,
        comments: bool,
    ) -> PyResult<Self> {
        let opened = py.detach(move || -> Result<WordStream<Source>, WordStreamError> {
            let source = source().map_err(|e| StreamError::Io(e.to_string()))?;
            Ok(WordStream::open(StreamedPackage::open(source, &limits)?)?.with_comments(comments))
        });
        let stream = opened.map_err(|e| word_error(py, &e))?;
        Ok(PyWordStream {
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
        let read = py.detach(|| self.stream.write_markdown(&mut io::sink()));
        let pass = read.map_err(|e| word_error(py, &e))?;
        *lock(&self.pass) = Some(pass.clone());
        Ok(pass)
    }
}

/// A digest as lower-case hex.
fn hex(digest: &[u8; 32]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

fn picture<'py>(py: Python<'py>, p: &Picture, part: Option<&Media>) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("ordinal", p.ordinal)?;
    d.set_item("offset", p.offset)?;
    d.set_item("target", &p.target)?;
    d.set_item("rel_id", &p.rel_id)?;
    d.set_item("source_part", &p.source_part)?;
    d.set_item("alt", &p.alt)?;
    d.set_item("title", &p.title)?;
    d.set_item("size_emu", p.size_emu)?;
    d.set_item("size_px", p.size_px)?;
    d.set_item("external", p.external)?;
    d.set_item("sha256", part.and_then(|m| m.sha256.as_ref()).map(hex))?;
    d.set_item("pixels", part.and_then(|m| m.pixels))?;
    d.set_item("format", part.and_then(|m| m.format).map(|f| f.name()))?;
    d.set_item("content_type", part.and_then(|m| m.content_type.as_deref()))?;
    d.set_item("caption", &p.caption)?;
    d.set_item("heading", &p.heading)?;
    Ok(d)
}

fn embedded<'py>(py: Python<'py>, e: &Embedded, sha256: Option<&[u8; 32]>) -> PyResult<Bound<'py, PyDict>> {
    let d = PyDict::new(py);
    d.set_item("ordinal", e.ordinal)?;
    d.set_item("offset", e.offset)?;
    d.set_item("prog_id", &e.prog_id)?;
    d.set_item("target", &e.target)?;
    d.set_item("rel_id", &e.rel_id)?;
    d.set_item("source_part", &e.source_part)?;
    d.set_item("external", e.external)?;
    d.set_item("sha256", sha256.map(hex))?;
    d.set_item("heading", &e.heading)?;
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
impl PyWordStream {
    /// The package in the file at `path`, read by position as asked for; with `comments`,
    /// its reading lists the comments after the other stories (off by default).
    #[staticmethod]
    #[pyo3(signature = (path, limits=None, comments=false))]
    fn from_path(
        py: Python<'_>,
        path: std::path::PathBuf,
        limits: Option<&Bound<'_, PyDict>>,
        comments: bool,
    ) -> PyResult<Self> {
        let limits = limits_of(limits)?;
        PyWordStream::open(py, move || File::open(path).map(Source::File), limits, comments)
    }

    /// The package in `data`, read where Python holds it (not copied); `comments` as
    /// [`PyWordStream::from_path`]'s.
    #[staticmethod]
    #[pyo3(signature = (data, limits=None, comments=false))]
    fn from_bytes(
        py: Python<'_>,
        data: PyBackedBytes,
        limits: Option<&Bound<'_, PyDict>>,
        comments: bool,
    ) -> PyResult<Self> {
        let limits = limits_of(limits)?;
        PyWordStream::open(py, move || Ok(Source::Bytes(InMemory(data))), limits, comments)
    }

    /// The package in the open file `fd`, reopened (`/dev/fd/<fd>`: a descriptor of its
    /// own, read by position, so the caller's position and descriptor are left as they
    /// are); `comments` as [`PyWordStream::from_path`]'s. Unix only: elsewhere an `OSError`
    /// (docx-agent reads such a file whole instead).
    #[staticmethod]
    #[pyo3(signature = (fd, limits=None, comments=false))]
    fn from_fd(py: Python<'_>, fd: u32, limits: Option<&Bound<'_, PyDict>>, comments: bool) -> PyResult<Self> {
        let limits = limits_of(limits)?;
        if !cfg!(unix) {
            return Err(PyOSError::new_err("a file descriptor is read on Unix only"));
        }
        PyWordStream::open(
            py,
            move || File::open(format!("/dev/fd/{fd}")).map(Source::File),
            limits,
            comments,
        )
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

    /// The body's Markdown in chunks of at most `chunk_chars` characters (at least 1); with
    /// `pictures` or `embedded`, a `DescriptionRequest` for each of their markers shown,
    /// at most `ahead` outstanding and `max_held_bytes` of text held behind the oldest.
    #[pyo3(signature = (chunk_chars, pictures=false, embedded=false, ahead=64, max_held_bytes=8 << 20))]
    fn markdown(
        &self,
        py: Python<'_>,
        chunk_chars: usize,
        pictures: bool,
        embedded: bool,
        ahead: usize,
        max_held_bytes: usize,
    ) -> PyResult<PyMarkdownChunks> {
        if ahead < 1 {
            return Err(PyValueError::new_err(format!("ahead must be at least 1, not {ahead}")));
        }
        let asks = Asks { pictures, embedded };
        let ahead = Ahead {
            requests: ahead,
            held_bytes: max_held_bytes,
        };
        let chunks = py
            .detach(|| self.stream.described(chunk_chars, asks, ahead))
            .map_err(|e| word_error(py, &e))?;
        Ok(PyMarkdownChunks {
            chunks: Mutex::new(Some(chunks)),
            pass: Arc::clone(&self.pass),
        })
    }

    /// The pictures met in the body, in the order of their markers, as dicts: each joined
    /// with its part's description (pixels, format, content type) and, with `hash`, its
    /// SHA-256 digest (the parts hashed in archive order on the first call, kept after).
    #[pyo3(signature = (hash=true))]
    fn pictures<'py>(&self, py: Python<'py>, hash: bool) -> PyResult<Bound<'py, PyList>> {
        let pass = self.pass(py)?;
        let package = self.stream.package();
        let parts = pass.pictures.iter().filter(|p| !p.external).map(|p| p.target.as_str());
        let described = py
            .detach(|| package.describe(parts, hash))
            .map_err(|e| stream_error(py, &e))?;
        let by_part: HashMap<&str, &Media> = described.iter().map(|m| (m.part.as_str(), m)).collect();
        let items = pass
            .pictures
            .iter()
            .map(|p| picture(py, p, by_part.get(p.target.as_str()).copied().filter(|_| !p.external)))
            .collect::<PyResult<Vec<_>>>()?;
        PyList::new(py, items)
    }

    /// The embedded objects met in the body, in the order of their markers, as dicts; with
    /// `hash`, each embedded part's SHA-256 digest (kept after the first call).
    #[pyo3(signature = (hash=true))]
    fn embedded<'py>(&self, py: Python<'py>, hash: bool) -> PyResult<Bound<'py, PyList>> {
        let pass = self.pass(py)?;
        let package = self.stream.package();
        let digests = py
            .detach(|| {
                pass.embedded
                    .iter()
                    .map(|e| {
                        if hash && !e.external {
                            package.digest(&e.target)
                        } else {
                            Ok(None)
                        }
                    })
                    .collect::<Result<Vec<_>, StreamError>>()
            })
            .map_err(|e| stream_error(py, &e))?;
        let items = pass
            .embedded
            .iter()
            .zip(&digests)
            .map(|(e, digest)| embedded(py, e, digest.as_ref()))
            .collect::<PyResult<Vec<_>>>()?;
        PyList::new(py, items)
    }

    /// What the last reading to its end held at most, as a dict (`None` before one ended).
    fn counters<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyDict>>> {
        let Some(counters) = lock(&self.pass).as_ref().map(|p| p.counters) else {
            return Ok(None);
        };
        let d = PyDict::new(py);
        d.set_item("window_peak", counters.window_peak)?;
        d.set_item("largest_block", counters.largest_block)?;
        d.set_item("code_held", counters.code_held)?;
        d.set_item("paragraphs", counters.paragraphs)?;
        d.set_item("pictures", counters.pictures)?;
        d.set_item("outstanding_peak", counters.outstanding_peak)?;
        d.set_item("held_peak", counters.held_peak)?;
        Ok(Some(d))
    }

    /// The package's pictures (parts declared `image/...`) described without decoding them,
    /// in archive order, with `hash` each with its SHA-256 digest (kept after the first
    /// call); then the main part's external pictures (by URI, never fetched).
    #[pyo3(signature = (hash=true))]
    fn media<'py>(&self, py: Python<'py>, hash: bool) -> PyResult<Bound<'py, PyList>> {
        let package = self.stream.package();
        let main = self.stream.main_part();
        let read = py.detach(|| Ok::<_, StreamError>((package.media_parts(hash)?, package.image_links(main)?)));
        let (parts, links) = read.map_err(|e| stream_error(py, &e))?;
        let mut items = parts.iter().map(|m| media(py, m)).collect::<PyResult<Vec<_>>>()?;
        for link in links.iter().filter(|l| l.external) {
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
    /// made now, its tiles planned; docx-agent's `Converter.prepare` checks the arguments.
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
            return Err(stream_error(py, &StreamError::NoPart(part.to_owned())));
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
        let source = WordPicture {
            stream: Arc::clone(&self.stream),
            part: part.to_owned(),
        };
        prepare(py, Arc::new(source), options)
    }

    /// A reader of the part `name`, inflating it as it is read.
    fn open_part(&self, py: Python<'_>, name: &str) -> PyResult<PyPartReader> {
        let package = self.stream.package();
        let size = package.entry(name).map(|m| m.size);
        let reader = py.detach(|| package.reader(name)).map_err(|e| stream_error(py, &e))?;
        Ok(PyPartReader {
            reader: Mutex::new(Some(reader)),
            size,
        })
    }
}

/// A part of a Word package read again for each pass of `prepare` (crate::prepare).
struct WordPicture {
    stream: Arc<WordStream<Source>>,
    part: String,
}

impl PictureSource for WordPicture {
    fn open(&self) -> io::Result<Box<dyn Read + Send>> {
        let reader = self.stream.package().reader(&self.part);
        Ok(Box::new(reader.map_err(io::Error::other)?))
    }

    fn read_error(&self, py: Python<'_>, error: io::Error) -> PyErr {
        stream_error(py, &StreamError::read_error(error))
    }
}

/// A description asked for (`ooxml_core.DescriptionRequest`): the marker of picture or
/// embedded object `ordinal` was read; `waiting`, the reading waits for its answer.
#[pyclass(frozen, name = "DescriptionRequest", module = "ooxml_core", get_all)]
pub struct PyDescriptionRequest {
    /// `picture` or `embedded`.
    kind: &'static str,
    /// Its ordinal among the records of its kind, from 1.
    ordinal: usize,
    /// `block` (written after the block holding the marker) or `cell` (inline in a table
    /// cell).
    context: &'static str,
    /// Whether the reading waits on it: nothing more comes until it is answered.
    waiting: bool,
}

#[pymethods]
impl PyDescriptionRequest {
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
    }
}

/// The body's Markdown, a chunk at a time (`ooxml_core.MarkdownChunks`), with the requests
/// for the descriptions asked for between; at its end the reading's records are kept by its
/// stream. Threads may share it: each chunk is handed out once. Re-entry is refused by its
/// reader (docx-agent's generator).
#[pyclass(frozen, name = "MarkdownChunks", module = "ooxml_core")]
pub struct PyMarkdownChunks {
    chunks: Mutex<Option<Chunks<'static>>>,
    pass: Arc<Mutex<Option<Pass>>>,
}

#[pymethods]
impl PyMarkdownChunks {
    fn __iter__(slf: PyRef<'_, Self>) -> PyRef<'_, Self> {
        slf
    }

    fn __next__<'py>(&self, py: Python<'py>) -> PyResult<Option<Bound<'py, PyAny>>> {
        let next = py.detach(|| {
            let mut held = lock(&self.chunks);
            let chunks = held.as_mut()?;
            let next = chunks.next_piece();
            if next.is_none() {
                *lock(&self.pass) = Some(chunks.pass());
                *held = None;
            }
            if matches!(next, Some(Err(_))) {
                *held = None;
            }
            next
        });
        match next {
            None => Ok(None),
            Some(Ok(Piece::Text(text))) => Ok(Some(text.into_pyobject(py)?.into_any())),
            Some(Ok(Piece::Request(r))) => Ok(Some(Bound::new(py, request(r, false))?.into_any())),
            Some(Ok(Piece::Wait(r))) => Ok(Some(Bound::new(py, request(r, true))?.into_any())),
            Some(Err(error)) => Err(word_error(py, &error)),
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
    reader: Mutex<Option<OwnedEntryReader<Source>>>,
    size: Option<u64>,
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
            Some(Err(error)) => Err(stream_error(py, &StreamError::read_error(error))),
        }
    }

    /// Let the part's reader go.
    fn close(&self) {
        *lock(&self.reader) = None;
    }
}
