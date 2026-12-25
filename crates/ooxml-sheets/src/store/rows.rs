//! Owns: [`SheetRows`] -- a sheet part as its rows' bytes: `sheetData`'s children as
//! [`Pieces`] of the part's own text (each row keyed by its number and spanning the columns
//! its cells take, each text between rows as it is), and the rest of the part as a
//! small tree, its `sheetData` empty (the skeleton). A writer edits a few rows of it
//! ([`crate::write`]'s held sheets) without building the sheet's tree, and saves the rows it
//! did not touch as they are: what writing the whole tree writes, because every row is
//! checked to be in the write contract's form already ([`Verbatim`]).
//!
//! This is the row index of the typed cell store (audit H2): the store's typed columns and
//! verbatim fallback are to be built on these pieces, not on a second index. It is made by one
//! streamed pass over the part -- the plain pass, which reads the bytes without the scanner,
//! where the part is written plainly ([`super::quick`]), else the token pass
//! ([`crate::store::facts`]'s walk) -- with the blocks of its array formulas noted as it goes
//! ([`super::arrays`]), or taken from the pieces an edit left ([`PartVersion::Pieces`]), so a
//! version's next edit does not scan again; it is held by the version (its part), and goes
//! with it.
//!
//! The pass holds no row's bytes: a row of a part as stored is a range of its archive entry
//! ([`Piece::marked`]), read again from the entry's marks when a writer reads or saves it
//! (`ooxml_zip::EntryMarks`, a mark every 512 KiB of the part); what is held is the index
//! (a piece per row) and the marks, charged to `memory_held`'s `sheet_rows`. A part held as
//! bytes is pointed into. The pass keeps the bytes of the token it weighs, and the part's
//! text around `sheetData`'s rows (the skeleton's). The pieces' chunks are the index: a row is found by number, and the
//! sheet's extent read, from what each chunk holds, and an edit makes only the chunks it
//! touches, so a version's next write costs the rows it writes, not the sheet's.
//!
//! A sheet it cannot hold this way is edited as a tree, for a reason it names
//! ([`TreeReason`]).
//!
//! Must not: build the sheet's tree, or keep rows whose bytes a written tree would not give.

use super::facts;
use super::notes::{CellFacts, CellNotes};
use crate::address::MAX_ROW;
use crate::items::is;
use crate::{Cell, SheetsError, SML_NS};
use ooxml_base::held::SHEET_ROWS;
use ooxml_base::pystr::py_int;
use ooxml_opc::{Package, PartVersion, Piece, Pieces};
use ooxml_xml::{parse, Limits, Token, Tree, Verbatim};
use ooxml_zip::EntryMarks;
use std::sync::{mpsc, Arc};

/// The key of a text between rows (a row's is its number, 1 and up).
pub(crate) const TEXT: i64 = ooxml_opc::NO_KEY;

/// Why a sheet is edited as a tree rather than as its rows' bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TreeReason {
    /// The version holds the sheet as a tree already.
    HeldAsTree,
    /// The part's text is not its bytes (an encoding other than UTF-8).
    Encoding,
    /// The part is not XML a scan reads (its error is the tree's to give).
    Unreadable,
    /// No `sheetData` (the tree's error to give).
    NoSheetData,
    /// `sheetData` holds something other than rows and text, or rows not numbered 1 and up
    /// in ascending order, each with its `r`.
    Unordered,
    /// A cell whose reference is not one.
    CellReference,
    /// Text not in the write contract's form (CDATA, a character reference, single quotes...).
    NotVerbatim,
    /// A shared formula's members were looked for (every row is read).
    SharedFormula,
    /// The cells of an area were listed (every row is read).
    Area,
    /// The unlocked cells were listed (every row is read).
    Unlocked,
    /// The sheet's whole tree was asked for.
    Root,
}

