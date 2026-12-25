//! Owns: a sheet part's rows found without the scanner ([`rows`]): the same [`SheetRows`] the
//! token pass finds ([`super::rows`]: the same pieces, keys, spans, skeleton and what a whole
//! pass's facts give of the cells, [`super::notes`]), for a part whose rows are written in the plainest form, read from its bytes
//! ([`ooxml_xml::plain_tag`], [`ooxml_xml::plain_text`]) at the cost of inflating it and
//! looking at each byte about once. A first write on an opened version indexes the sheet this
//! way (efficiency E3, part 2).
//!
//! **What it takes**, beside the plain form of every tag and text in `sheetData`:
//! - a part in UTF-8 whose text before `sheetData` holds no comment, CDATA section, document
//!   type or processing instruction but its declaration, its `sheetData` a child of its root
//!   written `<sheetData>` (no attribute), unprefixed, the root's first `sheetData`;
//! - in `sheetData`, rows (`<row r="n">`, `r` a number past the last, on the grid) and text
//!   between them (each at most [`MOST_TEXT_BETWEEN`] bytes);
//! - in a row, unprefixed elements only, each attribute's prefix declared on the root, text
//!   only as the whole content of an element, each start written `>` followed by something
//!   before its end, each cell's `r` (where it has one) a cell reference [`Cell::parse`] reads,
//!   and the `r`, `t` and `ref` read here written without a reference;
//! - depth and lengths well inside the limits the token pass applies, and its nodes (elements
//!   and texts, as the scanner counts them) at least [`NODE_MARGIN`] short of its limit.
//!
//! **Anything else declines** (`None`): the caller reads the part again with the token pass,
//! which finds what it finds today, its error or its [`super::rows::TreeReason`] included. It
//! never reads the part a second way.
//!
//! Asked for the cells too, it hands each tag and text it takes to [`super::filled`], which makes
//! the sheet's store of them: the first edit of a sheet reads it once.
//!
//! Must not: return rows the token pass would not return, build the sheet's tree, or hold the
//! part's text past the row being read (and the text around `sheetData`).

use super::filled::Filled;
use super::notes::CellNotes;
use super::rows::{data_place, Backing, SheetRows, TEXT};
use super::SheetStore;
use crate::address::MAX_ROW;
use crate::Cell;
use ooxml_base::held::SHEET_ROWS;
use ooxml_base::pystr::py_int;
use ooxml_opc::{Piece, Pieces};
use ooxml_xml::{parse, plain_tag, plain_text, plain_text_into, utf8_start, Limits, PlainKind, PlainTag};
use std::io::Read;

/// The most bytes of text between two rows taken (more: declined).
pub(crate) const MOST_TEXT_BETWEEN: usize = 4096;
/// The most elements open inside a row (more: declined).
const MOST_DEPTH: usize = 16;
/// The nodes short of the limit a part must stay (nearer: declined).
const NODE_MARGIN: usize = 16;
/// What one read asks of the source.
pub(crate) const READ: usize = 256 << 10;
/// The most text before `sheetData` taken (more: declined).
const MOST_HEAD: usize = 16 << 20;

