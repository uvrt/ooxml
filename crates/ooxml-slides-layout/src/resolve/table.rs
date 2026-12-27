//! Owns: a table resolved through its style, as pptx2svg 0.3.10 resolves one
//! (`resolve/view.py`'s `_resolve_table`):
//! - its style: the deck's own (`ppt/tableStyles.xml`) of its `a:tableStyleId`, else the
//!   built-in of that GUID ([`ooxml_drawingml::table_styles::builtin`]); the deck's default
//!   where the table names none; none for an id neither knows;
//! - a deck's own style as PowerPoint draws it: each `wholeTbl` edge it leaves unstated a
//!   1 pt black line (measured in PowerPoint 16, production feedback round 3; a built-in's id
//!   and a style without `wholeTbl` left alone);
//! - each cell's regions, lowest precedence first: the whole table, the banded column and row
//!   (the header and total rows and the first and last columns outside the banding), the last
//!   and first column, the total and header row, a corner; each laid over the one before,
//!   its four sides at its own boundary and its inside lines within it;
//! - an edge two single cells share drawn as the region of higher precedence states it,
//!   whichever side it is on (measured on PowerPoint's PDF export of "Themed Style 1");
//! - each cell's own fill and borders over its style's; a border as its line, or the theme
//!   line style its `a:lnRef` names, black where it states no colour; a fill as stated, else
//!   the theme fill style its `a:fillRef` names;
//! - each cell's text through its chain, the regions' `a:tcTxStyle`s as its table-style layer,
//!   with the cell's own margins and anchor (`a:tcPr`);
//! - the style's background (`a:tblBg`): a fill or a theme fill style, effects or a theme
//!   effect style.
//!
//! Must not: lay out a row or paint (the painter's), or hold a built-in style's data
//! (ooxml-drawingml's catalogue).

use super::{OnlyCells, Paint, SheetContext, TableBorderLook, TableCellLook, TableLook, TableRowLook};
use crate::text_chain::Holder;
use ooxml_colour::ResolvedColour;
use ooxml_drawingml::resolve::{Resolved, ResolvedEffects, ResolvedOutline};
use ooxml_drawingml::source::{Fill, Outline, StyleRef};
use ooxml_drawingml::table_styles::{self, Border, Region, RegionStyle, RegionText, TableStyle};
use ooxml_drawingml::text::{ListStyle, ParagraphProperties, RunProperties};
use ooxml_drawingml::tree::{self, TableCell};
use std::borrow::Cow;
use std::collections::HashSet;

/// The edges of a cell, as [`CellStyle`] and [`TableBorderLook`] hold them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

const EDGES: [Edge; 4] = [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right];

/// A table style laid onto one cell, under the cell's own formatting.
#[derive(Debug, Clone, Default)]
struct CellStyle<'s> {
    fill: Option<&'s Fill>,
    fill_ref: Option<&'s StyleRef>,
    text: Option<RegionText>,
    /// Each edge's line and the rank of the region that states it.
    top: Option<Placed<'s>>,
    bottom: Option<Placed<'s>>,
    left: Option<Placed<'s>>,
    right: Option<Placed<'s>>,
}

/// A style's line on an edge, with the rank of the region that states it.
type Placed<'s> = (&'s Border, usize);

/// A region covering a cell, with its own rows and columns (first, last).
type Covering<'s> = (Region, &'s RegionStyle, (usize, usize), (usize, usize));

impl<'s> CellStyle<'s> {
    fn edge(&self, edge: Edge) -> Option<Placed<'s>> {
        match edge {
            Edge::Top => self.top,
            Edge::Bottom => self.bottom,
            Edge::Left => self.left,
            Edge::Right => self.right,
        }
    }

    fn edge_mut(&mut self, edge: Edge) -> &mut Option<Placed<'s>> {
        match edge {
            Edge::Top => &mut self.top,
            Edge::Bottom => &mut self.bottom,
            Edge::Left => &mut self.left,
            Edge::Right => &mut self.right,
        }
    }
}