/// A sheet part as its rows' bytes; see the module.
#[derive(Debug, Clone)]
pub(crate) struct SheetRows {
    /// The part with `sheetData`'s children left out.
    pub(crate) skeleton: Tree,
    /// `sheetData`'s place among the root's children.
    pub(crate) data: usize,
    /// `sheetData`'s children, in order: rows keyed by number, texts by [`TEXT`].
    pub(crate) children: Pieces,
    /// What a whole pass's facts give of its cells (array blocks, used range, missing
    /// strings), where the pass that found the rows read them ([`super::notes`]); `None` for
    /// rows an edit left.
    pub(crate) cells: Option<Arc<CellFacts>>,
}

impl SheetRows {
    /// The sheet part they were found in, as an edit would leave it held had it written nothing.
    pub(crate) fn unwritten(&self) -> Option<PartVersion> {
        let (head, tail) = self.skeleton.write_around(self.data)?;
        Some(PartVersion::Pieces(self.children.spliced(head, Vec::new(), tail)))
    }

    /// The sheet `part` of `package` as its rows' bytes, or why it is edited as a tree: the
    /// version's own, or found by one pass over the part -- the plain one where it takes the
    /// part ([`super::quick`]), else the token pass (which then reads the part again).
    ///
    /// # Errors
    /// The part unreadable as bytes (a stored entry that does not inflate).
    pub(crate) fn of(package: &Package, part: &str) -> Result<Result<SheetRows, TreeReason>, SheetsError> {
        Ok(SheetRows::found(package, part, false)?.map(|(rows, _)| rows))
    }

    /// [`SheetRows::of`], and with `cells` the store of the sheet's cells, where the plain pass
    /// found the rows and kept them ([`super::filled`]).
    ///
    /// # Errors
    /// As [`SheetRows::of`].
    pub(crate) fn found(
        package: &Package,
        part: &str,
        cells: bool,
    ) -> Result<Result<WithCells, TreeReason>, SheetsError> {
        let limits = &package.limits().xml;
        match package.part(part) {
            Some(PartVersion::Pieces(pieces)) => {
                return Ok(SheetRows::from_pieces(pieces, limits).map(|rows| (rows, None)))
            }
            Some(PartVersion::Tree(_) | PartVersion::Unwritten(_)) => return Ok(Err(TreeReason::HeldAsTree)),
            _ if package.holds_tree(part) => return Ok(Err(TreeReason::HeldAsTree)),
            _ => {}
        }
        let Some((source, backing)) = SheetRows::source(package, part)? else {
            return Ok(Err(TreeReason::Unreadable));
        };
        if let Some(rows) = super::quick::rows(source, backing, limits, cells.then_some(part)) {
            return Ok(Ok(rows));
        }
        let Some((source, backing)) = SheetRows::source(package, part)? else {
            return Ok(Err(TreeReason::Unreadable));
        };
        Ok(SheetRows::token_pass(part, source, backing, limits).map(|rows| (rows, None)))
    }

    /// The part's bytes to read, and where its rows' bytes are; `None` where it has none.
    fn source(package: &Package, part: &str) -> Result<Option<(Source, Backing)>, SheetsError> {
        Ok(match package.part(part) {
            Some(PartVersion::Bytes(bytes)) => Some((
                Box::new(std::io::Cursor::new(Arc::clone(bytes))),
                Backing::Held(Arc::clone(bytes)),
            )),
            _ => package
                .marked_reader(part, &SHEET_ROWS)?
                .map(|(reader, marks)| (Box::new(reader) as Source, Backing::Marked(marks))),
        })
    }

    /// The rows found by the token pass over `source` (the part `part`, its bytes in
    /// `backing`), or why the sheet is a tree.
    pub(super) fn token_pass(
        part: &str,
        source: Box<dyn std::io::Read + Send>,
        backing: Backing,
        limits: &Limits,
    ) -> Result<SheetRows, TreeReason> {
        let (mut found, tee) = Found::new(backing, source);
        match facts::pass(part, tee, limits, None, Some(&mut found)) {
            Ok(nodes) => found.finish(limits, nodes),
            Err(_) => Err(TreeReason::Unreadable),
        }
    }

