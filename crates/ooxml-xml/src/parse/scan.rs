//! Owns: the scanning reader -- a part's root element read as borrowed tokens, one at a time,
//! by the same reading core as the tree parser: the same start and end tags, namespace scopes
//! and resolution, text runs, references, CDATA, comments, processing instructions, limits
//! and errors. Nothing is interned and no head or node is built: a name is a slice of the input
//! with its resolved namespace, a value or text is a slice of the input (or, when references or
//! line ends had to be decoded, of a buffer the reader reuses). For readers that never build a
//! tree (a sheet's cells, a shared-string table).
//!
//! Folding the tokens (a start opens an element, text, comments, processing instructions and
//! entity references are its children, an end closes it) gives, by value, the root element
//! [`super::parse`] gives; the test `scan_folds_to_the_tree` and the fuzz target `xml_scan`
//! check it.
//!
//! A reader that needs a few small elements of a part it otherwise scans (a sheet's `cols` or
//! `mergeCells`) builds them by value with [`Scan::element`].
//!
//! A scan can be resumed: a reader that decoded a part once ([`PartText`]) and took a [`Mark`]
//! between two tokens ([`Scan::mark`]: the place, the open elements, the namespace scope and
//! the limit counters) reads on from there later ([`resume`]), with the semantics of the scan
//! the mark was taken from -- the same tokens, errors and limits -- without reading or
//! decoding what came before. For readers that index a large part in one pass and read a
//! piece of it when asked (a sheet's rows).
//!
//! A part can be scanned from a stream ([`scan_read`]): the same scanner over a window of the
//! text that moves on as tokens are read (`stream`), with the same tokens and errors. What it
//! carries from token to token (the open elements, the scope, the counters) owns its text, and
//! what a token borrows is kept as bounds into the window until the next token.
//!
//! Must not: keep what it has handed out beyond the next token (the open elements' names and
//! scopes aside), or read past an error.

use super::content::{check_attribute_name, local_part, scope_uri, Duplicates, Ns, TagSink};
use super::stream::{self, Edge, Ready, Stream, Where};
use super::text::TextBuf;
use super::{decoded, decoded_owned, Binding, Core, Place};
use crate::name::{Atom, QName};
use crate::node::{Attribute, Element, Head, NamespaceDecl, Node, Pi};
use crate::rope::Children;
use crate::XmlError;
use ooxml_base::XmlLimits;
use std::borrow::Cow;
use std::io::Read;
use std::ops::Range;
use std::sync::Arc;

/// A name as written, borrowed, with the namespace its prefix resolved to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BorrowedName<'s> {
    qualified: &'s str,
    namespace: Option<&'s str>,
}

impl<'s> BorrowedName<'s> {
    /// The name as written: `w:p`.
    pub fn qualified(&self) -> &'s str {
        self.qualified
    }

    /// The prefix, if any: `w`.
    pub fn prefix(&self) -> Option<&'s str> {
        self.qualified.split_once(':').map(|(prefix, _)| prefix)
    }

    /// The local part: `p`.
    pub fn local(&self) -> &'s str {
        local_part(self.qualified)
    }

    /// The namespace URI, if the name is in one.
    pub fn namespace(&self) -> Option<&'s str> {
        self.namespace
    }

    /// Whether this is `{namespace}local`.
    pub fn is(&self, namespace: Option<&str>, local: &str) -> bool {
        self.local() == local && self.namespace == namespace
    }
}

/// The bounds of `part`, a slice of `text`, in it (as `str::substr_range` gives them, inline
/// on the scanner's hot path).
#[inline]
fn span(text: &str, part: &str) -> Range<usize> {
    let start = (part.as_ptr() as usize).wrapping_sub(text.as_ptr() as usize);
    if start <= text.len() && part.len() <= text.len() - start {
        start..start + part.len()
    } else {
        0..0
    }
}

/// An attribute value as the scanner keeps it until the next token: bounds in the text, or
/// in the scanner's buffer of decoded values (where references or line ends were decoded).
#[derive(Debug, Clone)]
enum Value {
    Text(Range<usize>),
    Decoded(Range<usize>),
}

/// An attribute as the scanner keeps it until the next token.
#[derive(Debug)]
struct ScanAttribute {
    name: Range<usize>,
    offset: usize,
    ns: Ns,
    value: Value,
}

/// The start tag read last, kept until the next token.
#[derive(Debug)]
struct TagParts {
    name: Range<usize>,
    ns: Ns,
    decls: Vec<Binding>,
    attributes: Vec<ScanAttribute>,
    values: String,
}

/// The core's start-tag reading into [`TagParts`], over the text `src`.
struct Sink<'p, 'w> {
    src: &'w str,
    tag: &'p mut TagParts,
}

impl<'w> TagSink<'w> for Sink<'_, 'w> {
    #[inline]
    fn count(&self) -> usize {
        self.tag.decls.len() + self.tag.attributes.len()
    }

    #[inline]
    fn declaration(&mut self, prefix: Option<&'w str>, uri: Cow<'w, str>) {
        self.tag.decls.push(Binding {
            prefix: prefix.map(Box::from),
            uri: Box::from(&*uri),
        });
    }

    #[inline]
    fn attribute(&mut self, name: &'w str, offset: usize, value: Cow<'w, str>) {
        let value = match value {
            Cow::Borrowed(v) => Value::Text(span(self.src, v)),
            Cow::Owned(v) => {
                let start = self.tag.values.len();
                self.tag.values.push_str(&v);
                Value::Decoded(start..self.tag.values.len())
            }
        };
        self.tag.attributes.push(ScanAttribute {
            name: offset..offset + name.len(),
            offset,
            ns: Ns::None,
            value,
        });
    }
}

/// A start tag, borrowed until the next token.
pub struct Tag<'s> {
    text: &'s str,
    tag: &'s TagParts,
    scope: &'s [Binding],
}

impl<'s> Tag<'s> {
    #[inline]
    fn slice(&self, bounds: &Range<usize>) -> &'s str {
        self.text.get(bounds.clone()).unwrap_or_default()
    }

    #[inline]
    fn value(&self, value: &Value) -> &'s str {
        match value {
            Value::Text(bounds) => self.slice(bounds),
            Value::Decoded(bounds) => self.tag.values.get(bounds.clone()).unwrap_or_default(),
        }
    }

    #[inline]
    fn attribute_name(&self, a: &ScanAttribute) -> BorrowedName<'s> {
        BorrowedName {
            qualified: self.slice(&a.name),
            namespace: scope_uri(self.scope, a.ns),
        }
    }

    /// The element's name.
    #[inline]
    pub fn name(&self) -> BorrowedName<'s> {
        BorrowedName {
            qualified: self.slice(&self.tag.name),
            namespace: scope_uri(self.scope, self.tag.ns),
        }
    }

    /// Whether the element is `{namespace}local`.
    pub fn is(&self, namespace: Option<&str>, local: &str) -> bool {
        self.name().is(namespace, local)
    }

    /// The attributes (namespace declarations left out), in document order, values decoded
    /// and normalised.
    pub fn attributes(&self) -> impl Iterator<Item = (BorrowedName<'s>, &'s str)> + '_ {
        self.tag
            .attributes
            .iter()
            .map(|a| (self.attribute_name(a), self.value(&a.value)))
    }

    /// The value of the attribute `{namespace}local`, if present.
    #[inline]
    pub fn attribute(&self, namespace: Option<&str>, local: &str) -> Option<&'s str> {
        let found = self
            .tag
            .attributes
            .iter()
            .find(|a| local_part(self.slice(&a.name)) == local && scope_uri(self.scope, a.ns) == namespace)?;
        Some(self.value(&found.value))
    }

    /// The namespace declarations, in document order: the prefix (`None` for `xmlns`) and
    /// the URI.
    pub fn namespaces(&self) -> impl Iterator<Item = (Option<&'s str>, &'s str)> + '_ {
        let decls: &'s [Binding] = &self.tag.decls;
        decls.iter().map(|b| (b.prefix.as_deref(), &*b.uri))
    }
}

