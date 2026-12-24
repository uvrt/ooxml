//! Owns: a table as measured for the page stack ([`MeasuredTable`], docx2svg's
//! `table.TableFlow`) and what the paginator and the pages ask of it
//! ([`crate::table::TableFlow`]): its rows' keeps (`keeps_with_next`: the first paragraph
//! of a row's first cell, through nested tables), its header rows, its edges, one page's
//! part of it (`super::place`), and the lines a placed row draws (`layout._table_drawn`'s
//! line placement).
//!
//! Must not: measure (`super::build` does) or draw borders and shading (lane L3d).

use super::cells::{CellFlow, Content, RowFlow};
use super::place::{place_table, MergeDown};
use crate::naming::ItemName;
use crate::paragraph::MeasuredParagraph;
use crate::px::Px;
use crate::table::{
    CellAt, CellLine, FloatingTable, NestedAt, PlacedRow, StackedBlock, StackedEnd, TableFlow, TablePage, TableRequest,
    Unsupported,
};
use ooxml_base::Q;
use ooxml_word_model::ids::{Anchor, BlockKey, Sub};
use ooxml_word_model::value::Text;
use std::sync::Arc;

/// What the approximate rules laid out of a table, as docx2svg reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approximated {
    /// Why: `table` (its widths), `frame` (a frame in a cell).
    pub reason: &'static str,
    /// What was done.
    pub message: String,
    /// What it is about: the table, or a paragraph of a cell.
    pub at: ItemName,
}

/// How far below a nested table's top its placement may reach: a page that never ends.
const FAR: i64 = 10_000_000;

/// Whether a cell's shading is a fill dark enough that Word draws automatic text white
/// ([`crate::paint::white_on`]).
fn white_text(props: &ooxml_word_model::value::Props) -> bool {
    let Some(ooxml_word_model::value::Value::Shading(s)) = props.get("shd") else {
        return false;
    };
    s.kind.as_deref() != Some("nil") && s.fill.as_deref().is_some_and(crate::paint::white_on)
}

/// A table measured for the page stack.
#[derive(Debug, Clone)]
pub struct MeasuredTable {
    /// Its block's key (`None`: a table no story's index holds).
    pub key: Option<BlockKey>,
    /// Where no story's index holds it, the path its cells are named below (a table of a
    /// part no index holds).
    pub unkeyed_cells: Option<Text>,
    /// Each cell's place in the table as written (the model's [`Table::cell_places`]).
    ///
    /// [`Table::cell_places`]: ooxml_word_model::model::Table::cell_places
    pub cell_places: ooxml_word_model::model::CellPlaces,
    /// Its rows.
    pub rows: Vec<RowFlow>,
    /// The border below its last row.
    pub bottom_border: Px,
    /// Every grid line, twips from its column's left edge.
    pub grid: Vec<Q>,
    /// Its column's left edge, twips from the page's.
    pub page_left: Q,
    /// The document is in compatibility mode 15 or later.
    pub mode15: bool,
    /// How many rows at its top repeat as headers.
    pub header_rows: usize,
    /// Per row, whether it keeps with the next.
    pub keeps: Vec<bool>,
    /// Its merges down over more than one row.
    pub merges: Vec<MergeDown>,
    /// Laid out by the approximate rules: why the measured ones could not.
    pub approximation: Option<String>,
    /// What the approximate rules laid out inside it.
    pub approximated: Vec<Approximated>,
    /// Its paragraphs' measures by block (nested tables' included); `None` for a block
    /// that is not a paragraph of it.
    pub measures: Vec<Option<Arc<MeasuredParagraph>>>,
    /// Where it is positioned, where it floats.
    pub floating: Option<FloatingTable>,
    /// The lines of its paragraphs broken beside drawings in their cells, by block
    /// ([`MeasuredTable::line_extra`]).
    pub extras: Vec<(usize, Vec<crate::rebreak::LineExtra>)>,
    /// How far right of its column's left edge it reaches as a room measures it, twips
    /// (`table_fits`: its last grid line with its right border's outer part in mode 15,
    /// less its last cell's right offset below).
    pub fit_right: Q,
    /// Its width is stated in percent of its column's.
    pub in_percent: bool,
}