    /// The rows an edit left as `pieces` (between a head ending in `sheetData`'s start tag and
    /// a tail starting with its end tag): their index is the pieces' own, nothing scanned.
    fn from_pieces(pieces: &Pieces, limits: &Limits) -> Result<SheetRows, TreeReason> {
        if !pieces.ascending() {
            return Err(TreeReason::Unordered);
        }
        let mut outline = pieces.head().to_vec();
        outline.extend_from_slice(pieces.tail());
        let skeleton = parse(&outline, limits).map_err(|_| TreeReason::Unreadable)?;
        let data = data_place(&skeleton).ok_or(TreeReason::NoSheetData)?;
        Ok(SheetRows {
            skeleton,
            data,
            children: pieces.clone(),
            cells: None,
        })
    }
}

/// The root of the sheet `part` of `package` with what it holds besides `sheetData`'s rows:
/// a sheet held as pieces parsed without them (its rows never read), any other its tree's.
pub(crate) fn outline_root(package: &Package, part: &str) -> Option<Arc<ooxml_xml::Element>> {
    match package.part(part)? {
        PartVersion::Pieces(pieces) => SheetRows::from_pieces(pieces, &package.limits().xml)
            .ok()
            .map(|rows| Arc::clone(rows.skeleton.root())),
        _ => package.tree(part).ok()?.map(|tree| Arc::clone(tree.root())),
    }
}

/// The place of the root's first `sheetData`.
pub(super) fn data_place(tree: &Tree) -> Option<usize> {
    tree.root()
        .children()
        .iter()
        .position(|n| n.as_element().is_some_and(|e| is(e, "sheetData")))
}

/// A sheet's rows, and the store of its cells where the pass that found them made it.
type WithCells = (SheetRows, Option<super::SheetStore>);

/// The part's bytes, as a pass reads them.
type Source = Box<dyn std::io::Read + Send>;

/// Where the rows' bytes are.
pub(super) enum Backing {
    /// In the part's archive entry, read again from its marks.
    Marked(Arc<EntryMarks>),
    /// In the part's bytes, held.
    Held(Arc<[u8]>),
}

impl Backing {
    /// The rows' bytes `range` as a piece.
    pub(super) fn piece(&self, range: std::ops::Range<usize>, key: i64, span: Option<(u32, u32)>) -> Piece {
        match self {
            Backing::Marked(marks) => Piece::marked(marks, range, key, span),
            Backing::Held(bytes) => Piece::new(Arc::clone(bytes), range, key, span),
        }
    }

    /// Whether every row's bytes can be read again (the part's entry read to its end).
    pub(super) fn ready(&self) -> bool {
        match self {
            Backing::Marked(marks) => marks.ready(),
            Backing::Held(_) => true,
        }
    }
}

/// The part's bytes as the pass's scan reads them, each read also sent to the [`Found`]
/// that weighs the tokens (the scan owns its source; the pass owns the `Found`).
struct Tee {
    source: Box<dyn std::io::Read + Send>,
    sink: mpsc::Sender<Vec<u8>>,
}

impl std::io::Read for Tee {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.source.read(buf)?;
        if let Some(read) = buf.get(..n).filter(|r| !r.is_empty()) {
            // (the Found is gone only when the pass is: nothing to send to)
            let _ = self.sink.send(read.to_vec());
        }
        Ok(n)
    }
}

/// The part's bytes read so far that a [`Found`] still needs: from `base` on.
struct Kept {
    from: mpsc::Receiver<Vec<u8>>,
    bytes: Vec<u8>,
    /// The part's offset of `bytes`' first.
    base: usize,
}

/// Bytes no longer needed are let go in steps of this many at least.
const LET_GO: usize = 1 << 20;

impl Kept {
    /// The part's bytes `range`, as far as they were read.
    fn get(&mut self, range: std::ops::Range<usize>) -> Option<&[u8]> {
        while self.base + self.bytes.len() < range.end {
            let more = self.from.try_recv().ok()?;
            self.bytes.extend_from_slice(&more);
        }
        self.bytes
            .get(range.start.checked_sub(self.base)?..range.end - self.base)
    }

    /// The bytes before `offset` no longer needed.
    fn let_go(&mut self, offset: usize) {
        let gone = offset.saturating_sub(self.base);
        if gone >= LET_GO && gone <= self.bytes.len() {
            self.bytes.drain(..gone);
            self.base = offset;
        }
    }