/// Which banding stripe `index` falls in (0 the first), none outside the banding: the
/// header and footer are outside it and do not advance it.
fn band(index: usize, first: bool, last: bool, count: usize) -> Option<usize> {
    let start = usize::from(first);
    let end = count.saturating_sub(usize::from(last));
    (start <= index && index < end).then(|| (index - start) % 2)
}

/// The span `value` stands for (at least 1).
fn span(value: i64) -> usize {
    usize::try_from(value.max(1)).unwrap_or(1)
}

/// A line drawn 1 pt black: what PowerPoint draws for an edge a deck's own style leaves
/// unstated.
fn black_hairline() -> Border {
    Border::Line(Box::new(Outline {
        width: Some(12_700.0),
        fill: Some(Fill::Solid(ooxml_colour::SourceColour::Srgb {
            hex: "000000".into(),
            transforms: Vec::new(),
            linear: None,
        })),
        ..Outline::default()
    }))
}

/// A deck's own style as PowerPoint draws it: every `wholeTbl` edge it leaves unstated a 1 pt
/// black line. A built-in style's id and a style without `wholeTbl` are left alone.
fn unstated_edges_black(style: &TableStyle) -> Cow<'_, TableStyle> {
    let Some(whole) = style.region(Region::WholeTable) else {
        return Cow::Borrowed(style);
    };
    if table_styles::builtin_name(&style.id).is_some() {
        return Cow::Borrowed(style);
    }
    let b = &whole.borders;
    let edges = [&b.left, &b.right, &b.top, &b.bottom, &b.inside_h, &b.inside_v];
    if edges.iter().all(|e| e.is_some()) {
        return Cow::Borrowed(style);
    }
    let mut owned = style.clone();
    if let Some(whole) = owned
        .regions
        .get_mut(Region::WholeTable.rank())
        .and_then(Option::as_mut)
    {
        let b = &mut whole.borders;
        for edge in [
            &mut b.left,
            &mut b.right,
            &mut b.top,
            &mut b.bottom,
            &mut b.inside_h,
            &mut b.inside_v,
        ] {
            edge.get_or_insert_with(black_hairline);
        }
    }
    Cow::Owned(owned)
}

/// A table's size and flags, for placing a cell in its regions.
struct Grid<'t> {
    table: &'t tree::Table,
    rows: usize,
    columns: usize,
}