impl MeasuredTable {
    /// What the cell `cell` of row `row` (the final view's) is drawn for: the table's cell
    /// at its place as written; its path for a table no story's index holds.
    pub fn cell_name(&self, row: usize, cell: usize) -> ItemName {
        let anchor = (|| {
            let &(r, c) = self.cell_places.get(row)?.get(cell)?;
            Some(Anchor {
                block: self.key?,
                sub: Sub::Cell(u16::try_from(r).ok()?, u16::try_from(c).ok()?),
            })
        })();
        match anchor {
            Some(anchor) => ItemName::Anchored(anchor),
            None => ItemName::Path(
                (|| {
                    let table = self.unkeyed_cells.as_deref()?;
                    let &(r, c) = self.cell_places.get(row)?.get(cell)?;
                    Some(Text::from(ooxml_word_model::model::cell_path(table, r, c).as_str()))
                })()
                .unwrap_or_default(),
            ),
        }
    }

    /// Row `row`'s cell `cell`.
    pub fn cell(&self, row: usize, cell: usize) -> Option<&CellFlow> {
        self.rows.get(row).and_then(|r| r.cells.get(cell))
    }

    /// The edge below row `r` (the table's bottom border below the last).
    pub fn edge_below(&self, r: usize) -> Px {
        self.rows.get(r + 1).map_or(self.bottom_border, |row| row.top_border)
    }

    /// Whether row `row` keeps with the next (`keeps_with_next`).
    pub fn row_keeps(&self, row: usize) -> bool {
        self.keeps.get(row).copied().unwrap_or(false)
    }

    /// The paragraph a row's `keepNext` is read from keeps with the next: its first cell's
    /// first block, or a nested table's first row's.
    pub fn leads_kept(row: &RowFlow) -> bool {
        let blocks = row.cells.first().map(|c| c.entries.as_slice()).unwrap_or_default();
        let Some(lead) = blocks.iter().find(|e| e.floats().is_none()) else {
            return false;
        };
        match &lead.content {
            Content::Table(nested) => nested.rows.first().is_some_and(MeasuredTable::leads_kept),
            Content::Paragraph(_) | Content::Floating(_) => lead.keep_next,
        }
    }

    /// The lines placed row `piece` draws, its paragraphs' blocks counted from `base`.
    fn draw(&self, piece: &PlacedRow, base: usize, out: &mut Vec<CellLine>) {
        let Some(row) = self.rows.get(piece.row) else { return };
        let content_top = piece.top + piece.top_border;
        let whole = !piece.continued && !piece.split;
        for (cell, start, end, is_carried) in self.piece_cells(piece) {
            if cell.merged() {
                continue;
            }
            let mut offset = Px::ZERO;
            if whole && !is_carried {
                let space = cell.span_height.unwrap_or(row.height) - cell.margin_top - cell.margin_bottom;
                offset = cell.align_offset(space);
            }
            let line_y = content_top + cell.margin_top;
            cell.walk_aligned((&start, &end), (line_y, offset), |w| match w.entry.nested() {
                Some(nested) => {
                    for piece in &nested.part_rows(w.top, w.from, w.to).rows {
                        nested.draw(piece, base + w.entry.block, out);
                    }
                }
                None => out.push(CellLine {
                    block: base + w.entry.block,
                    line: w.line.number,
                    top: w.top,
                    pitch: w.pitch,
                    drawn: !w.entry.undrawn(w.line.number),
                    space_before: w.line.box_before(),
                    space_after: w.line.box_after(),
                    left: cell.cell_box.text_left,
                    white_text: white_text(&cell.resolved.properties),
                }),
            });
        }
    }

    /// Each cell of placed row `piece` with the part of it the piece holds, where its
    /// lines are drawn from: its own cells, then the merges carried on it (`true`).
    pub(crate) fn piece_cells(&self, piece: &PlacedRow) -> Vec<(&CellFlow, CellAt, CellAt, bool)> {
        let Some(row) = self.rows.get(piece.row) else {
            return Vec::new();
        };
        let own = row.cells.iter().enumerate().map(|(c, cell)| {
            let start = piece.start.get(c).cloned().unwrap_or_default();
            let end = piece.end.get(c).cloned().unwrap_or_default();
            (cell, start, end, false)
        });
        let carried = piece.carry.iter().filter_map(|m| {
            let cell = self.cell(m.row, m.cell)?;
            let at = |line| CellAt { line, inner: None };
            Some((cell, at(m.start), at(m.end), true))
        });
        own.chain(carried).collect()
    }