impl Tag<'_> {
    /// The start tag as a head, built by value (nothing shared).
    fn head(&self) -> Head {
        let name = |n: BorrowedName<'_>| Arc::new(QName::new(n.prefix(), n.local(), n.namespace()));
        Head {
            name: name(self.name()),
            namespaces: self
                .namespaces()
                .map(|(prefix, uri)| NamespaceDecl {
                    prefix: prefix.map(Atom::from),
                    uri: Atom::from(uri),
                })
                .collect(),
            attributes: self
                .attributes()
                .map(|(n, value)| Attribute {
                    name: name(n),
                    value: Atom::from(value),
                })
                .collect(),
        }
    }
}

impl std::fmt::Debug for Tag<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tag")
            .field("name", &self.name())
            .field("namespaces", &self.namespaces().collect::<Vec<_>>())
            .field("attributes", &self.attributes().collect::<Vec<_>>())
            .finish()
    }
}

/// What the scanner meets next in the root element, borrowed until the next token.
#[derive(Debug)]
pub enum Token<'s> {
    /// An element's start tag. An empty element (`<a/>`) is a start and an end.
    Start(Tag<'s>),
    /// The end of the element started last and not yet ended.
    End,
    /// Text: references decoded, CDATA as text, adjoining runs one token, as in the tree.
    Text(&'s str),
    /// A comment's text.
    Comment(&'s str),
    /// A processing instruction.
    Pi {
        /// Its target.
        target: &'s str,
        /// Its data.
        data: &'s str,
    },
    /// An entity reference libxml2 keeps (an external DTD, not standalone).
    Entity(&'s str),
}

/// A token read, by the bounds of what it borrows (what [`Scan::next`] hands out).
enum Got {
    Start,
    End,
    Text,
    Comment,
    Pi(Range<usize>),
    Entity(Range<usize>),
}

/// An element whose end tag has not been read: its name as written -- bounds in the text, or
/// in the scanner's kept names once a stream's window moved past it -- and the scope to
/// restore at its end.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Open {
    name: Range<usize>,
    kept: bool,
    scope_len: usize,
    scope_id: usize,
}

/// Where the scanner is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Before the root's start tag.
    Root,
    /// Inside the root.
    Content,
    /// The root ended, and what follows it was checked.
    Done,
}

/// A token read and due next.
enum Pending {
    Nothing,
    /// An empty element's end, and the scope to restore with it.
    End {
        scope_len: usize,
        scope_id: usize,
    },
    /// A kept entity reference, after the text before it.
    Entity(Range<usize>),
}

/// The text, comment or processing instruction's data handed out last.
enum Held {
    /// Bounds in the text.
    Text(Range<usize>),
    /// The scanner's own buffer.
    Owned,
}

/// What a scan keeps between tokens, apart from the reading core's [`Place`].
struct Parts {
    /// The names of open elements a stream's window moved past, one after another.
    names: String,
    open: Vec<Open>,
    tag: TagParts,
    held: Held,
    owned: String,
    pending: Pending,
    state: State,
    /// Whether the last token was a start tag.
    started: bool,
}

/// How a turn of reading content ended.
enum Turn {
    Got(Got),
    /// The window must be read on first.
    More,
    /// A cut text run's text went past its limit (the run's own check still to be made).
    Over(XmlError),
}

/// The text a scan reads: a text in memory, read by a core kept from token to token, or a
/// stream.
enum Input<'a> {
    Text(Core<'a>),
    Stream(Box<Streamed<'a>>),
}

/// A stream and what reading it carries between tokens (a core is made over its window for
/// each token).
struct Streamed<'a> {
    stream: Stream<'a>,
    limits: XmlLimits,
    /// The position in the window.
    i: usize,
    place: Place,
}

impl Input<'_> {
    /// The text in hand.
    #[inline]
    fn text(&self) -> &str {
        match self {
            Input::Text(core) => core.src,
            Input::Stream(s) => s.stream.view().0,
        }
    }

    #[inline]
    fn place_mut(&mut self) -> (&mut Place, &XmlLimits) {
        match self {
            Input::Text(core) => (&mut core.p, core.limits),
            Input::Stream(s) => (&mut s.place, &s.limits),
        }
    }
}

impl Streamed<'_> {
    /// The core over the window, carrying the place; and what readiness needs.
    fn turn<T>(&mut self, read: impl for<'w> FnOnce(&mut Core<'w>, &'w str, Edge) -> T) -> T {
        let (src, edge) = self.stream.view();
        let mut core = Core::at(src, &self.limits, self.i, std::mem::take(&mut self.place));
        let out = read(&mut core, src, edge);
        (self.i, self.place) = core.into_place();
        out
    }

    /// Content up to the next token, reading on as needed.
    #[inline(never)]
    fn content(&mut self, parts: &mut Parts) -> Result<Got, XmlError> {
        let mut carried = String::new();
        loop {
            let turn = self.turn(|core, src, edge| {
                let mut text = TextBuf::carried(std::mem::take(&mut carried));
                let turn = parts.turn(core, src, Some(edge), &mut text);
                if matches!(turn, Ok(Turn::More)) {
                    carried = text.into_owned();
                }
                turn
            });
            match turn {
                Ok(Turn::Got(got)) => return Ok(got),
                Ok(Turn::More) => {
                    parts.keep_names(self.stream.view().0);
                    self.stream.refill(&mut self.i)?;
                }
                Ok(Turn::Over(over)) => {
                    parts.keep_names(self.stream.view().0);
                    return Err(self.run_over(over));
                }
                Err(error) => return Err(error.shifted(self.stream.base())),
            }
        }
    }

    /// A cut text run's text went past its limit: a `]]>` in the rest of the run comes first,
    /// as a scan of the whole run checks it before the length.
    fn run_over(&mut self, over: XmlError) -> XmlError {
        match self.stream.cdata_end_in_run(&mut self.i) {
            Ok(Some(offset)) => XmlError::Syntax {
                offset,
                message: "']]>' is not allowed in content",
            },
            Ok(None) => over,
            Err(error) => error,
        }
    }

    /// One item outside the root element (`at` that place) read by `read`, once it is whole
    /// in the window.
    #[inline(never)]
    fn item<T>(
        &mut self,
        at: Where,
        mut read: impl FnMut(&mut Core<'_>) -> Result<T, XmlError>,
    ) -> Result<T, XmlError> {
        loop {
            let out = self.turn(|core, src, edge| {
                if at != Where::Declaration {
                    core.skip_space();
                }
                match edge.item(at, src.as_bytes(), core.i) {
                    Ok(Ready::More) => None,
                    Ok(_) => Some(read(core)),
                    Err(error) => Some(Err(error)),
                }
            });
            match out {
                Some(result) => return result.map_err(|e| e.shifted(self.stream.base())),
                None => self.stream.refill(&mut self.i)?,
            }
        }
    }
}

