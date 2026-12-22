//! Owns: a table's cells and rows as measured -- each cell's blocks (a paragraph's lines
//! at the cell's width, a nested table as one line as tall as it: [`CellBlock`]), its
//! lines stacked as the body stacks paragraphs ([`cell_stack`], docx2svg's
//! `table.cell_stack`), a part of them walked from its top -- a nested table opened or
//! closed inside it measured as its own part ([`CellFlow::walk`]) -- and how tall it is
//! ([`CellFlow::part_height`]), and a row's height ([`row_height`]).
//!
//! Must not: measure paragraphs or size columns (`super::build` does), or place rows on
//! pages (`super::place`).

use super::grid::CellBox;
use super::measured::MeasuredTable;
use crate::floating::AnchorRef;
use crate::paragraph::MeasuredParagraph;
use crate::px::{CompactPx, Px};
use crate::table::{CellAt, NestedAt};
use crate::vertical::paragraph_gap;
use ooxml_word_model::resolve::ResolvedCell;
use ooxml_word_model::value::Text;
use std::sync::Arc;

/// What a cell's block is.
#[derive(Debug, Clone)]
pub enum Content {
    /// A paragraph, measured at the cell's width.
    Paragraph(Arc<MeasuredParagraph>),
    /// A table nested in the cell.
    Table(Arc<MeasuredTable>),
    /// A floating table nested in the cell: it takes no room in the stack, where its line
    /// stands before the paragraph it is positioned against.
    Floating(Arc<NestedFloat>),
}

/// A floating table nested in a cell, where the cell's layout put it.
#[derive(Debug, Clone)]
pub struct NestedFloat {
    /// The table, laid out where it is across.
    pub table: Arc<MeasuredTable>,
    /// Its top below where the line before it in the cell's stack ends.
    pub offset: Px,
    /// Its height, its borders' included.
    pub height: Px,
    /// Whether another floating table or a drawing text wraps around is in its place: Word
    /// moves it beside that, the layout does not.
    pub overlaps: bool,
}

impl NestedFloat {
    /// How far below its foot its row reaches: its `bottomFromText` (Word, measured:
    /// `nested-float-word.json`, `bottom_distance`).
    pub fn below(&self) -> Px {
        let floating = self.table.floating.as_ref();
        floating.map_or(Px::ZERO, |f| Px::twips(f.position.bottom))
    }
}

/// Where a drawing text wraps around in a cell is (`CellParagraph.positioned`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Positioned {
    /// The drawing: its index in the paragraph's text, its run and its index in the run.
    pub at: (i64, usize, usize),
    /// Its left edge, px from the page's left.
    pub x: Px,
    /// Its top, px from below the row's top border.
    pub y: Px,
}

/// A cell paragraph's floating drawings, as the cell is laid out around them (docx2svg's
/// `CellParagraph.anchors`, `approximate`, `positioned`, `drops`, and its lines broken
/// beside them).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CellDrawings {
    /// Its floating drawings and the lines they are on (`anchors_of`).
    pub anchors: Vec<AnchorRef>,
    /// `(run, index in the run)` -> why, for each positioned as no probe measured in a
    /// cell: laid out as if text did not wrap around it, placed by its anchor where it
    /// can be, and said (`cell_anchors_approximate`).
    pub approximate: Vec<((usize, usize), String)>,
    /// `(text index, run, index in the run)` -> where a drawing text wraps around in the
    /// cell is, px: from the page's left edge, and from below the row's top border
    /// (`wrap_cell`).
    pub positioned: Vec<Positioned>,
    /// Line -> how far it went down below a drawing it could not go beside, or out of
    /// the band of one text wraps above and below.
    pub drops: Vec<(usize, Px)>,
    /// Per line, what it carries beyond its pieces: the segments beside drawings it was
    /// broken across (empty where none is).
    pub extra: Vec<crate::rebreak::LineExtra>,
}

impl CellDrawings {
    /// How far line `line` went down.
    pub fn drop(&self, line: usize) -> Px {
        self.drops
            .iter()
            .find(|(l, _)| *l == line)
            .map_or(Px::ZERO, |(_, d)| *d)
    }