    /// Everything still to come read.
    fn rest(&mut self) {
        while let Ok(more) = self.from.try_recv() {
            self.bytes.extend_from_slice(&more);
        }
    }
}

/// What the pass found so far of the rows (see the module).
pub(super) struct Found {
    backing: Backing,
    kept: Kept,
    /// Where the part's text starts in its bytes (after a byte-order mark), once known.
    text_start: Option<usize>,
    /// The part's bytes up to `sheetData`'s content, once it started.
    head: Vec<u8>,
    depth: usize,
    /// The root's children met so far (where the next one goes).
    root_children: usize,
    data: Option<usize>,
    /// `sheetData`'s content, as byte offsets, once it ended.
    content: Option<std::ops::Range<usize>>,
    content_start: usize,
    inside: bool,
    row: Option<Row>,
    last_number: i64,
    pieces: Vec<Piece>,
    verbatim: Verbatim,
    refused: Option<TreeReason>,
    /// What a whole pass's facts give of the cells, noted cell by cell.
    notes: CellNotes,
}

impl Found {
    /// A `Found` for a part read from `source`, its rows' bytes in `backing`; and the
    /// source to scan, which sends it what it reads.
    fn new(backing: Backing, source: Box<dyn std::io::Read + Send>) -> (Found, Box<dyn std::io::Read + Send>) {
        let (sink, from) = mpsc::channel();
        let found = Found {
            backing,
            kept: Kept {
                from,
                bytes: Vec::new(),
                base: 0,
            },
            text_start: None,
            head: Vec::new(),
            depth: 0,
            root_children: 0,
            data: None,
            content: None,
            content_start: 0,
            inside: false,
            row: None,
            last_number: 0,
            pieces: Vec::new(),
            verbatim: Verbatim::new(),
            refused: None,
            notes: CellNotes::default(),
        };
        (found, Box::new(Tee { source, sink }))
    }

    /// Weigh `token`, read from the part's text `start..end` (offsets of the text, as the
    /// scan gives them).
    pub(super) fn token(&mut self, token: &Token<'_>, start: usize, end: usize) {
        if self.refused.is_some() {
            self.kept.rest();
            self.kept.bytes.clear();
            return;
        }
        let from = match self.text_start {
            Some(from) => from,
            None => {
                self.kept.rest();
                match ooxml_xml::text_start(&self.kept.bytes) {
                    Some(from) => *self.text_start.insert(from),
                    None => return self.refuse(TreeReason::Encoding),
                }
            }
        };
        let at = from + start..from + end;
        // `sheetData`'s rows are let go of as they are weighed; the text around them kept
        if self.inside {
            self.kept.let_go(at.start);
        }
        // what `sheetData` holds, its own end aside, weighed against the write contract
        let data_end = matches!(token, Token::End) && self.depth == 2;
        if self.inside && self.depth >= 2 && !data_end {
            let Some(span) = self.kept.get(at.clone()) else {
                return self.refuse(TreeReason::Unreadable);
            };
            self.verbatim.token(token, span);
        } else if self.kept.get(at.clone()).is_none() {
            return self.refuse(TreeReason::Unreadable);
        }
        self.weigh(token, at);
    }