    /// Its part from `from` to `to` (`None`: its first row, its end) placed from `top` on a
    /// page that never ends: a nested table's part on a page, which ends with the edge
    /// below its last row where it goes on at a row's start (as a page's part of a table
    /// does: Word, measured, `nested-split-word.json`).
    pub fn part_rows(&self, top: Px, from: Option<&NestedAt>, to: Option<&NestedAt>) -> TablePage {
        let mut laid = place_table(
            self,
            &TableRequest {
                y: top,
                bottom: top + Px::int(FAR),
                row: from.map_or(0, |f| f.row),
                part: from.map_or_else(Vec::new, |f| f.part.clone()),
                first_on_page: false,
                mode15: self.mode15,
                split_kept: false,
                stop: to.map(|t| (t.row, t.part.clone())),
            },
        );
        if let Some(to) = to.filter(|t| t.part.is_empty() && t.row > 0) {
            laid.end += self.edge_below(to.row - 1);
        }
        laid
    }

    /// The height of its part from `from` to `to` ([`MeasuredTable::part_rows`]).
    pub fn part_height(&self, from: Option<&NestedAt>, to: Option<&NestedAt>) -> Px {
        self.part_rows(Px::ZERO, from, to).end
    }

    /// Its height placed whole on a page that never ends, from 0 (a nested table's line).
    pub fn whole_height(&self) -> Px {
        self.part_height(None, None)
    }
}

impl TableFlow for MeasuredTable {
    fn floating(&self) -> Option<&FloatingTable> {
        self.floating.as_ref()
    }

    fn fits(&self, width: Q) -> bool {
        self.fit_right <= width
    }

    fn in_percent(&self) -> bool {
        self.in_percent
    }

    fn rows(&self) -> usize {
        self.rows.len()
    }

    fn keeps_with_next(&self, row: usize) -> bool {
        self.row_keeps(row)
    }

    fn header_rows(&self) -> usize {
        self.header_rows
    }

    fn opens_with_style(&self, style: Option<&str>) -> bool {
        self.rows
            .first()
            .and_then(|r| r.cells.first())
            .and_then(|c| c.entries.first())
            .is_some_and(|e| e.style.as_deref() == style)
    }

    fn top_border(&self) -> Px {
        self.rows.first().map_or(Px::ZERO, |r| r.top_border)
    }

    fn bottom_border(&self) -> Px {
        self.bottom_border
    }

    fn place(&self, request: &TableRequest) -> Result<TablePage, Unsupported> {
        Ok(place_table(self, request))
    }

    fn lines(&self, row: &PlacedRow) -> Vec<CellLine> {
        let mut out = Vec::new();
        self.draw(row, 0, &mut out);
        out
    }

    fn stacks(&self, row: usize) -> Vec<Vec<StackedBlock>> {
        let Some(row) = self.rows.get(row) else {
            return Vec::new();
        };
        row.cells
            .iter()
            .map(|cell| {
                cell.stack
                    .iter()
                    .map(|line| {
                        let entry = cell.entries.get(line.entry)?;
                        (!entry.undrawn(line.number)).then_some(entry.block)
                    })
                    .collect()
            })
            .collect()
    }

    fn paragraph(&self, block: usize) -> Option<Arc<MeasuredParagraph>> {
        self.measures.get(block).cloned().flatten()
    }

    fn line_ends(&self, placed: &PlacedRow) -> Vec<StackedEnd> {
        let Some(row) = self.rows.get(placed.row) else {
            return Vec::new();
        };
        let edge = self.edge_below(placed.row);
        let mut out = Vec::new();
        for (c, cell) in row.cells.iter().enumerate() {
            let top = placed.top + placed.top_border + cell.margin_top;
            let (Some(start), Some(end)) = (placed.start.get(c), placed.end.get(c)) else {
                continue;
            };
            cell.walk(start, end, top, |w| {
                let paragraph =
                    matches!(w.entry.content, Content::Paragraph(_)).then_some((w.entry.block, w.line.number));
                let after = if w.k + 1 == cell.stack.len() && w.to.is_none() {
                    cell.after
                } else {
                    Px::ZERO
                };
                out.push(StackedEnd {
                    end: w.bottom() + after + cell.margin_bottom + edge,
                    cell: c,
                    line: w.k,
                    paragraph,
                });
            });
        }
        out
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