    /// Why drawing `(run, index)` is approximated, where it is.
    pub fn approximated(&self, at: (usize, usize)) -> Option<&str> {
        self.approximate
            .iter()
            .find(|(k, _)| *k == at)
            .map(|(_, why)| why.as_str())
    }
}

/// One block of a cell, as its stack takes it.
#[derive(Debug, Clone)]
pub struct CellBlock {
    /// Its index among the table's paragraphs in document order, from the table's first
    /// (a nested table's: its first paragraph's).
    pub block: usize,
    /// What it is.
    pub content: Content,
    /// Each line's pitch (a nested table's one line: its height), kept compact.
    pub pitches: Vec<CompactPx>,
    /// Space before and after, twips.
    pub before: i64,
    /// Space after, twips.
    pub after: i64,
    /// What its borders take above its first line.
    pub top_border: Px,
    /// What its borders take below its last line.
    pub border: Px,
    /// `w:contextualSpacing`.
    pub contextual: bool,
    /// Its `w:pStyle` as written.
    pub style: Option<Text>,
    /// The paragraph style that applies (the default where none is named).
    pub effective_style: Option<Text>,
    /// A cell's last paragraph that takes no room (`w:hideMark` over an empty one, or an
    /// empty one after a nested table).
    pub hidden: bool,
    /// A paragraph that vanishes, hidden text not printed ([`crate::hidden`]; never the
    /// cell's last): it takes no room ([`CellBlock::hidden`] too), and the paragraphs beside
    /// it read it for their contextual spacing.
    pub vanished: bool,
    /// `w:keepNext`.
    pub keep_next: bool,
    /// `w:keepLines`.
    pub keep_lines: bool,
    /// `w:widowControl`, where stated.
    pub widow: Option<bool>,
    /// Its floating drawings, as the cell is laid out around them.
    pub drawings: CellDrawings,
}

impl CellBlock {
    /// Whether line `line` draws nothing (a nested table's one line draws its own).
    pub fn undrawn(&self, line: usize) -> bool {
        match &self.content {
            Content::Paragraph(p) => p.undrawn.contains(&line),
            Content::Table(_) | Content::Floating(_) => true,
        }
    }

    /// The floating table it is, where it is one.
    pub fn floats(&self) -> Option<&NestedFloat> {
        match &self.content {
            Content::Floating(float) => Some(float),
            _ => None,
        }
    }

    /// The table nested in the cell it is, in the flow or floating.
    pub fn nested(&self) -> Option<&Arc<MeasuredTable>> {
        match &self.content {
            Content::Paragraph(_) => None,
            Content::Table(nested) => Some(nested),
            Content::Floating(float) => Some(&float.table),
        }
    }
}

/// One line of a cell as its stack places it (`table.StackedLine`), its lengths kept
/// compact ([`CompactPx`]) and read as [`Px`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackedLine {
    /// Its block, an index into the cell's blocks.
    pub entry: usize,
    /// Its line in the block.
    pub number: usize,
    above: CompactPx,
    pitch: CompactPx,
    below: CompactPx,
    box_before: CompactPx,
    box_after: CompactPx,
}

/// The lengths of a [`StackedLine`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StackedRoom {
    /// The room above it that is its own: its paragraph's gap and top border, on its
    /// first line.
    pub above: Px,
    /// Its pitch.
    pub pitch: Px,
    /// The room below: its paragraph's bottom border, on its last line.
    pub below: Px,
    /// What of the space before it is in its line box: the kept part of its paragraph's
    /// space before and its top border, on the first line.
    pub box_before: Px,
    /// What of the space after it is in its line box: its paragraph's bottom border and
    /// space after, on the last line.
    pub box_after: Px,
}

impl StackedLine {
    /// Line `number` of block `entry`, taking `room`.
    pub fn new(entry: usize, number: usize, room: StackedRoom) -> StackedLine {
        StackedLine {
            entry,
            number,
            above: room.above.into(),
            pitch: room.pitch.into(),
            below: room.below.into(),
            box_before: room.box_before.into(),
            box_after: room.box_after.into(),
        }
    }

