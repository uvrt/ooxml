//! Owns: a table resolved through its style, as pptx2svg 0.3.10 resolves one
//! (`resolve/view.py`'s `_resolve_table`):
//! - its style: the one its `a:tableStyleId` names, plain where it names none or one nobody has
//!   ([`ooxml_slides::Deck::table_style_drawn`]);
//! - a deck's own style as PowerPoint draws it: each `wholeTbl` edge it leaves unstated a
//!   1 pt black line (measured in PowerPoint 16, production feedback round 3; a built-in's id
//!   and a style without `wholeTbl` left alone);
//! - each cell's regions, lowest precedence first: the whole table, the banded column and row
//!   (the header and total rows and the first and last columns outside the banding, each only where
//!   the style has it: `observations/windows/table-styles.json`), the last
//!   and first column, the total and header row, a corner; each laid over the one before,
//!   its four sides at its own boundary and its inside lines within it;
//! - an edge two cells share drawn as one of them says of its own, the one PowerPoint asks
//!   ([`ooxml_slides::table::edges`]: the cell before the edge, never the one behind it); where
//!   that cell says nothing, as the style's region of higher precedence states it, whichever side
//!   it is on (measured on PowerPoint's PDF export of "Themed Style 1");
//! - a border as its line, or the theme line style its `a:lnRef` names: a cell's own that states
//!   no fill is not drawn, a style's is black; a fill as stated, the cell's own over its style's,
//!   else the theme fill style its `a:fillRef` names;
//! - each cell's text through its chain, the regions' `a:tcTxStyle`s as its table-style layer,
//!   with the cell's own margins and anchor (`a:tcPr`);
//! - the style's background (`a:tblBg`): a fill or a theme fill style, effects or a theme
//!   effect style.
//!
//! Must not: lay out a row or paint (the painter's), or hold a built-in style's data
//! (ooxml-drawingml's catalogue).

use super::{
    stroke, OnlyCells, Paint, PartLine, SheetContext, TableBorderLook, TableCellLook, TableLook, TableRowLook,
};
use crate::text_chain::Holder;
use ooxml_colour::ResolvedColour;
use ooxml_drawingml::resolve::{self, Resolved, ResolvedEffects, ResolvedOutline};
use ooxml_drawingml::source::{Fill, Outline, StyleRef};
use ooxml_drawingml::table_styles::{self, Border, Region, RegionStyle, RegionText, TableStyle};
use ooxml_drawingml::text::{ListStyle, ParagraphProperties, RunProperties};
use ooxml_drawingml::tree::{self, TableCell};
use ooxml_slides::table::edges::{Lines, Segment};
use ooxml_slides::table::format::Side;
use ooxml_slides::table::{Merged, Region as Area};
use std::borrow::Cow;
use std::collections::HashSet;

impl OnlyCells {
    /// Every cell of `table`, as the deck holds it.
    #[must_use]
    pub fn all(table: &tree::Table) -> OnlyCells {
        let rows = table.rows.iter().enumerate();
        OnlyCells {
            cells: rows
                .flat_map(|(r, row)| (0..row.cells.len()).map(move |c| (r, c)))
                .collect(),
            rows: Vec::new(),
        }
    }
}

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
    fn edge(&self, edge: Side) -> Option<Placed<'s>> {
        match edge {
            Side::Top => self.top,
            Side::Bottom => self.bottom,
            Side::Left => self.left,
            Side::Right => self.right,
        }
    }

    fn edge_mut(&mut self, edge: Side) -> &mut Option<Placed<'s>> {
        match edge {
            Side::Top => &mut self.top,
            Side::Bottom => &mut self.bottom,
            Side::Left => &mut self.left,
            Side::Right => &mut self.right,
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
            edge.get_or_insert_with(table_styles::unstated_edge);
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
        let bounds = |on: bool, region| on && style.region(region).is_some();
        if flags.band_col {
            let (first, last) = (
                bounds(flags.first_col, Region::FirstCol),
                bounds(flags.last_col, Region::LastCol),
            );
            if let Some(b) = band(column, first, last, columns) {
                let region = if b == 0 { Region::Band1V } else { Region::Band2V };
                out.push((region, all_rows, (column, column)));
            }
        }
        if flags.band_row {
            let (first, last) = (
                bounds(flags.first_row, Region::FirstRow),
                bounds(flags.last_row, Region::LastRow),
            );
            if let Some(b) = band(row, first, last, rows) {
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
    fn cell_style<'s>(&self, style: &'s TableStyle, at: (usize, usize), cell: &TableCell) -> CellStyle<'s> {
        let mut merged = CellStyle::default();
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
                (Side::Top, row == first_row, &b.top, &b.inside_h),
                (Side::Bottom, row_end == last_row, &b.bottom, &b.inside_h),
                (Side::Left, column == first_col, &b.left, &b.inside_v),
                (Side::Right, column_end == last_col, &b.right, &b.inside_v),
            ] {
                if let Some(line) = if at_boundary { outer } else { inner } {
                    *merged.edge_mut(edge) = Some((line, region.rank()));
                }
            }
        }
        merged
    }

    fn cell(&self, (row, column): (usize, usize)) -> Option<&TableCell> {
        self.table.rows.get(row)?.cells.get(column)
    }

    /// The grid with its merges.
    fn lines(&self) -> Lines {
        let mut merges = Vec::new();
        for (top, row) in self.table.rows.iter().enumerate() {
            for (left, cell) in row.cells.iter().enumerate() {
                let (rows, columns) = (span(cell.row_span), span(cell.grid_span));
                if !cell.h_merge && !cell.v_merge && (rows > 1 || columns > 1) {
                    merges.push(Area {
                        top,
                        left,
                        bottom: top + rows - 1,
                        right: left + columns - 1,
                    });
                }
            }
        }
        Lines::new(self.rows, self.columns, Merged::new(merges))
    }
}

