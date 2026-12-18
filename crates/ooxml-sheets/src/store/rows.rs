//! Owns: [`SheetRows`] -- a sheet part as its rows' bytes: `sheetData`'s children as
//! [`Pieces`] of the part's own text (each row keyed by its number and marked with the
//! columns its cells take, each text between rows as it is), and the rest of the part as a
//! small tree, its `sheetData` empty (the skeleton). A writer edits a few rows of it
//! ([`crate::write`]'s held sheets) without building the sheet's tree, and saves the rows it
//! did not touch as they are: what writing the whole tree writes, because every row is
//! checked to be in the write contract's form already ([`Verbatim`]).
//!
//! This is the row index of the typed cell store (audit H2): the store's typed columns and
//! verbatim fallback are to be built on these pieces, not on a second index. It is made by one
//! scan of the part's text, or taken from the pieces an edit left ([`PartVersion::Pieces`]),
//! so a version's next edit does not scan again; it is held by the version (its part), and
//! goes with it.
//!
//! A sheet it cannot hold this way is edited as a tree, for a reason it names
//! ([`TreeReason`]).
//!
//! Must not: build the sheet's tree, or keep rows whose bytes a written tree would not give.

use crate::address::MAX_ROW;
use crate::items::is;
use crate::{Cell, SheetsError, SML_NS};
use ooxml_base::pystr::py_int;
use ooxml_opc::{Package, PartVersion, Piece, Pieces};
use ooxml_xml::{parse, scan, Limits, Token, Tree, Verbatim};
use std::sync::Arc;

/// The key of a text between rows (a row's is its number, 1 and up).
pub(crate) const TEXT: i64 = 0;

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
}

/// A row's columns as a piece's mark: the first and the last (`0`: no cells).
pub(crate) fn mark(columns: Option<(u32, u32)>) -> u64 {
    columns.map_or(0, |(first, last)| (u64::from(first) << 32) | u64::from(last))
}

/// The columns a piece's mark holds.
pub(crate) fn columns(mark: u64) -> Option<(u32, u32)> {
    let first = u32::try_from(mark >> 32).ok()?;
    let last = u32::try_from(mark & u64::from(u32::MAX)).ok()?;
    (first > 0).then_some((first, last))
}

impl SheetRows {
    /// The sheet `part` of `package` as its rows' bytes, or why it is edited as a tree.
    ///
    /// # Errors
    /// The part unreadable as bytes (a stored entry that does not inflate).
    pub(crate) fn of(package: &Package, part: &str) -> Result<Result<SheetRows, TreeReason>, SheetsError> {
        let limits = &package.limits().xml;
        match package.part(part) {
            Some(PartVersion::Pieces(pieces)) => Ok(SheetRows::from_pieces(pieces, limits)),
            Some(PartVersion::Tree(_) | PartVersion::Unwritten(_)) => Ok(Err(TreeReason::HeldAsTree)),
            _ if package.holds_tree(part) => Ok(Err(TreeReason::HeldAsTree)),
            _ => match package.read(part)? {
                Some(bytes) => Ok(SheetRows::scanned(bytes, limits)),
                None => Ok(Err(TreeReason::Unreadable)),
            },
        }
    }

    /// The rows an edit left as `pieces` (between a head ending in `sheetData`'s start tag and
    /// a tail starting with its end tag).
    fn from_pieces(pieces: &Pieces, limits: &Limits) -> Result<SheetRows, TreeReason> {
        let mut outline = pieces.head().to_vec();
        outline.extend_from_slice(pieces.tail());
        let skeleton = parse(&outline, limits).map_err(|_| TreeReason::Unreadable)?;
        let data = data_place(&skeleton).ok_or(TreeReason::NoSheetData)?;
        Ok(SheetRows {
            skeleton,
            data,
            children: pieces.clone(),
        })
    }