    /// The room above it that is its own: its paragraph's gap and top border, on its
    /// first line.
    pub fn above(&self) -> Px {
        self.above.get()
    }

    /// Its pitch.
    pub fn pitch(&self) -> Px {
        self.pitch.get()
    }

    /// The room below: its paragraph's bottom border, on its last line.
    pub fn below(&self) -> Px {
        self.below.get()
    }

    /// What of the space before it is in its line box.
    pub fn box_before(&self) -> Px {
        self.box_before.get()
    }

    /// What of the space after it is in its line box.
    pub fn box_after(&self) -> Px {
        self.box_after.get()
    }

    /// Its whole height.
    pub fn height(&self) -> Px {
        self.above() + self.pitch() + self.below()
    }
}

/// The blocks of a cell stacked as the body stacks paragraphs, and the space after the
/// last (`cell_stack`): the first paragraph loses its space before where it is contextual
/// and of the style of the paragraph before the table, the last its space after where it
/// is contextual and of the default style. A floating table's line takes no room, and the
/// paragraphs around it stack as if it were not there.
pub fn cell_stack(
    entries: &[CellBlock],
    previous_style: Option<&Text>,
    default_style: Option<&Text>,
) -> (Vec<StackedLine>, Px) {
    let shown: Vec<(usize, &CellBlock)> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.hidden && e.floats().is_none())
        .collect();
    let mut floats = (0..entries.len())
        .filter(|k| entries.get(*k).is_some_and(|e| e.floats().is_some()))
        .peekable();
    // A cell's stack is kept with its measure: no room beyond its lines.
    let mut out = Vec::with_capacity(shown.iter().map(|(_, e)| e.pitches.len()).sum());
    let mut previous: Option<&CellBlock> = None;
    for (index, (entry, paragraph)) in shown.iter().enumerate() {
        let above = out.len();
        out.extend(std::iter::from_fn(|| floats.next_if(|k| k < entry)).map(float_line));
        let floated = out.len() > above;
        let (gap, boxed) = match previous {
            None => {
                let kept = match vanished_at(entries, entry.checked_sub(1)) {
                    // A vanished paragraph above it in the cell is the neighbour it reads.
                    Some(above) => paragraph.contextual && paragraph.effective_style == above.effective_style,
                    None => {
                        paragraph.contextual
                            && previous_style.is_some()
                            && paragraph.effective_style.as_ref() == previous_style
                    }
                };
                let gap = Px::twips(if kept { 0 } else { paragraph.before });
                (gap, gap)
            }
            Some(before) => {
                // A vanished paragraph between them is the neighbour each reads.
                let above = vanished_at(entries, entry.checked_sub(1)).unwrap_or(before);
                let behind = index.checked_sub(1).and_then(|j| shown.get(j)).map(|(k, _)| k + 1);
                let below = vanished_at(entries, behind).unwrap_or(paragraph);
                let own_before = if paragraph.contextual && paragraph.style == above.style {
                    0
                } else {
                    paragraph.before
                };
                let previous_after = if before.contextual && before.style == below.style {
                    0
                } else {
                    before.after
                };
                if floated {
                    // A floating table between them: the two do not collapse, as in the body
                    // (Word, measured: `nested-float-word.json`, `spacing`, `foot_spacing`).
                    let own = Px::twips(own_before);
                    (Px::twips(previous_after) + own, own)
                } else {
                    paragraph_gap(previous_after, own_before)
                }
            }
        };
        let following = vanished_at(entries, Some(entry + 1)).or_else(|| shown.get(index + 1).map(|(_, f)| *f));
        let own_after = match following {
            None if paragraph.contextual && paragraph.effective_style.as_ref() == default_style => 0,
            Some(following) if paragraph.contextual && following.style == paragraph.style => 0,
            _ => paragraph.after,
        };
        let last = paragraph.pitches.len().saturating_sub(1);
        for (n, pitch) in paragraph.pitches.iter().enumerate() {
            let first = n == 0;
            let ends = n == last;
            let room = StackedRoom {
                above: (if first { gap + paragraph.top_border } else { Px::ZERO }) + paragraph.drawings.drop(n),
                pitch: pitch.get(),
                below: if ends { paragraph.border } else { Px::ZERO },
                box_before: if first { boxed + paragraph.top_border } else { Px::ZERO },
                box_after: if ends {
                    paragraph.border + Px::twips(own_after)
                } else {
                    Px::ZERO
                },
            };
            out.push(StackedLine::new(*entry, n, room));
        }
        previous = Some(paragraph);
    }
    out.extend(floats.map(float_line));
    let after = match previous {
        Some(p) if !(p.contextual && p.effective_style.as_ref() == default_style) => Px::twips(p.after),
        _ => Px::ZERO,
    };
    (out, after)
}