/// The rows of the part read from `source` (its bytes in `backing`), within `limits`, or
/// `None`: declined (see the module). With `cells`, the part's name, the store of its cells too,
/// where they are kept ([`super::filled`]).
pub(super) fn rows(
    source: Box<dyn Read + Send>,
    backing: Backing,
    limits: &Limits,
    cells: Option<&str>,
) -> Option<(SheetRows, Option<SheetStore>)> {
    let mut text = Text::new(source, READ);
    let (head, elements_before, mut at) = head(&mut text)?;
    let mut pass = Pass {
        limits,
        backing,
        pieces: Vec::new(),
        notes: CellNotes::default(),
        filled: cells.map(|_| Filled::new()),
        last_number: 0,
        nodes: 0,
        prefixes: Vec::new(),
        open: Vec::new(),
    };
    // sheetData's children, up to its end tag
    let end = loop {
        let rest = text.bytes.get(at..)?;
        let whole = match rest.first() {
            None => None,
            Some(b'<') if rest.starts_with(b"</") => {
                if rest.starts_with(b"</sheetData>") {
                    break at;
                }
                if rest.len() >= 12 || text.ended {
                    return None;
                }
                None
            }
            Some(b'<') => row_end(rest, limits)?.map(|n| {
                let row = rest.get(..n);
                (n, row.map(|r| (r, true)))
            }),
            Some(_) => match rest.iter().position(|&b| b == b'<') {
                Some(n) => Some((n, rest.get(..n).map(|r| (r, false)))),
                None if rest.len() > MOST_TEXT_BETWEEN => return None,
                None => None,
            },
        };
        match whole {
            Some((n, Some((bytes, true)))) => {
                pass.row(bytes, text.base + at)?;
                at += n;
            }
            Some((n, Some((bytes, false)))) => {
                let run = std::str::from_utf8(bytes).ok()?;
                if n > MOST_TEXT_BETWEEN || !plain_text(run, limits) {
                    return None;
                }
                pass.count(1)?;
                pass.pieces
                    .push(pass.backing.piece(text.base + at..text.base + at + n, TEXT, None));
                at += n;
            }
            Some((_, None)) => return None,
            // more is needed
            None if text.ended => return None,
            None => at = text.more(at)?,
        }
    };
    let tail = text.rest(end)?;
    pass.finish(head, &tail, elements_before, cells.unwrap_or_default())
}

/// The part's text read so far that is still needed.
pub(super) struct Text {
    source: Box<dyn Read + Send>,
    pub(super) bytes: Vec<u8>,
    /// The part's offset of `bytes`' first.
    base: usize,
    pub(super) ended: bool,
    /// What one read asks of the source.
    window: usize,
}

impl Text {
    pub(super) fn new(source: Box<dyn Read + Send>, window: usize) -> Text {
        Text {
            source,
            bytes: Vec::new(),
            base: 0,
            ended: false,
            window,
        }
    }