/// A part's text, decoded once as [`scan`] decodes it (every character one XML allows) and
/// kept, to be scanned again ([`scan_text`]) or from a [`Mark`] ([`resume`]) without decoding
/// the part again. Cheap to clone.
#[derive(Clone)]
pub struct PartText(Arc<String>);

impl PartText {
    /// Decode a part's bytes (UTF-8, UTF-16, US-ASCII or ISO-8859-1, as its byte-order mark
    /// or declaration says).
    ///
    /// # Errors
    /// The input's encoding, or a character XML does not allow.
    pub fn decode(input: &[u8]) -> Result<PartText, XmlError> {
        Ok(PartText(Arc::new(decoded(input)?.into_owned())))
    }

    /// [`PartText::decode`], keeping `input` as the text when it is UTF-8 (less its
    /// byte-order mark), with no copy.
    ///
    /// # Errors
    /// As [`PartText::decode`].
    pub fn decode_owned(input: Vec<u8>) -> Result<PartText, XmlError> {
        Ok(PartText(Arc::new(decoded_owned(input)?)))
    }

    /// The text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Its length in bytes (UTF-8).
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the text is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for PartText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PartText").field("len", &self.0.len()).finish()
    }
}

/// Where a scan stood between two tokens ([`Scan::mark`]), owned: the place in the part's
/// text, the elements open there, the namespace scope in force and the limit counters -- what
/// [`resume`] reads on from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    /// The place in the text, in bytes.
    offset: usize,
    /// The text's length, to refuse a mark from another text.
    text_len: usize,
    /// The counters, the scope and the document's flags.
    place: Place,
    /// The names of open elements kept from a stream's window (none in a text).
    names: String,
    open: Vec<Open>,
}

impl Mark {
    /// The place in the text, in bytes: where reading on starts.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// How many elements are open there (the root counts as one).
    pub fn depth(&self) -> usize {
        self.open.len()
    }
}

/// A part read as borrowed tokens ([`scan`], [`scan_read`]).
pub struct Scan<'a> {
    input: Input<'a>,
    parts: Parts,
}

/// Read the part `input` as borrowed tokens within `limits`: `read` is given the scanner,
/// whose [`Scan::next`] hands out the root element's tokens in document order. The
/// declaration, the document type and what comes before and after the root are read as the
/// tree parser reads them, and handed out as no token.
///
/// # Errors
/// The input's encoding or characters, or `read`'s own error (the scanner's included).
pub fn scan<T>(
    input: &[u8],
    limits: &XmlLimits,
    read: impl FnOnce(&mut Scan<'_>) -> Result<T, XmlError>,
) -> Result<T, XmlError> {
    let text = decoded(input)?;
    scan_str(&text, limits, read)
}

/// [`scan`] over a part's text decoded before.
///
/// # Errors
/// `read`'s own error (the scanner's included).
pub fn scan_text<T>(
    text: &PartText,
    limits: &XmlLimits,
    read: impl FnOnce(&mut Scan<'_>) -> Result<T, XmlError>,
) -> Result<T, XmlError> {
    scan_str(text.as_str(), limits, read)
}

fn scan_str<T>(
    text: &str,
    limits: &XmlLimits,
    read: impl FnOnce(&mut Scan<'_>) -> Result<T, XmlError>,
) -> Result<T, XmlError> {
    let core = Core::new(text, limits);
    let mut scan = Scan::over(Input::Text(core), String::new(), Vec::new(), State::Root);
    scan.prolog()?;
    read(&mut scan)
}

/// [`scan`] over a part read from `source` as it is scanned (an entry of an archive, read as
/// it is inflated): the same tokens, and the same errors, as [`scan`] of the whole part,
/// with the part never held whole. What is held is a window of about 1 MiB of its text and
/// the longest single item of markup in it; a text, whatever its length, is read a piece at
/// a time (and is bounded once decoded by `limits.max_text_len`, as in [`scan`]).
///
/// Where the part is at fault, the error is the one [`scan`] gives, which may lie in a later
/// fault of an earlier kind (a byte that is not valid in the part's encoding, a character XML
/// does not allow): the rest of the part is then read to find it. A reader that stops before
/// the end of the part does not read the rest.
///
/// One difference: an item of markup (a start or end tag, comment, processing instruction,
/// CDATA section, reference, declaration or document type) longer as written than twice the
/// text and attribute value limits together (40 MB with the default limits) is refused,
/// [`XmlError::Limit`] `"markup length in a streamed part"`, where [`scan`] would read it (a
/// tag padded with megabytes of whitespace, a comment of tens of megabytes) or give another
/// error. Nothing longer can be read without holding it.
///
/// # Errors
/// As [`scan`]; [`XmlError::Read`] where `source` fails; the markup ceiling above.
pub fn scan_read<'r, T>(
    source: impl Read + Send + 'r,
    limits: &XmlLimits,
    read: impl FnOnce(&mut Scan<'_>) -> Result<T, XmlError>,
) -> Result<T, XmlError> {
    scan_read_with(source, limits, stream::WINDOW, read)
}

/// [`scan_read`], reading `window` bytes of text ahead at a time (at least 1): less memory
/// for more reads of `source`.
///
/// # Errors
/// As [`scan_read`].
pub fn scan_read_with<'r, T>(
    source: impl Read + Send + 'r,
    limits: &XmlLimits,
    window: usize,
    read: impl FnOnce(&mut Scan<'_>) -> Result<T, XmlError>,
) -> Result<T, XmlError> {
    read(&mut scan_stream_with(source, limits, window)?)
}

/// [`scan_read`]'s scanner, owned by the caller rather than lent to a closure: a reader that
/// hands out what it reads a piece at a time keeps it between calls. The same tokens, errors
/// and memory as [`scan_read`].
///
/// # Errors
/// As [`scan_read`], for the part's start (its encoding, declaration and document type).
pub fn scan_stream<'r>(source: impl Read + Send + 'r, limits: &XmlLimits) -> Result<Scan<'r>, XmlError> {
    scan_stream_with(source, limits, stream::WINDOW)
}

/// [`scan_stream`], reading `window` bytes of text ahead at a time (at least 1).
///
/// # Errors
/// As [`scan_stream`].
pub fn scan_stream_with<'r>(
    source: impl Read + Send + 'r,
    limits: &XmlLimits,
    window: usize,
) -> Result<Scan<'r>, XmlError> {
    let stream = Stream::open(Box::new(source), window, stream::ceiling(limits, window))?;
    let streamed = Streamed {
        stream,
        limits: *limits,
        i: 0,
        place: Place::default(),
    };
    let mut scan = Scan::over(
        Input::Stream(Box::new(streamed)),
        String::new(),
        Vec::new(),
        State::Root,
    );
    if let Err(error) = scan.prolog() {
        return Err(scan.settle(error));
    }
    Ok(scan)
}