impl Grid<'_> {
    /// Every region of `style` covering the cell at `(row, column)`, lowest precedence first,
    /// each with its own rows and columns (first, last).
    fn regions<'s>(&self, style: &'s TableStyle, (row, column): (usize, usize), cell: &TableCell) -> Vec<Covering<'s>> {
        let flags = &self.table.regions;
        let (rows, columns) = (self.rows, self.columns);
        let last_row = row + span(cell.row_span) >= rows;
        let last_col = column + span(cell.grid_span) >= columns;
        let is_first_row = flags.first_row && row == 0;
        let is_last_row = flags.last_row && last_row;
        let is_first_col = flags.first_col && column == 0;
        let is_last_col = flags.last_col && last_col;
        let all_rows = (0, rows - 1);
        let all_cols = (0, columns - 1);
        let mut out = vec![(Region::WholeTable, all_rows, all_cols)];
        if flags.band_col {
            if let Some(b) = band(column, flags.first_col, flags.last_col, columns) {
                let region = if b == 0 { Region::Band1V } else { Region::Band2V };
                out.push((region, all_rows, (column, column)));
            }
        }
        if flags.band_row {
            if let Some(b) = band(row, flags.first_row, flags.last_row, rows) {
                let region = if b == 0 { Region::Band1H } else { Region::Band2H };
                out.push((region, (row, row), all_cols));
            }
        }
        if is_last_col {
            out.push((Region::LastCol, all_rows, (columns - 1, columns - 1)));
        }
        if is_first_col {
            out.push((Region::FirstCol, all_rows, (0, 0)));
        }
        if is_last_row {
            out.push((Region::LastRow, (rows - 1, rows - 1), all_cols));
        }
        if is_first_row {
            out.push((Region::FirstRow, (0, 0), all_cols));
        }
        let corner = if is_first_row && is_first_col {
            Some(Region::NwCell)
        } else if is_first_row && is_last_col {
            Some(Region::NeCell)
        } else if is_last_row && is_first_col {
            Some(Region::SwCell)
        } else if is_last_row && is_last_col {
            Some(Region::SeCell)
        } else {
            None
        };
        if let Some(corner) = corner {
            out.push((corner, (row, row), (column, column)));
        }
        out.into_iter()
            .filter_map(|(region, rows, cols)| style.region(region).map(|r| (region, r, rows, cols)))
            .collect()
    }

    /// `style` laid onto the cell at `at`, region over region.
    fn cell_style<'s>(&self, style: Option<&'s TableStyle>, at: (usize, usize), cell: &TableCell) -> CellStyle<'s> {
        let mut merged = CellStyle::default();
        let Some(style) = style else {
            return merged;
        };
        if self.rows == 0 || self.columns == 0 {
            return merged;
        }
        let (row, column) = at;
        let row_end = row + span(cell.row_span) - 1;
        let column_end = column + span(cell.grid_span) - 1;
        for (region, r, (first_row, last_row), (first_col, last_col)) in self.regions(style, at, cell) {
            if r.fill.is_some() {
                merged.fill = r.fill.as_ref();
                merged.fill_ref = None;
            } else if r.fill_ref.is_some() {
                merged.fill_ref = r.fill_ref.as_ref();
                merged.fill = None;
            }
            if let Some(text) = &r.text {
                merged.text = Some(over(merged.text.take(), text));
            }
            let b = &r.borders;
            for (edge, at_boundary, outer, inner) in [
                (Edge::Top, row == first_row, &b.top, &b.inside_h),
                (Edge::Bottom, row_end == last_row, &b.bottom, &b.inside_h),
                (Edge::Left, column == first_col, &b.left, &b.inside_v),
                (Edge::Right, column_end == last_col, &b.right, &b.inside_v),
            ] {
                if let Some(line) = if at_boundary { outer } else { inner } {
                    *merged.edge_mut(edge) = Some((line, region.rank()));
                }
            }
        }
        merged
    }

    /// Whether the cell at `(row, column)` exists and is single: no span, no merge.
    fn single(&self, row: usize, column: usize) -> bool {
        self.table
            .rows
            .get(row)
            .and_then(|r| r.cells.get(column))
            .is_some_and(|c| span(c.grid_span) == 1 && span(c.row_span) == 1 && !c.h_merge && !c.v_merge)
    }

    /// Two single neighbours given one line on the edge they share: the one the region of
    /// higher precedence states (a merged cell keeps its own edges).
    fn settle_shared_edges<'s>(&self, styles: &mut [Vec<CellStyle<'s>>]) {
        fn at<'s>(styles: &[Vec<CellStyle<'s>>], r: usize, c: usize, edge: Edge) -> Option<Placed<'s>> {
            styles.get(r).and_then(|row| row.get(c)).and_then(|s| s.edge(edge))
        }
        for row in 0..styles.len() {
            for column in 0..styles.get(row).map_or(0, Vec::len) {
                if !self.single(row, column) {
                    continue;
                }
                for ((r, c), own, theirs) in [
                    ((row + 1, column), Edge::Bottom, Edge::Top),
                    ((row, column + 1), Edge::Right, Edge::Left),
                ] {
                    if !self.single(r, c) {
                        continue;
                    }
                    let here = at(styles, row, column, own);
                    let there = at(styles, r, c, theirs);
                    let rank = |e: Option<Placed<'s>>| e.map(|(_, rank)| rank);
                    if rank(here) == rank(there) {
                        continue;
                    }
                    let winner = if rank(here) > rank(there) { here } else { there };
                    for (r, c, edge) in [(row, column, own), (r, c, theirs)] {
                        if let Some(cell) = styles.get_mut(r).and_then(|row| row.get_mut(c)) {
                            *cell.edge_mut(edge) = winner;
                        }
                    }
                }
            }
        }
    }
}