    /// More of the part read, the bytes before `at` let go of (in steps); where `at` is now.
    pub(super) fn more(&mut self, at: usize) -> Option<usize> {
        let mut at = at;
        // what is read and done with is let go before more is read: only the row (or text)
        // being read is held, past the text before `sheetData` (kept whole for the skeleton)
        if at > 0 {
            self.bytes.drain(..at);
            self.base += at;
            at = 0;
        }
        let had = self.bytes.len();
        self.bytes.resize(had + self.window, 0);
        let n = loop {
            match self.source.read(self.bytes.get_mut(had..)?) {
                Ok(n) => break n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        };
        self.bytes.truncate(had + n);
        self.ended = n == 0;
        Some(at)
    }
}

impl Text {
    /// The rest of the part from `at` on, read to its end.
    pub(super) fn rest(mut self, at: usize) -> Option<Vec<u8>> {
        let mut rest = self.bytes.split_off(at);
        self.source.read_to_end(&mut rest).ok()?;
        Some(rest)
    }
}

/// The part's text up to and with `sheetData`'s start tag (kept for the skeleton), how many
/// elements of the root come before it, and where its content starts in `text`'s bytes.
pub(super) fn head(text: &mut Text) -> Option<(Vec<u8>, usize, usize)> {
    const START: &[u8] = b"<sheetData>";
    let found = loop {
        if let Some(at) = text.bytes.windows(START.len()).position(|w| w == START) {
            break at;
        }
        if text.ended || text.bytes.len() > MOST_HEAD {
            return None;
        }
        text.more(0)?;
    };
    let from = utf8_start(&text.bytes)?;
    let head = text.bytes.get(from..found)?;
    // its first `sheetData`, and no markup that could hide one
    let declaration = head
        .starts_with(b"<?xml ")
        .then(|| head.windows(2).position(|w| w == b"?>"));
    let markup_from = match declaration {
        Some(Some(end)) => end + 2,
        Some(None) => return None,
        None => 0,
    };
    let markup = head.get(markup_from..)?;
    if markup.windows(2).any(|w| w == b"<!" || w == b"<?") || markup.windows(10).any(|w| w == b"<sheetData") {
        return None;
    }
    let elements_before = root_children(markup)?;
    let content = found + START.len();
    Some((text.bytes.get(..content)?.to_vec(), elements_before, content))
}

/// How many elements are children of the root in `markup` (the root's start, and what
/// follows it up to a child about to start), where the next tag would be a child of the root.
fn root_children(markup: &[u8]) -> Option<usize> {
    let (mut depth, mut children, mut at) = (0usize, 0usize, 0usize);
    while let Some(k) = markup.get(at..)?.iter().position(|&b| b == b'<') {
        let start = at + k;
        // the tag's end, its quoted values passed over
        let mut quote = None;
        let mut end = None;
        for (i, &b) in markup.get(start..)?.iter().enumerate() {
            match (quote, b) {
                (None, b'"' | b'\'') => quote = Some(b),
                (Some(q), _) if b == q => quote = None,
                (None, b'>') => {
                    end = Some(start + i);
                    break;
                }
                _ => {}
            }
        }
        let end = end?;
        let tag = markup.get(start..=end)?;
        if tag.starts_with(b"</") {
            depth = depth.checked_sub(1)?;
        } else {
            if depth == 1 {
                children += 1;
            }
            if !tag.ends_with(b"/>") {
                depth += 1;
            }
        }
        at = end + 1;
    }
    (depth == 1).then_some(children)
}

/// Where the row starting `bytes` ends (its length), `Some(None)` where it does not end in
/// `bytes`; `None` where it does not start with a plain start tag of a row (declined).
fn row_end(bytes: &[u8], limits: &Limits) -> Option<Option<usize>> {
    let Some(gt) = bytes.iter().position(|&b| b == b'>') else {
        return (bytes.len() < MOST_HEAD).then_some(None);
    };
    let first = plain_tag(std::str::from_utf8(bytes.get(..=gt)?).ok()?, limits)?;
    match (first.name(), first.kind()) {
        ("row", PlainKind::Empty) => return Some(Some(gt + 1)),
        ("row", PlainKind::Start) => {}
        _ => return None,
    }
    // no `<` is in a plain text or value: the first `</row>` ends it (or it is declined)
    let mut from = gt;
    while let Some(k) = bytes.get(from..)?.iter().position(|&b| b == b'<') {
        let at = from + k;
        if bytes.get(at..at + 6).is_some_and(|t| t == b"</row>") {
            return Some(Some(at + 6));
        }
        from = at + 1;
    }
    (bytes.len() < MOST_HEAD).then_some(None)
}

/// What the pass found so far.
struct Pass<'l> {
    limits: &'l Limits,
    backing: Backing,
    pieces: Vec<Piece>,
    notes: CellNotes,
    /// The cells, where they are asked for and kept so far.
    filled: Option<Filled>,
    last_number: i64,
    /// The nodes met in `sheetData` (each element and text, as the scanner counts them).
    nodes: usize,
    /// The attributes' prefixes met in the rows, each once.
    prefixes: Vec<String>,
    /// The elements open in the row being read (kept from row to row, not to allocate).
    open: Vec<(usize, usize)>,
}