/// Read on from `mark`, taken by a scan of `text` within `limits`: `read` is given a scanner
/// whose [`Scan::next`] hands out the tokens that scan handed out after the mark, with its
/// errors and limits (the nodes counted before the mark count). [`Scan::element`] needs a
/// start tag handed out after the mark.
///
/// # Errors
/// A mark that is not of a text this long, or `read`'s own error (the scanner's included).
pub fn resume<T>(
    text: &PartText,
    limits: &XmlLimits,
    mark: &Mark,
    read: impl FnOnce(&mut Scan<'_>) -> Result<T, XmlError>,
) -> Result<T, XmlError> {
    let src = text.as_str();
    if mark.text_len != src.len() || !src.is_char_boundary(mark.offset) {
        return Err(XmlError::Syntax {
            offset: mark.offset,
            message: "a scan is resumed from a mark of another text",
        });
    }
    let core = Core::at(src, limits, mark.offset, mark.place.clone());
    read(&mut Scan::over(
        Input::Text(core),
        mark.names.clone(),
        mark.open.clone(),
        State::Content,
    ))
}

impl Parts {
    /// The text read so far made the held token; whether there was any.
    #[inline]
    fn flush<'w>(&mut self, core: &mut Core<'w>, src: &'w str, text: &mut TextBuf<'w>) -> Result<bool, XmlError> {
        match std::mem::take(text) {
            TextBuf::Nothing => Ok(false),
            TextBuf::Slice(s) => {
                core.count_node()?;
                self.held = Held::Text(span(src, s));
                Ok(true)
            }
            TextBuf::Owned(s) => {
                core.count_node()?;
                self.owned = s;
                self.held = Held::Owned;
                Ok(true)
            }
        }
    }

    /// Keep the names of the open elements read from `src`, a window about to move.
    fn keep_names(&mut self, src: &str) {
        for open in self.open.iter_mut().filter(|o| !o.kept) {
            let start = self.names.len();
            self.names.push_str(src.get(open.name.clone()).unwrap_or_default());
            open.name = start..self.names.len();
            open.kept = true;
        }
    }

    /// Hold a comment's text or a processing instruction's data.
    #[inline]
    fn hold(&mut self, src: &str, data: Cow<'_, str>) {
        self.held = match data {
            Cow::Borrowed(s) => Held::Text(span(src, s)),
            Cow::Owned(s) => {
                self.owned = s;
                Held::Owned
            }
        };
    }

    /// Read content from the core's position up to the next token, as the tree parser reads
    /// it; over a window (`edge`), only what is whole in it.
    #[inline(always)]
    fn turn<'w>(
        &mut self,
        core: &mut Core<'w>,
        src: &'w str,
        edge: Option<Edge>,
        text: &mut TextBuf<'w>,
    ) -> Result<Turn, XmlError> {
        if self.state == State::Root {
            if let Some(edge) = edge {
                if edge.content(src, core.i, false)? == Ready::More {
                    return Ok(Turn::More);
                }
            }
            self.state = State::Content;
            self.start(core, src, 0)?;
            return Ok(Turn::Got(Got::Start));
        }
        loop {
            if let Some(edge) = edge {
                match edge.content(src, core.i, text.is_waiting())? {
                    Ready::Now => {}
                    Ready::More => return Ok(Turn::More),
                    Ready::Split(k) => {
                        core.within(src.get(..k).unwrap_or_default());
                        let run = core.text_run(text);
                        core.within(src);
                        match run {
                            Err(over @ XmlError::Limit { .. }) => return Ok(Turn::Over(over)),
                            run => run?,
                        }
                        continue;
                    }
                }
            }
            match (core.peek(), core.peek_at(1)) {
                (None, _) => return Err(core.err("premature end of data")),
                (Some(b'<'), Some(b'/')) => {
                    if self.flush(core, src, text)? {
                        return Ok(Turn::Got(Got::Text));
                    }
                    self.end(core, src)?;
                    return Ok(Turn::Got(Got::End));
                }
                (Some(b'<'), Some(b'!')) if core.starts(b"<!--") => {
                    if self.flush(core, src, text)? {
                        return Ok(Turn::Got(Got::Text));
                    }
                    let comment = core.comment()?;
                    self.hold(src, comment);
                    return Ok(Turn::Got(Got::Comment));
                }
                (Some(b'<'), Some(b'!')) => core.cdata(text)?,
                (Some(b'<'), Some(b'?')) => {
                    if self.flush(core, src, text)? {
                        return Ok(Turn::Got(Got::Text));
                    }
                    let (target, data) = core.pi()?;
                    self.hold(src, data);
                    return Ok(Turn::Got(Got::Pi(span(src, target))));
                }
                (Some(b'<'), _) => {
                    if self.flush(core, src, text)? {
                        return Ok(Turn::Got(Got::Text));
                    }
                    self.start(core, src, self.open.len())?;
                    return Ok(Turn::Got(Got::Start));
                }
                (Some(b'&'), _) => {
                    if let Some(name) = core.content_reference(text)? {
                        let name = span(src, name);
                        if self.flush(core, src, text)? {
                            self.pending = Pending::Entity(name);
                            return Ok(Turn::Got(Got::Text));
                        }
                        core.count_node()?;
                        return Ok(Turn::Got(Got::Entity(name)));
                    }
                }
                (Some(_), _) => core.text_run(text)?,
            }
        }
    }

    /// The end tag of the innermost open element.
    #[inline]
    fn end(&mut self, core: &mut Core<'_>, src: &str) -> Result<(), XmlError> {
        let Some(open) = self.open.pop() else {
            return Err(core.err("an end tag without a start tag"));
        };
        if open.kept {
            let name = self.names.get(open.name.clone()).unwrap_or_default();
            core.end_tag(name.as_bytes())?;
            self.names.truncate(open.name.start);
        } else {
            core.end_tag(src.as_bytes().get(open.name).unwrap_or_default())?;
        }
        core.restore_scope(open.scope_len, open.scope_id);
        Ok(())
    }

    /// A start tag at `depth`, read as the tree parser reads it.
    fn start<'w>(&mut self, core: &mut Core<'w>, src: &'w str, depth: usize) -> Result<(), XmlError> {
        core.open_tag(depth)?;
        let (raw, at) = core.element_name()?;
        let (scope_len, scope_id) = core.scope_mark();
        let tag = &mut self.tag;
        tag.decls.clear();
        tag.attributes.clear();
        tag.values.clear();
        let empty = core.tag_body(&mut Sink { src, tag: &mut *tag })?;
        core.enter_scope(tag.decls.iter().map(|b| (b.prefix.as_deref(), &*b.uri)));
        tag.ns = core.resolve(raw, false, at)?;
        tag.name = at..at + raw.len();
        let mut duplicates = Duplicates::new(tag.attributes.len());
        for k in 0..tag.attributes.len() {
            let (before, rest) = tag.attributes.split_at_mut(k);
            let Some(a) = rest.first_mut() else {
                break;
            };
            let name = src.get(a.name.clone()).unwrap_or_default();
            check_attribute_name(name, a.offset)?;
            a.ns = core.resolve(name, true, a.offset)?;
            let core = &*core;
            let prior = before.iter().map(|b| {
                let qualified = src.get(b.name.clone()).unwrap_or_default();
                (qualified, core.uri(b.ns), local_part(qualified))
            });
            if duplicates.repeats(name, core.uri(a.ns), local_part(name), prior) {
                return Err(XmlError::Syntax {
                    offset: a.offset,
                    message: "an attribute is redefined",
                });
            }
        }
        self.started = true;
        if empty {
            self.pending = Pending::End { scope_len, scope_id };
        } else {
            self.open.push(Open {
                name: at..at + raw.len(),
                kept: false,
                scope_len,
                scope_id,
            });
        }
        Ok(())
    }
}