/// The stacked line of a floating table, block `k`: it takes no room.
fn float_line(k: usize) -> StackedLine {
    StackedLine::new(k, 0, StackedRoom::default())
}

/// Entry `k` where it is a vanished paragraph.
fn vanished_at(entries: &[CellBlock], k: Option<usize>) -> Option<&CellBlock> {
    k.and_then(|k| entries.get(k)).filter(|e| e.vanished)
}

/// One stacked line of a cell's part, as [`CellFlow::walk`] meets it.
#[derive(Debug, Clone, Copy)]
pub struct Walked<'c, 'p> {
    /// Its place in the cell's stack.
    pub k: usize,
    /// The line.
    pub line: &'c StackedLine,
    /// Its block.
    pub entry: &'c CellBlock,
    /// Where the line before it ends (the part's top for its first).
    pub before: Px,
    /// The top of its pitch.
    pub top: Px,
    /// Its pitch: a nested table's part's height where the part opens or closes inside it.
    pub pitch: Px,
    /// Where in its nested table the part opens, where it opens inside it.
    pub from: Option<&'p NestedAt>,
    /// Where in its nested table the part closes, where it closes inside it.
    pub to: Option<&'p NestedAt>,
}

impl Walked<'_, '_> {
    /// Where it ends, its bottom border's room included.
    pub fn bottom(&self) -> Px {
        self.top + self.pitch + self.line.below()
    }
}

/// Where a cell is merged: not, the first of a merge down, or one below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Merge {
    /// Not merged down.
    None,
    /// `w:vMerge="restart"`.
    Restart,
    /// `w:vMerge="continue"`.
    Continue,
}

/// A cell's vertical alignment (`w:vAlign`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Top (and anything not centre or bottom).
    Top,
    /// Centre.
    Center,
    /// Bottom.
    Bottom,
}

/// One cell, measured.
#[derive(Debug, Clone)]
pub struct CellFlow {
    /// The cell as resolved: its path, properties and borders settled with its
    /// neighbours' (what its borders and shading are drawn from).
    pub resolved: Arc<ResolvedCell>,
    /// Its grid column.
    pub column: i64,
    /// Its own top border's width, twips (before its neighbours' are settled).
    pub border_top: i64,
    /// Its own bottom border's width, twips.
    pub border_bottom: i64,
    /// Its top margin, px.
    pub margin_top: Px,
    /// Its bottom margin, px.
    pub margin_bottom: Px,
    /// Where it is merged (`w:vMerge`, a stated value of any kind).
    pub merge: Merge,
    /// It states `w:vMerge` at all.
    pub merge_stated: bool,
    /// Its `w:vAlign`.
    pub align: Align,
    /// Where its text goes across.
    pub cell_box: CellBox,
    /// Its blocks.
    pub entries: Vec<CellBlock>,
    /// Its blocks' height, the first one's space before to the last one's after.
    pub content: Px,
    /// A cell merged down: how many rows it covers.
    pub rows: usize,
    /// A cell merged down: its rows' height below its top border to the edge below the
    /// last.
    pub span_height: Option<Px>,
    /// Its lines as stacked.
    pub stack: Vec<StackedLine>,
    /// The space after its last block.
    pub after: Px,
    /// `(top, foot)` of each floating drawing text does not wrap around positioned in a
    /// vertically aligned cell, px from below the row's top border, laid out from the
    /// cell's top: its foot counts in the height aligned (`CellFlow.loose`).
    pub loose: Vec<(Px, Px)>,
}