impl Pass<'_> {
    /// What was met, handed to the cells kept: let go of where they are not to be.
    fn fill(&mut self, met: impl FnOnce(&mut Filled) -> Option<()>) {
        if self.filled.as_mut().is_some_and(|filled| met(filled).is_none()) {
            self.filled = None;
        }
    }

    /// `n` more nodes; `None` past the limit.
    fn count(&mut self, n: usize) -> Option<()> {
        self.nodes += n;
        (self.nodes <= self.limits.max_nodes).then_some(())
    }

    /// Each attribute's prefix of `tag` noted.
    fn prefixes(&mut self, tag: &PlainTag<'_>) -> Option<()> {
        if !tag.has_prefixed() {
            return self.count(1);
        }
        for (name, _) in tag.attributes() {
            if let Some((prefix, _)) = name.split_once(':') {
                if !self.prefixes.iter().any(|p| p == prefix) {
                    if self.prefixes.len() >= 16 {
                        return None;
                    }
                    self.prefixes.push(prefix.to_owned());
                }
            }
        }
        self.count(1)
    }

    /// The row `bytes` (the part's bytes from `offset`), read whole.
    fn row(&mut self, bytes: &[u8], offset: usize) -> Option<()> {
        let text = std::str::from_utf8(bytes).ok()?;
        let limits = self.limits;
        let (first, number) = self.row_start(text)?;
        let mut row = Row::default();
        let mut at = first.len();
        if first.kind() == PlainKind::Start {
            // the names of the elements open inside the row; whether the last thing read was
            // a start tag written `>`, and whether text followed it
            let mut open = std::mem::take(&mut self.open);
            open.clear();
            // each by its place in the row's text
            open.push((1, 4));
            let (mut started, mut texted) = (true, false);
            while !open.is_empty() {
                let rest = text.get(at..)?;
                if !rest.starts_with('<') {
                    let n = rest.find('<')?;
                    let run = rest.get(..n)?;
                    if !started || !plain_text(run, limits) {
                        return None;
                    }
                    if self.notes.taking() {
                        plain_text_into(run, self.notes.value_text());
                    }
                    self.fill(|filled| filled.text(run));
                    self.count(1)?;
                    (started, texted) = (false, true);
                    at += n;
                    continue;
                }
                // the end of the element open last, its name as its start tag gave it: no more
                // to check
                if let Some(n) = closes_last(text, rest, &open) {
                    // a start written `>` with nothing before its end is not the writer's
                    if started {
                        return None;
                    }
                    open.pop();
                    self.ended(open.len(), &mut row);
                    (started, texted) = (false, false);
                    at += n;
                    continue;
                }
                let tag = plain_tag(rest, limits)?;
                let name = (at + 1, at + 1 + tag.name().len());
                at += tag.len();
                if texted && tag.kind() != PlainKind::End {
                    return None;
                }
                match tag.kind() {
                    PlainKind::End => {
                        // a start written `>` with nothing before its end is not the writer's
                        let opened = open.pop().and_then(|(from, to)| text.get(from..to));
                        if started || opened != Some(tag.name()) {
                            return None;
                        }
                        self.ended(open.len(), &mut row);
                        (started, texted) = (false, false);
                    }
                    PlainKind::Start | PlainKind::Empty => {
                        if tag.name().contains(':') || open.len() >= MOST_DEPTH || open.len() + 3 >= limits.max_depth {
                            return None;
                        }
                        self.prefixes(&tag)?;
                        self.child(&tag, open.len(), &mut row)?;
                        if tag.kind() == PlainKind::Start {
                            open.push(name);
                            (started, texted) = (true, false);
                        } else {
                            self.ended(open.len(), &mut row);
                            (started, texted) = (false, false);
                        }
                    }
                }
            }
            self.open = open;
        }
        if at != bytes.len() {
            return None;
        }
        let piece = self.backing.piece(offset..offset + at, number, row.columns);
        self.pieces.push(piece);
        Some(())
    }

    /// The start tag of the row `text` and its number, where it is a row's numbered past the
    /// last row's; noted.
    fn row_start<'t>(&mut self, text: &'t str) -> Option<(PlainTag<'t>, i64)> {
        let first = plain_tag(text, self.limits)?;
        let number = plain_value(&first, "r").and_then(py_int)?;
        if first.name() != "row"
            || first.kind() == PlainKind::End
            || number <= self.last_number
            || number > i64::from(MAX_ROW)
        {
            return None;
        }
        self.last_number = number;
        self.prefixes(&first)?;
        self.notes.row(u32::try_from(number).ok()?);
        self.fill(|filled| filled.row(&first));
        Some((first, number))
    }

    /// An element of a row ended, `open` elements still open (the row's own at 1): a cell's
    /// end noted.
    fn ended(&mut self, open: usize, row: &mut Row) {
        if open == 1 && std::mem::take(&mut row.in_cell) {
            self.notes.cell_end();
        } else {
            self.notes.other();
        }
        self.fill(|filled| {
            filled.ended(open);
            Some(())
        });
    }

    /// A child element `tag` starting inside a row, `depth` elements open (the row's own
    /// child at 1), noted as [`CellNotes::token`] notes its start.
    fn child(&mut self, tag: &PlainTag<'_>, depth: usize, row: &mut Row) -> Option<()> {
        self.fill(|filled| filled.start(tag, depth));
        if depth == 1 {
            row.in_cell = tag.name() == "c";
            if !row.in_cell {
                self.notes.other_child();
                return Some(());
            }
            let reference = written_plainly(tag.attribute("r"))?;
            self.notes.cell(reference, written_plainly(tag.attribute("t"))?);
            row.column = match reference.filter(|r| !r.is_empty()) {
                None => row.column.saturating_add(1),
                Some(given) => Cell::parse(given).ok()?.column,
            };
            let c = row.column;
            row.columns = Some(row.columns.map_or((c, c), |(lo, hi)| (lo.min(c), hi.max(c))));
        } else if depth == 2 && tag.name() == "f" {
            let kind = written_plainly(tag.attribute("t"))?;
            let reference = written_plainly(tag.attribute("ref"))?;
            self.notes.formula(kind, reference);
        } else if depth == 2 && tag.name() == "v" {
            self.notes.value();
        } else if depth == 2 && tag.name() == "is" {
            self.notes.inline();
        } else {
            self.notes.other();
        }
        Some(())
    }

    /// The rows found and the store of `part`'s cells, with the skeleton from `head` and `tail`
    /// (`elements_before` of the
    /// root's elements before `sheetData`).
    fn finish(
        self,
        mut head: Vec<u8>,
        tail: &[u8],
        elements_before: usize,
        part: &str,
    ) -> Option<(SheetRows, Option<SheetStore>)> {
        if !self.backing.ready() {
            return None;
        }
        head.extend_from_slice(tail);
        // the part's nodes within the limit, with a margin: the skeleton's own counted by its
        // parse within what the rows left
        let left = Limits {
            max_nodes: self.limits.max_nodes.checked_sub(self.nodes + NODE_MARGIN)?,
            ..*self.limits
        };
        let skeleton = parse(&head, &left).ok()?;
        let data = data_place(&skeleton)?;
        let root = skeleton.root();
        let before = root
            .children()
            .iter()
            .take(data)
            .filter(|n| n.as_element().is_some())
            .count();
        if before != elements_before {
            return None;
        }
        // every prefix an attribute uses, declared on the root
        let declared =
            |prefix: &str| prefix == "xml" || root.namespaces().iter().any(|ns| ns.prefix.as_deref() == Some(prefix));
        if !self.prefixes.iter().all(|p| declared(p)) {
            return None;
        }
        let (nodes, limits) = (self.nodes, self.limits);
        let store = self.filled.and_then(|filled| filled.store(part, head, nodes, limits));
        let rows = SheetRows {
            skeleton,
            data,
            children: Pieces::charged(Vec::new(), self.pieces, Vec::new(), &SHEET_ROWS),
            cells: Some(std::sync::Arc::new(self.notes.facts())),
        };
        Some((rows, store))
    }
}