impl<'a> Scan<'a> {
    fn over(input: Input<'a>, names: String, open: Vec<Open>, state: State) -> Self {
        Scan {
            input,
            parts: Parts {
                names,
                open,
                tag: TagParts {
                    name: 0..0,
                    ns: Ns::None,
                    decls: Vec::new(),
                    attributes: Vec::new(),
                    values: String::new(),
                },
                held: Held::Text(0..0),
                owned: String::new(),
                pending: Pending::Nothing,
                state,
                started: false,
            },
        }
    }

    /// Where the scan stands in the text, in bytes: just past the last token handed out --
    /// past a start tag's `>` (an empty element's `/>`), a text's last character (the `<` of
    /// the markup after it), an end tag's `>`. For a reader that rewrites a part's text in
    /// place, a token's span is the offsets before and after it.
    pub fn offset(&self) -> usize {
        match &self.input {
            Input::Text(core) => core.i,
            Input::Stream(s) => s.stream.base() + s.i,
        }
    }

    /// For a scan of a stream ([`scan_read`]), the most text it has held at once, in bytes;
    /// `None` for a scan of a text in memory.
    pub fn window_peak(&self) -> Option<usize> {
        match &self.input {
            Input::Text(_) => None,
            Input::Stream(s) => Some(s.stream.peak()),
        }
    }

    /// Where the scan stands, to read on from later ([`resume`]); `None` where reading on
    /// would not be the same: before the root's start, after its end, or right after an empty
    /// element's start (its end is due) or a text whose entity reference is due -- and in a
    /// scan of a stream, which keeps no text to resume.
    pub fn mark(&self) -> Option<Mark> {
        let Input::Text(core) = &self.input else {
            return None;
        };
        if self.parts.state != State::Content || !matches!(self.parts.pending, Pending::Nothing) {
            return None;
        }
        Some(Mark {
            offset: core.i,
            text_len: core.src.len(),
            place: core.p.clone(),
            names: self.parts.names.clone(),
            open: self.parts.open.clone(),
        })
    }