impl CellFlow {
    /// A cell below the first of a merge down: it draws nothing.
    pub fn merged(&self) -> bool {
        self.merge == Merge::Continue
    }

    /// A cell of a merge down: its first (holding the merge's lines) or one below it.
    pub fn merging(&self) -> bool {
        self.merged() || self.rows > 1
    }

    /// Its top and bottom margins.
    pub fn margins(&self) -> Px {
        self.margin_top + self.margin_bottom
    }

    /// The room above its stacked line `k` in a slice from `start`: where a split row's
    /// part on a later page opens with it (`k == start > 0`), without the space after of
    /// the paragraph above -- only what of its own space before goes past that, its top
    /// border and its drawings' drop stay (Word, measured: `row-split-word.json`,
    /// `first_row_after`, `continued_before`, `continued_both`).
    pub fn line_above(&self, k: usize, start: usize) -> Px {
        let Some(line) = self.stack.get(k) else {
            return Px::ZERO;
        };
        // A floating table the slice opens with takes no room: the line after it opens the
        // slice too.
        let opens = k == start || (start < k && (start..k).all(|j| self.floating_at(j).is_some()));
        if !opens || start == 0 || line.number != 0 {
            return line.above();
        }
        let drop = self
            .entries
            .get(line.entry)
            .map_or(Px::ZERO, |e| e.drawings.drop(line.number));
        // `above` is the space after above, what of the space before goes past it and
        // the top border (`box_before`), and the drop.
        line.box_before() + drop
    }

    /// The floating table that is its stacked line `k`, where it is one.
    pub fn floating_at(&self, k: usize) -> Option<&NestedFloat> {
        self.entries.get(self.stack.get(k)?.entry)?.floats()
    }

    /// The height of its stacked lines `start` to `end`, and the space after the last
    /// block where the slice ends the cell (`slice_height`); a slice from `start > 0`
    /// opens a page's part of the cell ([`CellFlow::line_above`]).
    pub fn slice_height(&self, start: usize, end: usize) -> Px {
        self.part_height(&CellAt::at(start), &CellAt::at(end))
    }

    /// Whether `at` is past its last stacked line.
    pub fn ends(&self, at: &CellAt) -> bool {
        at.nested().is_none() && at.index() >= self.stack.len()
    }

    /// Where the page after one whose part of it began at `start` goes on, at stacked line
    /// `line` (inside its nested table at `nested`). At a floating table it is laid out again
    /// from there ([`crate::table::CellInner::again`]): the table's rest at its top, the
    /// lines after it beside the rest (Word, measured: `nested-float-word.json`).
    pub fn goes_on(&self, start: &CellAt, line: usize, nested: Option<NestedAt>) -> CellAt {
        let before = start.again();
        if self.floating_at(line).is_none() || (line == 0 && nested.is_none()) {
            return CellAt::within(line, nested, before.cloned());
        }
        // The same table split again: laid out as if it were split there first.
        let same = before.filter(|b| b.index() == line);
        let counted = same.map_or(before, CellAt::again).cloned();
        let from = CellAt::within(line, nested.clone(), counted);
        CellAt::within(line, nested, Some(from))
    }