/// What a table's style gives one of its cells, under the cell's own.
#[derive(Debug)]
pub struct StyleGives<'s>(CellStyle<'s>);

impl<'s> StyleGives<'s> {
    /// The fill, where the style states one (one of the theme's, by reference, is not told).
    #[must_use]
    pub fn fill(&self) -> Option<&'s Fill> {
        self.0.fill
    }

    /// The line on `side`.
    #[must_use]
    pub fn edge(&self, side: Side) -> Option<&'s Border> {
        self.0.edge(side).map(|(border, _)| border)
    }
}

/// `each` called with every cell of `table` that is not merged into another, its place, and what
/// `style`, as PowerPoint draws it, gives it.
pub fn each_styled_cell(
    table: &tree::Table,
    style: &TableStyle,
    mut each: impl FnMut((usize, usize), &TableCell, &StyleGives<'_>),
) {
    let style = unstated_edges_black(style);
    let grid = Grid {
        table,
        rows: table.rows.len(),
        columns: table.columns.len(),
    };
    for (r, row) in table.rows.iter().enumerate() {
        let own = row
            .cells
            .iter()
            .enumerate()
            .filter(|(_, cell)| !cell.h_merge && !cell.v_merge);
        for (c, cell) in own {
            each((r, c), cell, &StyleGives(grid.cell_style(&style, (r, c), cell)));
        }
    }
}

/// `cell`'s own line on `side`.
#[must_use]
pub fn own_line(cell: &TableCell, side: Side) -> Option<&Outline> {
    match side {
        Side::Top => cell.border_top.as_ref(),
        Side::Bottom => cell.border_bottom.as_ref(),
        Side::Left => cell.border_left.as_ref(),
        Side::Right => cell.border_right.as_ref(),
    }
}

/// A line as stated: a cell's own, or its style's.
enum Stated<'t, 's> {
    Own(&'t Outline),
    Style(&'s Border),
}

/// A table's edges, each with the one line it is drawn with.
struct Edges<'t, 's> {
    grid: Grid<'t>,
    lines: Lines,
    styles: Vec<Vec<CellStyle<'s>>>,
}

impl<'t, 's> Edges<'t, 's> {
    fn of(grid: Grid<'t>, style: &'s TableStyle) -> Edges<'t, 's> {
        let row = |(r, row): (usize, &tree::TableRow)| {
            let cells = row.cells.iter().enumerate();
            cells.map(|(c, cell)| grid.cell_style(style, (r, c), cell)).collect()
        };
        let styles = grid.table.rows.iter().enumerate().map(row).collect();
        Edges {
            lines: grid.lines(),
            styles,
            grid,
        }
    }

    /// The line of `segment`: the own line of the cell PowerPoint asks; without one, of the
    /// lines the style gives the cells on either side the one of the region of higher
    /// precedence, of two alike the one before the edge.
    fn stated(&self, segment: Segment) -> Option<Stated<'t, 's>> {
        let (asked, side) = self.lines.decides(segment)?;
        let table: &'t tree::Table = self.grid.table;
        let cell = table.rows.get(asked.0)?.cells.get(asked.1)?;
        if let Some(own) = own_line(cell, side) {
            return Some(Stated::Own(own));
        }
        let mut found: Option<Placed<'s>> = None;
        for ((row, column), side) in self.lines.neighbours(segment) {
            let style = self.styles.get(row).and_then(|row| row.get(column));
            if let Some((line, rank)) = style.and_then(|s| s.edge(side)) {
                if found.is_none_or(|(_, known)| rank > known) {
                    found = Some((line, rank));
                }
            }
        }
        found.map(|(line, _)| Stated::Style(line))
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
        let found = self.deck.table_style_drawn(table.style_id.as_deref());
        let style = unstated_edges_black(&found);
        let style = &*style;
        let grid = Grid {
            table,
            rows: table.rows.len(),
            columns: table.columns.len(),
        };
        if let Some(only) = &self.only {
            return self.only_cells((&grid, style), only, part);
        }
        let edges = Edges::of(grid, style);
        let row = |(r, (row, styles)): (usize, (&tree::TableRow, &Vec<CellStyle<'_>>))| TableRowLook {
            height: row.height,
            cells: (row.cells.iter().zip(styles).enumerate())
                .map(|(c, (cell, style))| self.table_cell(cell, style, self.borders(&edges, (r, c)), part))
                .collect(),
        };
        let rows = table.rows.iter().zip(&edges.styles).enumerate().map(row).collect();
        let (background, effects) =
            (style.background.as_ref()).map_or((None, None), |b| self.table_background(b, part));
        TableLook {
            columns: table.columns.clone(),
            rows,
            first_row: table.regions.first_row,
            background,
            effects,
        }
    }

    /// The table of `grid` with the cells `only` names, each as [`SheetContext::table`] resolves
    /// it but without its edges, which are drawn with the whole; of their neighbours in a row the
    /// spans.
    fn only_cells(&self, (grid, style): (&Grid<'_>, &TableStyle), only: &OnlyCells, part: &str) -> TableLook {
        let asked: HashSet<usize> = only.cells.iter().map(|at| at.0).collect();
        let cell = |at: (usize, usize), cell: &TableCell| match only.cells.contains(&at) {
            true => self.table_cell(
                cell,
                &grid.cell_style(style, at, cell),
                TableBorderLook::default(),
                part,
            ),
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

    /// The edges of the cell `at` as they are drawn: a side with one line for all of its length,
    /// or, on a merged cell, the lines of its parts. A cell a merge covers has none.
    fn borders(&self, edges: &Edges<'_, '_>, at: (usize, usize)) -> TableBorderLook {
        let mut look = TableBorderLook::default();
        if edges.grid.cell(at).is_none_or(|cell| cell.h_merge || cell.v_merge) {
            return look;
        }
        let region = edges.lines.region(at);
        for (side, slot) in [
            (Side::Top, &mut look.top),
            (Side::Bottom, &mut look.bottom),
            (Side::Left, &mut look.left),
            (Side::Right, &mut look.right),
        ] {
            let line = |segment: &Segment| match edges.stated(*segment)? {
                Stated::Own(line) => self.own_table_line(line),
                Stated::Style(line) => self.table_border(line),
            };
            let segments = edges.lines.edge(region, side);
            let mut lines: Vec<Option<ResolvedOutline>> = segments.iter().map(line).collect();
            if lines.windows(2).all(|pair| pair.first() == pair.last()) {
                *slot = lines.pop().flatten();
                continue;
            }
            let parts = segments.iter().zip(lines);
            look.parts.extend(parts.filter_map(|(segment, line)| {
                Some(PartLine {
                    side,
                    at: segment.at,
                    line: line?,
                })
            }));
        }
        look
    }

    fn table_cell(
        &self,
        cell: &TableCell,
        style: &CellStyle<'_>,
        borders: TableBorderLook,
        part: &str,
    ) -> TableCellLook {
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
            borders,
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
            Border::Reference(reference) => {
                let mut line = self.line_reference(reference)?;
                let (theme, _) = self.theme.as_ref()?;
                if let Some(width) = theme.formats.line_style(reference.idx).and_then(|l| l.width) {
                    line.width = stroke::border(width);
                }
                Some(line)
            }
            Border::Line(line) => self.table_line(line),
        }
    }

    /// A cell's own line: none where it states no fill (measured, decision
    /// table-lines-2026-12-29), black where it states one this cannot draw.
    fn own_table_line(&self, line: &Outline) -> Option<ResolvedOutline> {
        line.fill.as_ref()?;
        self.table_line(line)
    }

    /// A line, black where it states no colour it can draw.
    fn table_line(&self, line: &Outline) -> Option<ResolvedOutline> {
        let mut resolved = resolve::outline(&self.colours, line, None).ok().flatten()?;
        resolved.width = stroke::border(resolved.width);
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