/// The row being read.
#[derive(Default)]
struct Row {
    column: u32,
    columns: Option<(u32, u32)>,
    in_cell: bool,
}

/// The length of the end tag `rest` starts with, where it ends the element open last (`open`'s
/// last, by its name's place in `text`): `</name>`, the name as its start tag wrote it.
fn closes_last(text: &str, rest: &str, open: &[(usize, usize)]) -> Option<usize> {
    let &(from, to) = open.last()?;
    let opened = text.get(from..to)?;
    let after = rest.strip_prefix("</")?.strip_prefix(opened)?;
    after.starts_with('>').then_some(opened.len() + 3)
}

/// The value of `tag`'s attribute `name` where it is written without a reference (as the
/// scanner reads it then).
fn plain_value<'a>(tag: &PlainTag<'a>, name: &str) -> Option<&'a str> {
    tag.attribute(name).filter(|v| !v.contains('&'))
}

/// An attribute's value `given` (as written), where it has none or one written without a
/// reference: `Some(None)` and `Some(Some(value))`; `None` for one with a reference (declined).
fn written_plainly(given: Option<&str>) -> Option<Option<&str>> {
    match given {
        Some(value) if value.contains('&') => None,
        given => Some(given),
    }
}

/// What the plain pass and the token pass find of the sheet part `text` within `limits`:
/// `Ok(true)` where the plain pass takes it and finds what the token pass finds, and the facts
/// told from its notes of the cells ([`super::notes::CellFacts::sheet_facts`], the shared strings holding
/// `strings` items) are those a whole pass finds ([`crate::cells::part_facts`]) where they
/// are told, and the store it makes of the cells, where it does, is the one a read of the part
/// makes; `Ok(false)` where it declines; what differs otherwise (the differential fuzz
/// target and tests).
///
/// # Errors
/// What differs, where the plain pass takes the part.
pub fn agree(text: &[u8], limits: &Limits, strings: usize) -> Result<bool, String> {
    let bytes: std::sync::Arc<[u8]> = std::sync::Arc::from(text);
    let source =
        |b: &std::sync::Arc<[u8]>| -> Box<dyn Read + Send> { Box::new(std::io::Cursor::new(std::sync::Arc::clone(b))) };
    let backing = Backing::Held(std::sync::Arc::clone(&bytes));
    let Some((plain, store)) = rows(source(&bytes), backing, limits, Some("sheet")) else {
        return Ok(false);
    };
    if let Some(store) = store {
        let read = std::sync::Arc::new(SheetStore::build("sheet", source(&bytes), limits));
        read.decoded()
            .map_err(|e| format!("a store was made of a part no read takes: {e}"))?;
        if !store.is_as(&read) {
            return Err(format!("the stores differ: {:?} and {:?}", store.state(), read.state()));
        }
    }
    let token = SheetRows::token_pass(
        "sheet",
        source(&bytes),
        Backing::Held(std::sync::Arc::clone(&bytes)),
        limits,
    )
    .map_err(|reason| format!("the plain pass took a part the token pass edits as a tree ({reason:?})"))?;
    let shape = |rows: &SheetRows| {
        let pieces: Vec<_> = rows
            .children
            .iter()
            .map(|p| (p.key(), p.span(), p.bytes().map(|b| b.into_owned()).ok()))
            .collect();
        (rows.data, rows.skeleton.write(), pieces, rows.cells.clone())
    };
    let (mine, theirs) = (shape(&plain), shape(&token));
    if mine != theirs {
        return Err(format!("the passes differ:\nplain {mine:?}\ntoken {theirs:?}"));
    }
    let table = crate::book::SharedStrings::from_items((0..strings).map(|i| format!("made-up {i}")).collect());
    let whole = crate::cells::part_facts(text, limits, &table)
        .map_err(|e| format!("the whole pass refused a part the plain pass took: {e}"))?;
    let told = plain
        .cells
        .as_ref()
        .and_then(|cells| cells.sheet_facts(plain.skeleton.root(), strings));
    match told {
        Some(told) if told != whole => Err(format!("the facts differ:\ntold  {told:?}\nwhole {whole:?}")),
        _ => Ok(true),
    }
}