/// `over`'s stated properties over `base`'s.
fn over(base: Option<RegionText>, over: &RegionText) -> RegionText {
    let Some(mut merged) = base else {
        return over.clone();
    };
    if over.bold.is_some() {
        merged.bold = over.bold;
    }
    if over.italic.is_some() {
        merged.italic = over.italic;
    }
    for (slot, value) in [
        (&mut merged.latin, &over.latin),
        (&mut merged.east_asian, &over.east_asian),
        (&mut merged.complex_script, &over.complex_script),
    ] {
        if value.is_some() {
            slot.clone_from(value);
        }
    }
    if over.colour.is_some() {
        merged.colour.clone_from(&over.colour);
    }
    merged
}

/// A region's text style as a list style's default run: the table-style layer of a cell's
/// text chain.
fn text_layer(text: &RegionText) -> ListStyle {
    ListStyle {
        default: Some(ParagraphProperties {
            default_run: Some(RunProperties {
                bold: text.bold,
                italic: text.italic,
                latin: text.latin.clone(),
                east_asian: text.east_asian.clone(),
                complex_script: text.complex_script.clone(),
                colour: text.colour.clone(),
                ..RunProperties::default()
            }),
            ..ParagraphProperties::default()
        }),
        levels: Box::default(),
    }
}