    /// A child of the root whose start [`Found::token`] weighed was read to its end
    /// without its other tokens.
    pub(super) fn read_whole(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn refuse(&mut self, reason: TreeReason) {
        self.refused.get_or_insert(reason);
        self.pieces = Vec::new();
    }

    /// The rows found, or why the sheet is a tree; `nodes` the part's nodes, counted as a
    /// pass that keeps them counts them (one limit for the part).
    fn finish(mut self, limits: &Limits, nodes: usize) -> Result<SheetRows, TreeReason> {
        if nodes > limits.max_nodes {
            return Err(TreeReason::Unreadable);
        }
        if let Some(reason) = self.refused {
            return Err(reason);
        }
        if !self.verbatim.holds() {
            return Err(TreeReason::NotVerbatim);
        }
        if !self.backing.ready() {
            return Err(TreeReason::Unreadable);
        }
        let (Some(data), Some(content)) = (self.data, self.content.clone()) else {
            return Err(TreeReason::NoSheetData);
        };
        self.kept.rest();
        let mut outline = std::mem::take(&mut self.head);
        let tail = content.end.checked_sub(self.kept.base).ok_or(TreeReason::Unreadable)?;
        outline.extend_from_slice(self.kept.bytes.get(tail..).ok_or(TreeReason::Unreadable)?);
        let skeleton = parse(&outline, limits).map_err(|_| TreeReason::Unreadable)?;
        if data_place(&skeleton) != Some(data) {
            return Err(TreeReason::NoSheetData);
        }
        Ok(SheetRows {
            skeleton,
            data,
            children: Pieces::charged(Vec::new(), self.pieces, Vec::new(), &SHEET_ROWS),
            cells: Some(Arc::new(self.notes.facts())),
        })
    }

    /// The rows' bytes `range` as a piece.
    fn piece(&self, range: std::ops::Range<usize>, key: i64, span: Option<(u32, u32)>) -> Piece {
        self.backing.piece(range, key, span)
    }
}

/// A row being read: its start, number, and the columns of its cells so far.
struct Row {
    start: usize,
    number: i64,
    column: u32,
    columns: Option<(u32, u32)>,
}

impl Found {
    fn weigh(&mut self, token: &Token<'_>, at: std::ops::Range<usize>) {
        // a row's tokens, as `facts` reads them (its own start and end aside)
        if self.inside && self.depth >= 3 && self.row.is_some() {
            self.notes.token(token, self.depth - 3);
        }
        match token {
            Token::Start(tag) => {
                self.depth += 1;
                if self.depth == 2 {
                    if self.data.is_none() && tag.is(Some(SML_NS), "sheetData") {
                        self.data = Some(self.root_children);
                        self.inside = true;
                        self.content_start = at.end;
                        self.head = self.kept.bytes.get(..at.end).unwrap_or_default().to_vec();
                    }
                    self.root_children += 1;
                } else if self.inside && self.depth == 3 {
                    let number = tag.attribute(None, "r").and_then(py_int);
                    match number {
                        Some(n) if tag.is(Some(SML_NS), "row") && n > self.last_number && n <= i64::from(MAX_ROW) => {
                            self.last_number = n;
                            self.notes.row(u32::try_from(n).unwrap_or(MAX_ROW));
                            self.row = Some(Row {
                                start: at.start,
                                number: n,
                                column: 0,
                                columns: None,
                            });
                        }
                        _ => self.refuse(TreeReason::Unordered),
                    }
                }
                if self.inside && self.depth == 4 && tag.is(Some(SML_NS), "c") {
                    if let Some(row) = self.row.as_mut() {
                        row.column = match tag.attribute(None, "r").filter(|r| !r.is_empty()) {
                            None => row.column.saturating_add(1),
                            Some(given) => match Cell::parse(given) {
                                Ok(cell) => cell.column,
                                Err(_) => {
                                    self.refuse(TreeReason::CellReference);
                                    return;
                                }
                            },
                        };
                        let c = row.column;
                        row.columns = Some(row.columns.map_or((c, c), |(lo, hi)| (lo.min(c), hi.max(c))));
                    }
                }
            }
            Token::End => {
                if self.inside && self.depth == 3 {
                    if let Some(row) = self.row.take() {
                        let piece = self.piece(row.start..at.end, row.number, row.columns);
                        self.pieces.push(piece);
                    }
                } else if self.inside && self.depth == 2 {
                    self.content = Some(self.content_start..at.start);
                    self.inside = false;
                }
                self.depth = self.depth.saturating_sub(1);
            }
            Token::Text(_) if self.inside && self.depth == 2 => {
                let piece = self.piece(at, TEXT, None);
                self.pieces.push(piece);
            }
            Token::Comment(_) | Token::Pi { .. } | Token::Entity(_) if self.inside && self.depth == 2 => {
                self.refuse(TreeReason::Unordered);
            }
            _ if self.depth == 1 => self.root_children += 1,
            _ => {}
        }
    }
}