    /// The next token; `None` once the root element has ended (and the rest of the part was
    /// found well formed).
    ///
    /// # Errors
    /// The part's XML error, as the tree parser meets it.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Result<Option<Token<'_>>, XmlError> {
        match self.read() {
            Ok(Some(got)) => Ok(Some(self.token(got))),
            Ok(None) => Ok(None),
            Err(error) => Err(self.settle(error)),
        }
    }

    /// The error a scan of the whole part gives where this one met `error`.
    #[inline(never)]
    fn settle(&mut self, error: XmlError) -> XmlError {
        match &mut self.input {
            Input::Text(_) => error,
            Input::Stream(s) => s.stream.settle_with(error),
        }
    }

    #[inline]
    fn token(&self, got: Got) -> Token<'_> {
        let text = self.input.text();
        match got {
            Got::Start => Token::Start(self.tag()),
            Got::End => Token::End,
            Got::Text => Token::Text(self.held()),
            Got::Comment => Token::Comment(self.held()),
            Got::Pi(target) => Token::Pi {
                target: text.get(target).unwrap_or_default(),
                data: self.held(),
            },
            Got::Entity(name) => Token::Entity(text.get(name).unwrap_or_default()),
        }
    }

    #[inline]
    fn held(&self) -> &str {
        match &self.parts.held {
            Held::Text(bounds) => self.input.text().get(bounds.clone()).unwrap_or_default(),
            Held::Owned => &self.parts.owned,
        }
    }

    #[inline]
    fn tag(&self) -> Tag<'_> {
        let (text, place) = match &self.input {
            Input::Text(core) => (core.src, &core.p),
            Input::Stream(s) => (s.stream.view().0, &s.place),
        };
        Tag {
            text,
            tag: &self.parts.tag,
            scope: &place.scope,
        }
    }

    #[inline(always)]
    fn read(&mut self) -> Result<Option<Got>, XmlError> {
        self.parts.started = false;
        match std::mem::replace(&mut self.parts.pending, Pending::Nothing) {
            Pending::Nothing => {}
            Pending::End { scope_len, scope_id } => {
                self.input.place_mut().0.restore_scope(scope_len, scope_id);
                return self.ended().map(Some);
            }
            Pending::Entity(name) => {
                let (place, limits) = self.input.place_mut();
                place.count_node(limits)?;
                return Ok(Some(Got::Entity(name)));
            }
        }
        if self.parts.state == State::Done {
            return Ok(None);
        }
        let got = match &mut self.input {
            Input::Text(core) => {
                let src = core.src;
                match self.parts.turn(core, src, None, &mut TextBuf::Nothing)? {
                    Turn::Got(got) => got,
                    // no edge, no window to read on
                    Turn::More | Turn::Over(_) => return Err(core.err("premature end of data")),
                }
            }
            Input::Stream(s) => s.content(&mut self.parts)?,
        };
        match got {
            Got::End => self.ended().map(Some),
            got => Ok(Some(got)),
        }
    }

    /// One item outside the root element (`at` that place) read by `read` (in a stream, once
    /// it is whole in the window).
    #[inline]
    fn item<T>(
        &mut self,
        at: Where,
        mut read: impl FnMut(&mut Core<'_>) -> Result<T, XmlError>,
    ) -> Result<T, XmlError> {
        match &mut self.input {
            Input::Text(core) => read(core),
            Input::Stream(s) => s.item(at, read),
        }
    }

    /// What comes before the root element, up to its `<`.
    fn prolog(&mut self) -> Result<(), XmlError> {
        self.item(Where::Declaration, |core| core.declaration_first())?;
        let mut doctype = None;
        while self.item(Where::Prolog, |core| core.prolog_item(&mut doctype, &mut |_| {}))? {}
        self.item(Where::Prolog, |core| core.prolog_end())
    }

    /// An element ended: its end, and the rest of the part checked after the root's.
    #[inline]
    fn ended(&mut self) -> Result<Got, XmlError> {
        if self.parts.open.is_empty() {
            self.epilog()?;
        }
        Ok(Got::End)
    }

    /// The rest of the part after the root's end, checked.
    fn epilog(&mut self) -> Result<(), XmlError> {
        while self.item(Where::Epilog, |core| core.epilog_item(&mut |_| {}))? {}
        self.parts.state = State::Done;
        Ok(())
    }

    /// Read past the rest of the element whose start was handed out last, up to and with its
    /// end (still checked as the tree parser checks it).
    ///
    /// # Errors
    /// The part's XML error.
    pub fn skip(&mut self) -> Result<(), XmlError> {
        let mut depth = 1usize;
        while depth > 0 {
            match self.next()? {
                Some(Token::Start(_)) => depth += 1,
                Some(Token::End) => depth -= 1,
                Some(_) => {}
                None => return Err(self.premature()),
            }
        }
        Ok(())
    }

    fn premature(&self) -> XmlError {
        XmlError::Syntax {
            offset: self.offset(),
            message: "premature end of data",
        }
    }

    /// The element whose start tag was the last token handed out, with everything in it, read
    /// up to and with its end and built by value: equal to the element the tree parser gives,
    /// with nothing shared. For the few small elements of a part a reader otherwise scans.
    ///
    /// # Errors
    /// The part's XML error, or no start tag being the last token.
    pub fn element(&mut self) -> Result<Element, XmlError> {
        if !self.parts.started {
            return Err(XmlError::Syntax {
                offset: self.offset(),
                message: "an element is read right after its start tag",
            });
        }
        let mut stack: Vec<(Head, Vec<Node>)> = vec![(self.tag().head(), Vec::new())];
        loop {
            let node = match self.next()? {
                Some(Token::Start(tag)) => {
                    stack.push((tag.head(), Vec::new()));
                    continue;
                }
                Some(Token::End) => {
                    let Some((head, children)) = stack.pop() else {
                        return Err(self.premature());
                    };
                    let element = Element::from_head(Arc::new(head), Children::from_vec(children));
                    if stack.is_empty() {
                        return Ok(element);
                    }
                    Node::Element(Arc::new(element))
                }
                Some(Token::Text(t)) => Node::Text(Atom::from(t)),
                Some(Token::Comment(c)) => Node::Comment(Atom::from(c)),
                Some(Token::Pi { target, data }) => Node::Pi(Arc::new(Pi {
                    target: Atom::from(target),
                    data: Atom::from(data),
                })),
                Some(Token::Entity(e)) => Node::EntityRef(Atom::from(e)),
                None => return Err(self.premature()),
            };
            if let Some((_, children)) = stack.last_mut() {
                children.push(node);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    fn name(n: BorrowedName<'_>) -> Arc<QName> {
        Arc::new(QName::new(n.prefix(), n.local(), n.namespace()))
    }

    /// The root element the tokens fold into, built by value.
    fn fold(input: &[u8], limits: &XmlLimits) -> Result<Element, XmlError> {
        scan(input, limits, |reader| {
            let mut stack: Vec<(Arc<Head>, Vec<Node>)> = Vec::new();
            while let Some(token) = reader.next()? {
                let node = match token {
                    Token::Start(tag) => {
                        let head = Head {
                            name: name(tag.name()),
                            namespaces: tag
                                .namespaces()
                                .map(|(prefix, uri)| NamespaceDecl {
                                    prefix: prefix.map(Atom::from),
                                    uri: Atom::from(uri),
                                })
                                .collect(),
                            attributes: tag
                                .attributes()
                                .map(|(n, value)| Attribute {
                                    name: name(n),
                                    value: Atom::from(value),
                                })
                                .collect(),
                        };
                        stack.push((Arc::new(head), Vec::new()));
                        continue;
                    }
                    Token::End => {
                        let Some((head, children)) = stack.pop() else {
                            return Err(XmlError::Syntax {
                                offset: 0,
                                message: "test: an end with no start",
                            });
                        };
                        let element = Element::from_head(head, Children::from_vec(children));
                        if stack.is_empty() {
                            return Ok(element);
                        }
                        Node::Element(Arc::new(element))
                    }
                    Token::Text(t) => Node::Text(Atom::from(t)),
                    Token::Comment(c) => Node::Comment(Atom::from(c)),
                    Token::Pi { target, data } => Node::Pi(Arc::new(Pi {
                        target: Atom::from(target),
                        data: Atom::from(data),
                    })),
                    Token::Entity(e) => Node::EntityRef(Atom::from(e)),
                };
                if let Some(parent) = stack.last_mut() {
                    parent.1.push(node);
                }
            }
            Err(XmlError::Syntax {
                offset: 0,
                message: "test: the tokens ran out",
            })
        })
    }

    fn same(input: &str, limits: &XmlLimits) {
        let tree = parse(input.as_bytes(), limits);
        let folded = fold(input.as_bytes(), limits);
        match (tree, folded) {
            (Ok(tree), Ok(folded)) => assert_eq!(folded, **tree.root(), "{input}"),
            (Err(a), Err(b)) => assert_eq!(a, b, "{input}"),
            (tree, folded) => panic!("{input}: {tree:?} against {folded:?}"),
        }
    }

    #[test]
    fn scan_folds_to_the_tree() {
        let limits = XmlLimits::default();
        for input in [
            "<a/>",
            "<?xml version=\"1.0\"?>\n<!-- c --><a x='1'>t&amp;u<![CDATA[<v>]]>w\r\n<b/><c:d xmlns:c='u'><c:e c:f='&#65;'/></c:d><?p q\r\nr?>x</a><!-- after -->",
            "<w xmlns='m'><r><c r='A1' t='s'><v>0</v></c><c><f>SUM(A1)</f><v>1</v></c></r>\n<r/></w>",
            "<a xmlns='u' xmlns:p='v' p:x='1' y='a&#9;b&#10;c\td'><b xmlns=''><p:c/></b><p:d xmlns:p='w' p:e='2'/><p:f/></a>",
            "<a xml:lang='en' xmlns:xml='http://www.w3.org/XML/1998/namespace'>&lt;&gt;&quot;&apos;&#x1F600;</a>",
            "<a><!--x--><!--y-->t<?q?></a>",
            "<?xml version='1.0' standalone='no'?><!DOCTYPE a SYSTEM 'x.dtd'><a>t&e;u&f;<b>&g;</b></a>",
        ] {
            same(input, &limits);
        }
    }

    #[test]
    fn errors_are_the_tree_parser_s() {
        let limits = XmlLimits::default();
        for input in [
            "<a><b></a>",
            "<a>",
            "<a/><b/>",
            "<a/>x",
            "<a x='1' x='2'/>",
            "<a xmlns:p='u' xmlns:q='u' p:x='1' q:x='2'/>",
            "<p:a/>",
            "<a p:x='1'/>",
            "<a>&undefined;</a>",
            "<a x='&undefined;'/>",
            "<a>]]></a>",
            "<a><!-- -- --></a>",
            "<a><!DOCTYPE></a>",
            "<a><?xml x?></a>",
            "<a xmlns:xml='other'/>",
            "<a xmlns:p=''/>",
            "<a:b:c/>",
            "<a b:c:d='1'/>",
            "<a x='<'/>",
            "<a x=1/>",
            "<a x='1'y='2'/>",
            "",
            "text",
        ] {
            same(input, &limits);
        }
        let many: String = (0..40).map(|k| format!(" a{k}='1'")).collect();
        same(&format!("<r{many} a3='2'/>"), &limits);
        same(&format!("<r xmlns:p='u' xmlns:q='u'{many} p:z='1' q:z='2'/>"), &limits);
    }

    #[test]
    fn limits_are_the_tree_parser_s() {
        let input = "<a x='12345'><b><c>text &amp; more</c></b><!--c--><d y='1' z='2' w='3'/>tail</a>";
        let base = XmlLimits::default();
        for limits in [
            XmlLimits { max_depth: 2, ..base },
            XmlLimits { max_nodes: 4, ..base },
            XmlLimits { max_nodes: 7, ..base },
            XmlLimits {
                max_text_len: 5,
                ..base
            },
            XmlLimits {
                max_attribute_len: 3,
                ..base
            },
            XmlLimits {
                max_name_len: 0,
                ..base
            },
            XmlLimits {
                max_attributes: 2,
                ..base
            },
        ] {
            same(input, &limits);
        }
    }

    #[test]
    fn tags_read_names_and_values_borrowed() {
        let input = "<a xmlns='u' xmlns:p='v'><c r='A1' p:s='x&amp;y'/></a>";
        let seen = scan(input.as_bytes(), &XmlLimits::default(), |reader| {
            let mut seen = Vec::new();
            while let Some(token) = reader.next()? {
                if let Token::Start(tag) = token {
                    seen.push((
                        tag.name().namespace().map(str::to_owned),
                        tag.attribute(None, "r").map(str::to_owned),
                        tag.attribute(Some("v"), "s").map(str::to_owned),
                        tag.is(Some("u"), "c"),
                    ));
                }
            }
            Ok(seen)
        })
        .ok();
        assert_eq!(
            seen,
            Some(vec![
                (Some("u".to_owned()), None, None, false),
                (
                    Some("u".to_owned()),
                    Some("A1".to_owned()),
                    Some("x&y".to_owned()),
                    true
                ),
            ])
        );
    }

    #[test]
    fn element_is_the_tree_parser_s() {
        let input = "<a xmlns='u'><x/><b xmlns:p='v' p:k='1'>t<!--c--><c>&amp;</c><?p d?></b><e/></a>";
        let tree = parse(input.as_bytes(), &XmlLimits::default()).ok();
        let expected = tree.as_ref().and_then(|t| t.root().children().iter().nth(1).cloned());
        let got = scan(input.as_bytes(), &XmlLimits::default(), |reader| {
            let mut got = None;
            while let Some(token) = reader.next()? {
                if matches!(&token, Token::Start(tag) if tag.name().local() == "b") {
                    got = Some(Node::Element(Arc::new(reader.element()?)));
                }
            }
            Ok(got)
        })
        .ok()
        .flatten();
        assert!(expected.is_some());
        assert_eq!(got, expected);
        let refused = scan(b"<a>t<b/></a>", &XmlLimits::default(), |reader| {
            reader.next()?;
            reader.next()?;
            reader.element()
        });
        assert!(refused.is_err(), "text was the last token");
    }

    #[test]
    fn skip_reads_past_an_element() {
        let input = "<a><b><c/>t<d>u</d></b><e/></a>";
        let names = scan(input.as_bytes(), &XmlLimits::default(), |reader| {
            let mut names = Vec::new();
            while let Some(token) = reader.next()? {
                if let Token::Start(tag) = token {
                    let local = tag.name().local().to_owned();
                    let skip = local == "b";
                    names.push(local);
                    if skip {
                        reader.skip()?;
                    }
                }
            }
            Ok(names)
        })
        .ok();
        assert_eq!(names, Some(vec!["a".to_owned(), "b".to_owned(), "e".to_owned()]));
    }

    /// A token, owned.
    #[derive(Debug, Clone, PartialEq)]
    enum Owned {
        Start(
            String,
            Option<String>,
            Vec<(String, Option<String>, String)>,
            Vec<(Option<String>, String)>,
        ),
        End,
        Text(String),
        Comment(String),
        Pi(String, String),
        Entity(String),
    }

    fn owned(token: &Token<'_>) -> Owned {
        match token {
            Token::Start(tag) => Owned::Start(
                tag.name().qualified().to_owned(),
                tag.name().namespace().map(str::to_owned),
                tag.attributes()
                    .map(|(n, v)| (n.qualified().to_owned(), n.namespace().map(str::to_owned), v.to_owned()))
                    .collect(),
                tag.namespaces()
                    .map(|(p, u)| (p.map(str::to_owned), u.to_owned()))
                    .collect(),
            ),
            Token::End => Owned::End,
            Token::Text(t) => Owned::Text((*t).to_owned()),
            Token::Comment(c) => Owned::Comment((*c).to_owned()),
            Token::Pi { target, data } => Owned::Pi((*target).to_owned(), (*data).to_owned()),
            Token::Entity(e) => Owned::Entity((*e).to_owned()),
        }
    }

    /// Every token to the end, and how the scan ended.
    fn rest(reader: &mut Scan<'_>) -> (Vec<Owned>, Result<(), XmlError>) {
        let mut tokens = Vec::new();
        loop {
            match reader.next() {
                Ok(Some(token)) => tokens.push(owned(&token)),
                Ok(None) => return (tokens, Ok(())),
                Err(error) => return (tokens, Err(error)),
            }
        }
    }

    /// A full scan: its tokens, how it ended, and a mark after each token where one is taken
    /// (with how many tokens came before it).
    type Marked = (Vec<Owned>, Result<(), XmlError>, Vec<(usize, Mark)>);

    fn marked(text: &PartText, limits: &XmlLimits) -> Marked {
        let mut tokens = Vec::new();
        let mut marks = Vec::new();
        let end = scan_text(text, limits, |reader| loop {
            match reader.next()? {
                Some(token) => tokens.push(owned(&token)),
                None => return Ok(()),
            }
            if let Some(mark) = reader.mark() {
                marks.push((tokens.len(), mark));
            }
        });
        (tokens, end, marks)
    }

    /// From every mark the full scan takes, reading on gives the tokens and the end it gave.
    fn resumes_alike(input: &[u8], limits: &XmlLimits) -> usize {
        let text = PartText::decode(input).unwrap();
        let (tokens, end, marks) = marked(&text, limits);
        for (at, mark) in &marks {
            let (after, resumed_end) = resume(&text, limits, mark, |reader| Ok(rest(reader))).unwrap();
            assert_eq!(after, tokens[*at..], "{input:?} from token {at}");
            assert_eq!(resumed_end, end, "{input:?} from token {at}");
        }
        marks.len()
    }

    #[test]
    fn a_resumed_scan_reads_on_as_the_full_scan() {
        let limits = XmlLimits::default();
        for input in [
            "<?xml version=\"1.0\"?>\n<!-- c --><a x='1'>t&amp;u<![CDATA[<v>]]>w\r\n<b/><c:d xmlns:c='u'><c:e c:f='&#65;'/></c:d><?p q\r\nr?>x</a><!-- after -->",
            "<w xmlns='m'><r><c r='A1' t='s'><v>0</v></c><c><f>SUM(A1)</f><v>1</v></c></r>\n<r/></w>",
            "<?xml version='1.0' standalone='no'?><!DOCTYPE a SYSTEM 'x.dtd'><a>t&e;u&f;<b>&g;</b></a>",
            "<a><b></a>",
            "<a><b/>t<c>",
            "<a/>",
        ] {
            resumes_alike(input.as_bytes(), &limits);
        }
    }

    #[test]
    fn a_resumed_scan_keeps_the_namespace_scope() {
        let limits = XmlLimits::default();
        // prefixes declared on the root, a default namespace, and both redeclared mid-part
        let input = "<x:ws xmlns:x='m' xmlns='d' xmlns:r='rel'><x:data><x:row r:id='1'><c/></x:row>\
            <x:row xmlns:x='other' xmlns='d2'><x:c r:id='2'/><c/></x:row><x:row><x:c/><c/></x:row>\
            <row xmlns=''><c/></row></x:data><x:tail/></x:ws>";
        assert!(resumes_alike(input.as_bytes(), &limits) > 10);
        // a prefix declared inside the part and used after a mark taken under it
        let undeclared = "<a xmlns:p='u'><b xmlns:q='v'><q:c/>t</b><q:d/></a>";
        let text = PartText::decode(undeclared.as_bytes()).unwrap();
        let (_, end, _) = marked(&text, &limits);
        assert!(matches!(end, Err(XmlError::UndefinedPrefix { .. })));
        resumes_alike(undeclared.as_bytes(), &limits);
    }

    #[test]
    fn a_resumed_scan_reads_utf16_parts() {
        let limits = XmlLimits::default();
        let xml = "<?xml version='1.0' encoding='UTF-16'?><a xmlns='u'><b k='\u{e9}'>\u{1F600} t</b><b/>x</a>";
        let words: Vec<u16> = xml.encode_utf16().collect();
        let mut le = vec![0xFF, 0xFE];
        le.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        let mut be = vec![0xFE, 0xFF];
        be.extend(words.iter().flat_map(|w| w.to_be_bytes()));
        for input in [le, be] {
            assert!(resumes_alike(&input, &limits) > 3);
        }
    }

    #[test]
    fn a_part_owned_is_decoded_as_one_borrowed() {
        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("<a>\u{e9}</a>".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        let inputs: [&[u8]; 6] = [
            b"<a>t</a>",
            b"\xEF\xBB\xBF<a>\xC3\xA9</a>",
            &utf16,
            b"<?xml version='1.0' encoding='ISO-8859-1'?><a>\xE9</a>",
            b"<a>\xFF</a>",
            b"<a>\x01</a>",
        ];
        for input in inputs {
            let owned = PartText::decode_owned(input.to_vec()).map(|t| t.as_str().to_owned());
            let borrowed = PartText::decode(input).map(|t| t.as_str().to_owned());
            assert_eq!(format!("{owned:?}"), format!("{borrowed:?}"));
        }
        assert_eq!(
            PartText::decode_owned(b"\xEF\xBB\xBF<a/>".to_vec()).unwrap().as_str(),
            "<a/>"
        );
    }

    #[test]
    fn a_resumed_scan_counts_the_nodes_before_its_mark() {
        let input = "<a><b/><b/><b/><b/><b/><b/></a>";
        for max_nodes in 1..9 {
            resumes_alike(
                input.as_bytes(),
                &XmlLimits {
                    max_nodes,
                    ..XmlLimits::default()
                },
            );
        }
        resumes_alike(
            input.as_bytes(),
            &XmlLimits {
                max_depth: 2,
                ..XmlLimits::default()
            },
        );
    }

    #[test]
    fn a_mark_is_taken_between_tokens_only() {
        let input = "<!DOCTYPE a SYSTEM 'x.dtd'><a>t&e;<b/></a>";
        let text = PartText::decode(input.as_bytes()).unwrap();
        let other = PartText::decode(format!("{input}  ").as_bytes()).unwrap();
        let mut seen = Vec::new();
        let _ = scan_text(&text, &XmlLimits::default(), |reader| {
            seen.push(reader.mark().is_some());
            while reader.next()?.is_some() {
                seen.push(reader.mark().is_some());
            }
            Ok(())
        });
        // before the root; after its start; after text with an entity due; after the entity;
        // after `<b/>`'s start (its end due); after that end; after the root's end
        assert_eq!(seen, [false, true, false, true, false, true, false]);
        let mark = scan_text(&text, &XmlLimits::default(), |reader| {
            reader.next()?;
            Ok(reader.mark())
        })
        .unwrap()
        .unwrap();
        assert_eq!((mark.offset(), mark.depth()), (input.find("<a>").unwrap() + 3, 1));
        assert!(resume(&other, &XmlLimits::default(), &mark, |_| Ok(())).is_err());
    }

    #[test]
    fn a_token_spans_the_offsets_around_it() {
        let input = "<a><v>12</v><v><![CDATA[3]]>&#52;</v><e/></a>";
        let text = PartText::decode(input.as_bytes()).unwrap();
        let spans = scan_text(&text, &XmlLimits::default(), |reader| {
            let mut spans = Vec::new();
            let mut before = reader.offset();
            while let Some(token) = reader.next()? {
                let kind = match token {
                    Token::Start(tag) => tag.name().local().to_owned(),
                    Token::Text(t) => format!("'{t}'"),
                    Token::End => "/".to_owned(),
                    _ => "?".to_owned(),
                };
                spans.push((kind, &input[before..reader.offset()]));
                before = reader.offset();
            }
            Ok(spans)
        })
        .unwrap();
        let spans: Vec<(&str, &str)> = spans.iter().map(|(k, s)| (k.as_str(), *s)).collect();
        assert_eq!(
            spans,
            [
                ("a", "<a>"),
                ("v", "<v>"),
                ("'12'", "12"),
                ("/", "</v>"),
                ("v", "<v>"),
                ("'34'", "<![CDATA[3]]>&#52;"),
                ("/", "</v>"),
                ("e", "<e/>"),
                ("/", ""),
                ("/", "</a>"),
            ]
        );
    }
}