    /// The rows of a part's `bytes`, found by one scan.
    fn scanned(bytes: Arc<[u8]>, limits: &Limits) -> Result<SheetRows, TreeReason> {
        let start = ooxml_xml::text_start(&bytes).ok_or(TreeReason::Encoding)?;
        let mut found = Found::default();
        let read = scan(&bytes, limits, |s| {
            let mut before = s.offset();
            while let Some((token, after)) = s.next_spanned()? {
                let span = bytes.get(start + before..start + after).unwrap_or_default();
                found.token(&token, span, start + before..start + after, &bytes);
                if found.refused.is_some() {
                    break;
                }
                before = after;
            }
            Ok(())
        });
        if read.is_err() {
            return Err(TreeReason::Unreadable);
        }
        if let Some(reason) = found.refused {
            return Err(reason);
        }
        if !found.verbatim.holds() {
            return Err(TreeReason::NotVerbatim);
        }
        let (Some(data), Some(content)) = (found.data, found.content.clone()) else {
            return Err(TreeReason::NoSheetData);
        };
        let mut outline = bytes.get(..content.start).unwrap_or_default().to_vec();
        outline.extend_from_slice(bytes.get(content.end..).unwrap_or_default());
        let skeleton = parse(&outline, limits).map_err(|_| TreeReason::Unreadable)?;
        if data_place(&skeleton) != Some(data) {
            return Err(TreeReason::NoSheetData);
        }
        Ok(SheetRows {
            skeleton,
            data,
            children: Pieces::new(Vec::new(), found.pieces, Vec::new()),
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
fn data_place(tree: &Tree) -> Option<usize> {
    tree.root()
        .children()
        .iter()
        .position(|n| n.as_element().is_some_and(|e| is(e, "sheetData")))
}

/// What a scan found so far.
#[derive(Default)]
struct Found {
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
}

/// A row being read: its start, number, and the columns of its cells so far.
struct Row {
    start: usize,
    number: i64,
    column: u32,
    columns: Option<(u32, u32)>,
}

impl Found {
    fn token(&mut self, token: &Token<'_>, span: &[u8], at: std::ops::Range<usize>, bytes: &Arc<[u8]>) {
        // what `sheetData` holds, its own end aside
        let data_end = matches!(token, Token::End) && self.depth == 2;
        if self.inside && self.depth >= 2 && !data_end {
            self.verbatim.token(token, span);
        }
        match token {
            Token::Start(tag) => {
                self.depth += 1;
                if self.depth == 2 {
                    if self.data.is_none() && tag.is(Some(SML_NS), "sheetData") {
                        self.data = Some(self.root_children);
                        self.inside = true;
                        self.content_start = at.end;
                    }
                    self.root_children += 1;
                } else if self.inside && self.depth == 3 {
                    let number = tag.attribute(None, "r").and_then(py_int);
                    match number {
                        Some(n) if tag.is(Some(SML_NS), "row") && n > self.last_number && n <= i64::from(MAX_ROW) => {
                            self.last_number = n;
                            self.row = Some(Row {
                                start: at.start,
                                number: n,
                                column: 0,
                                columns: None,
                            });
                        }
                        _ => self.refused = Some(TreeReason::Unordered),
                    }
                } else if self.inside && self.depth == 4 && tag.is(Some(SML_NS), "c") {
                    if let Some(row) = self.row.as_mut() {
                        row.column = match tag.attribute(None, "r").filter(|r| !r.is_empty()) {
                            None => row.column.saturating_add(1),
                            Some(given) => match Cell::parse(given) {
                                Ok(cell) => cell.column,
                                Err(_) => {
                                    self.refused = Some(TreeReason::CellReference);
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
                        let range = row.start..at.end;
                        self.pieces
                            .push(Piece::new(Arc::clone(bytes), range, row.number, mark(row.columns)));
                    }
                } else if self.inside && self.depth == 2 {
                    self.content = Some(self.content_start..at.start);
                    self.inside = false;
                }
                self.depth = self.depth.saturating_sub(1);
            }
            Token::Text(_) if self.inside && self.depth == 2 => {
                self.pieces.push(Piece::new(Arc::clone(bytes), at, TEXT, 0));
            }
            Token::Comment(_) | Token::Pi { .. } | Token::Entity(_) if self.inside && self.depth == 2 => {
                self.refused = Some(TreeReason::Unordered);
            }
            _ if self.depth == 1 => self.root_children += 1,
            _ => {}
        }
    }
}