    /// Its part from `from` to `to` (each a stacked line, or a place inside a nested
    /// table's), each line handed to `visit` with where it is, the part's top at `y`;
    /// where the part's last line ends. A nested table the part opens inside goes on at
    /// the part's top, with no room above it; one it opens or closes inside is as tall
    /// as its part (Word, measured: `nested-split-word.json`). A floating table is handed
    /// where it is positioned, and the lines go on as if it were not there; one the part
    /// opens inside goes on at the part's top (`nested-float-word.json`).
    pub fn walk<'c, 'p>(
        &'c self,
        from: &'p CellAt,
        to: &'p CellAt,
        y: Px,
        mut visit: impl FnMut(Walked<'c, 'p>),
    ) -> Px {
        let first = from.index();
        let end = to
            .index()
            .saturating_add(usize::from(to.nested().is_some()))
            .min(self.stack.len());
        let mut line_y = y;
        for k in first..end {
            let (Some(line), Some(entry)) = (
                self.stack.get(k),
                self.stack.get(k).and_then(|l| self.entries.get(l.entry)),
            ) else {
                continue;
            };
            let opened = if k == first { from.nested() } else { None };
            let closed = if k == to.index() { to.nested() } else { None };
            if let Some(float) = entry.floats() {
                let split = opened.is_some() || closed.is_some();
                visit(Walked {
                    k,
                    line,
                    entry,
                    before: line_y,
                    top: if opened.is_some() {
                        line_y
                    } else {
                        line_y + float.offset
                    },
                    pitch: if split {
                        float.table.part_height(opened, closed)
                    } else {
                        float.height
                    },
                    from: opened,
                    to: closed,
                });
                continue;
            }
            let above = if opened.is_some() {
                Px::ZERO
            } else {
                self.line_above(k, first)
            };
            let pitch = match &entry.content {
                Content::Table(nested) if opened.is_some() || closed.is_some() => nested.part_height(opened, closed),
                _ => line.pitch(),
            };
            let walked = Walked {
                k,
                line,
                entry,
                before: line_y,
                top: line_y + above,
                pitch,
                from: opened,
                to: closed,
            };
            line_y = walked.bottom();
            visit(walked);
        }
        line_y
    }

    /// The height of its part from `from` to `to` ([`CellFlow::walk`]), and the space after
    /// the last block where the part ends the cell; down to the foot of a floating table in it
    /// and what it keeps below ([`NestedFloat::below`]).
    pub fn part_height(&self, from: &CellAt, to: &CellAt) -> Px {
        self.reach(from, to, NestedFloat::below)
    }

    /// [`CellFlow::part_height`] as a page's room is held to it in mode 15: without what a
    /// floating table keeps below, which goes past the page's foot (Word, measured:
    /// `nested-float-word.json`, `foot_bottom_over`).
    pub fn part_room(&self, from: &CellAt, to: &CellAt) -> Px {
        self.reach(from, to, |_| Px::ZERO)
    }

    fn reach(&self, from: &CellAt, to: &CellAt, below: impl Fn(&NestedFloat) -> Px) -> Px {
        let mut foot = None;
        let lines = self.walk(from, to, Px::ZERO, |w| {
            if let Some(float) = w.entry.floats() {
                foot = foot.max(Some(w.top + w.pitch + below(float)));
            }
        });
        let end = if self.ends(to) { lines + self.after } else { lines };
        foot.map_or(end, |foot| end.max(foot))
    }

    /// [`CellFlow::walk`] of a cell whose lines go `offset` down under its `w:vAlign`
    /// ([`CellFlow::align_offset`]), its top at `y`: a floating table in it stays where it is
    /// without it (Word, measured: `nested-float-word.json`, `valign_center`).
    pub fn walk_aligned<'c, 'p>(
        &'c self,
        (from, to): (&'p CellAt, &'p CellAt),
        (y, offset): (Px, Px),
        mut visit: impl FnMut(Walked<'c, 'p>),
    ) {
        self.walk(from, to, y + offset, |w| {
            let floats = w.entry.floats().is_some();
            visit(if floats {
                Walked {
                    top: w.top - offset,
                    ..w
                }
            } else {
                w
            });
        });
    }

    /// How many of its stacked lines from `start` end at or above `limit` when the first
    /// starts at `top` (`_fitting`).
    pub fn fitting(&self, start: usize, top: Px, limit: Px) -> usize {
        let mut end = start;
        while end < self.stack.len() && top + self.slice_height(start, end + 1) <= limit {
            end += 1;
        }
        end
    }

    /// How far down its lines -- and the drawings anchored in it -- go under its
    /// `w:vAlign`, `space` the room between its margins (`align_offset`): the height
    /// aligned is its content's, down to the foot of a drawing text does not wrap around
    /// that starts above its bottom margin (`make_cell_valign_probe.py`, F.25).
    pub fn align_offset(&self, space: Px) -> Px {
        let mut height = self.content;
        for (top, foot) in &self.loose {
            if *top - self.margin_top < space {
                height = height.max(*foot - self.margin_top);
            }
        }
        match self.align {
            Align::Top => Px::ZERO,
            Align::Center => {
                let half = (space - height).scale(1, 2).unwrap_or(Px::ZERO);
                half.max(Px::ZERO)
            }
            Align::Bottom => (space - height).max(Px::ZERO),
        }
    }
}