impl SheetContext<'_> {
    /// A table resolved through its style (the module's docs).
    pub(super) fn table(&self, table: &tree::Table, part: &str) -> TableLook {
        let found = self.table_style(table);
        let style = found.as_deref().map(unstated_edges_black);
        let style = style.as_deref();
        let grid = Grid {
            table,
            rows: table.rows.len(),
            columns: table.columns.len(),
        };
        if let Some(only) = &self.only {
            return self.only_cells((&grid, style), only, part);
        }
        let mut styles: Vec<Vec<CellStyle<'_>>> = table
            .rows
            .iter()
            .enumerate()
            .map(|(r, row)| {
                row.cells
                    .iter()
                    .enumerate()
                    .map(|(c, cell)| grid.cell_style(style, (r, c), cell))
                    .collect()
            })
            .collect();
        grid.settle_shared_edges(&mut styles);
        let rows = table
            .rows
            .iter()
            .zip(&styles)
            .map(|(row, styles)| TableRowLook {
                height: row.height,
                cells: row
                    .cells
                    .iter()
                    .zip(styles)
                    .map(|(cell, style)| self.table_cell(cell, style, part))
                    .collect(),
            })
            .collect();
        let (background, effects) = style
            .and_then(|s| s.background.as_ref())
            .map_or((None, None), |b| self.table_background(b, part));
        TableLook {
            columns: table.columns.clone(),
            rows,
            first_row: table.regions.first_row,
            background,
            effects,
        }
    }

    /// The table of `grid` with the cells `only` names, each as [`SheetContext::table`] resolves
    /// it but its edges as its own regions state them; of their neighbours in a row the spans.
    fn only_cells(&self, (grid, style): (&Grid<'_>, Option<&TableStyle>), only: &OnlyCells, part: &str) -> TableLook {
        let asked: HashSet<usize> = only.cells.iter().map(|at| at.0).collect();
        let cell = |at: (usize, usize), cell: &TableCell| match only.cells.contains(&at) {
            true => self.table_cell(cell, &grid.cell_style(style, at, cell), part),
            false => TableCellLook {
                text: None,
                fill: None,
                borders: TableBorderLook::default(),
                grid_span: cell.grid_span,
                row_span: cell.row_span,
                h_merge: cell.h_merge,
                v_merge: cell.v_merge,
            },
        };
        let row = |(r, row): (usize, &tree::TableRow)| {
            let now = only.rows.get(r).unwrap_or(row);
            let cells = if now.cells.is_empty() { &row.cells } else { &now.cells };
            let cells = cells.iter().enumerate().filter(|_| asked.contains(&r));
            TableRowLook {
                height: now.height,
                cells: cells.map(|(c, found)| cell((r, c), found)).collect(),
            }
        };
        TableLook {
            columns: grid.table.columns.clone(),
            rows: grid.table.rows.iter().enumerate().map(row).collect(),
            first_row: grid.table.regions.first_row,
            background: None,
            effects: None,
        }
    }

    /// The table's style: the deck's own of its id (else of the deck's default), else the
    /// built-in of that GUID; none where neither knows it.
    fn table_style(&self, table: &tree::Table) -> Option<std::sync::Arc<TableStyle>> {
        let list = self.deck.table_style_list().ok().flatten();
        let id = table
            .style_id
            .clone()
            .or_else(|| list.as_ref().and_then(|l| l.default_id.clone()))
            .filter(|id| !id.is_empty())?;
        if let Some(own) = list.as_ref().and_then(|l| l.get(&id)) {
            return Some(std::sync::Arc::clone(own));
        }
        table_styles::builtin(&id)
    }

    fn table_cell(&self, cell: &TableCell, style: &CellStyle<'_>, part: &str) -> TableCellLook {
        let extra = style.text.as_ref().map(text_layer);
        let text = cell.text.as_ref().map(|body| {
            let mut text = self.held_text(
                &self.colours,
                body,
                (Holder::TableCell, None),
                (None, None),
                extra.as_ref(),
                part,
            );
            let p = &mut text.properties;
            // a cell's margins and anchor are its `a:tcPr`'s, not its body's
            for (value, slot) in [
                (cell.margin_left, &mut p.margin_left),
                (cell.margin_right, &mut p.margin_right),
                (cell.margin_top, &mut p.margin_top),
                (cell.margin_bottom, &mut p.margin_bottom),
            ] {
                if let Some(v) = value {
                    *slot = v;
                }
            }
            if let Some(anchor) = &cell.anchor {
                p.anchor.clone_from(anchor);
            }
            text
        });
        let own = |edge| match edge {
            Edge::Top => cell.border_top.as_ref(),
            Edge::Bottom => cell.border_bottom.as_ref(),
            Edge::Left => cell.border_left.as_ref(),
            Edge::Right => cell.border_right.as_ref(),
        };
        let [top, bottom, left, right] = EDGES.map(|edge| match own(edge) {
            Some(line) => self.table_line(line),
            None => style.edge(edge).and_then(|(line, _)| self.table_border(line)),
        });
        let stated = cell.fill.as_ref().or(style.fill);
        let mut fill = stated.and_then(|f| self.fill(f, None, None, part));
        if fill.is_none() && cell.fill.is_none() {
            if let Some(reference) = style.fill_ref {
                fill = self.fill_reference(reference);
            }
        }
        TableCellLook {
            text,
            fill,
            borders: TableBorderLook {
                top,
                bottom,
                left,
                right,
            },
            grid_span: cell.grid_span,
            row_span: cell.row_span,
            h_merge: cell.h_merge,
            v_merge: cell.v_merge,
        }
    }

    /// A cell's edge: its line, black where it states no colour it can draw; or the theme line
    /// style its `a:lnRef` names, `phClr` the reference's colour.
    fn table_border(&self, border: &Border) -> Option<ResolvedOutline> {
        match border {
            Border::Reference(reference) => self.line_reference(reference),
            Border::Line(line) => self.table_line(line),
        }
    }

    /// A cell's own or its style's line, black where it states no colour it can draw.
    fn table_line(&self, line: &Outline) -> Option<ResolvedOutline> {
        let mut resolved = self.outline(line, None)?;
        resolved.fill.get_or_insert(Resolved::Solid(ResolvedColour::BLACK));
        Some(resolved)
    }

    /// `a:tblBg`: its fill (none where it is no fill) and its effects, each its own or the
    /// theme's style its reference names.
    fn table_background(
        &self,
        background: &table_styles::TableBackground,
        part: &str,
    ) -> (Option<Paint>, Option<ResolvedEffects>) {
        let fill = match (&background.fill, &background.fill_ref) {
            (Some(fill), _) => self.fill(fill, None, None, part),
            (None, Some(reference)) => self.fill_reference(reference),
            (None, None) => None,
        }
        .filter(|p| p.fill != Resolved::None);
        let effects = match (&background.effects, &background.effect_ref) {
            (Some(effects), _) => self.effects(Some(effects), None),
            (None, Some(reference)) => self.effect_reference(reference),
            (None, None) => None,
        };
        (fill, effects)
    }
}