/// `w:trHeight` and its rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowHeight {
    /// The height stated, twips (0 unstated).
    pub value: i64,
    /// `exact` (else at least).
    pub exact: bool,
}

/// One row, measured.
#[derive(Debug, Clone)]
pub struct RowFlow {
    /// Its cells.
    pub cells: Vec<CellFlow>,
    /// The border on the edge above it (the table's top border for the first).
    pub top_border: Px,
    /// From below that border to the edge below.
    pub height: Px,
    /// `w:trHeight`.
    pub stated: RowHeight,
    /// `w:cantSplit`.
    pub cant_split: bool,
    /// `w:tblHeader`.
    pub header: bool,
}

impl RowFlow {
    /// Whether it is never split across pages: `w:cantSplit`, or a height stated exact --
    /// Word moves such a row whole, its content clipped or not (measured:
    /// `row-split-word.json`, `exact_height`, `exact_height_full`).
    pub fn unsplittable(&self) -> bool {
        self.cant_split || (self.stated.exact && self.stated.value != 0)
    }

    /// The least height a part of it on a page has between its margins: an at-least
    /// `w:trHeight`, for a split row's part on a later page as for the row (Word, measured:
    /// `row-split-word.json`, `at_least_tall`).
    pub fn floor(&self) -> Px {
        if self.stated.exact || self.stated.value == 0 {
            Px::ZERO
        } else {
            Px::twips(self.stated.value)
        }
    }

    /// Each cell's own top and bottom borders' widths, twips.
    pub fn cells_borders(&self) -> Vec<(i64, i64)> {
        self.cells.iter().map(|c| (c.border_top, c.border_bottom)).collect()
    }
}

/// The row's height between its top border and the edge below (`row_height`): the tallest
/// cell with its margins, at least `w:trHeight` and the margins, or exactly `w:trHeight`
/// less the border above; a cell merged down counts only its margins here.
pub fn row_height(row: &RowFlow) -> Px {
    let RowHeight { value, exact } = row.stated;
    if exact && value != 0 {
        return Px::twips(value) - row.top_border;
    }
    let floor = row.floor();
    row.cells
        .iter()
        .map(|c| {
            let content = if c.merge_stated { Px::ZERO } else { c.content };
            content.max(floor) + c.margins()
        })
        .max()
        .unwrap_or(Px::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stacked_line_keeps_its_room_exact_in_half_the_room() {
        let room = StackedRoom {
            above: Px::twips(120),
            pitch: Px::ratio(2_875, 48).unwrap_or(Px::ZERO),
            below: Px::ZERO,
            box_before: Px::twips(3),
            box_after: Px::int(-2),
        };
        let line = StackedLine::new(1, 2, room);
        assert_eq!(
            StackedRoom {
                above: line.above(),
                pitch: line.pitch(),
                below: line.below(),
                box_before: line.box_before(),
                box_after: line.box_after(),
            },
            room
        );
        assert_eq!(line.height(), room.above + room.pitch + room.below);
        assert_eq!(std::mem::size_of::<StackedLine>(), 96);
    }

    fn row(value: i64, exact: bool, cant_split: bool) -> RowFlow {
        RowFlow {
            cells: Vec::new(),
            top_border: Px::ZERO,
            height: Px::ZERO,
            stated: RowHeight { value, exact },
            cant_split,
            header: false,
        }
    }

    #[test]
    fn an_exact_row_is_never_split_and_an_at_least_row_keeps_its_floor_on_each_page() {
        assert!(row(0, false, true).unsplittable());
        assert!(row(6000, true, false).unsplittable());
        assert!(
            !row(0, true, false).unsplittable(),
            "exact with no height states nothing"
        );
        assert!(!row(6000, false, false).unsplittable());
        assert_eq!(row(1200, false, false).floor(), Px::twips(1200));
        assert_eq!(row(1200, true, false).floor(), Px::ZERO);
        assert_eq!(row(0, false, false).floor(), Px::ZERO);
    }
}
