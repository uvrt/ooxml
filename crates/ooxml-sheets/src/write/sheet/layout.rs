//! Owns: a sheet's layout as written (xlsx-agent 0.1.43's `edit/layout.py`, and ooxml-edit's
//! `Worksheet.set_row_style`/`set_row_height`): its `cols` read and written back as runs of
//! equal columns ([`ColumnRuns`]), a row's own format and height, its frozen panes and
//! gridlines in its first `sheetView`, the cells an area holds, and the root's children kept
//! in schema order (ECMA-376 Part 1, 18.3.1.99).
//!
//! Freezing writes what Excel's Freeze Panes writes at the first cell not frozen (measured,
//! excel/observations/layout-excel.json: the pane, a selection in each pane it makes, the
//! last one's active cell that cell). Unfreezing keeps the active pane's selection as the
//! sheet's own, as Excel does (decision xlsx-unfreeze-keeps-active-cell-2026-12-09; 0.1 kept
//! only a selection that named no pane).
//!
//! Must not: change a cell's value.

use super::super::nodes::{
    element, insert_child, places, remove_child, replace_child, with_attr, with_attr_first, without_attr,
};
use super::{cells, SheetEdit};
use crate::items::{is, local};
use crate::{Area, Cell, SheetsError};
use ooxml_xml::{Element, Node};
use std::sync::Arc;

/// CT_Worksheet's children in schema order (ECMA-376 Part 1, 18.3.1.99).
const SHEET_ORDER: [&str; 37] = [
    "sheetPr",
    "dimension",
    "sheetViews",
    "sheetFormatPr",
    "cols",
    "sheetData",
    "sheetCalcPr",
    "sheetProtection",
    "protectedRanges",
    "scenarios",
    "autoFilter",
    "sortState",
    "dataConsolidate",
    "customSheetViews",
    "mergeCells",
    "phoneticPr",
    "conditionalFormatting",
    "dataValidations",
    "hyperlinks",
    "printOptions",
    "pageMargins",
    "pageSetup",
    "headerFooter",
    "rowBreaks",
    "colBreaks",
    "customProperties",
    "cellWatches",
    "ignoredErrors",
    "smartTags",
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "picture",
    "oleObjects",
    "webPublishItems",
    "tableParts",
    "extLst",
];

/// The order a `col`'s attributes are written in (others after, as they were).
const COL_ORDER: [&str; 8] = [
    "width",
    "style",
    "hidden",
    "bestFit",
    "customWidth",
    "phonetic",
    "outlineLevel",
    "collapsed",
];

/// One run of columns and their attributes (`min`, `max` aside), in the file's order.
pub type ColumnRun = (u32, u32, Vec<(String, String)>);

/// A sheet's `cols`, read once: each column's attributes, set by column and written back
/// as runs of equal columns (0.1's `Columns`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ColumnRuns {
    runs: Vec<ColumnRun>,
    changed: bool,
}

impl ColumnRuns {
    /// Column `number`'s attributes.
    #[must_use]
    pub fn get(&self, number: u32) -> Vec<(String, String)> {
        self.runs
            .iter()
            .find(|(low, high, _)| (*low..=*high).contains(&number))
            .map(|(_, _, attrs)| attrs.clone())
            .unwrap_or_default()
    }

    /// Set (`Some`) or remove (`None`) attributes of columns `first` to `last`; with
    /// `width_default` a column given attributes gets that width when it has none (Excel
    /// writes one with a column's style, measured). Whether anything changed.
    pub fn set(
        &mut self,
        first: u32,
        last: u32,
        changes: &[(&str, Option<&str>)],
        width_default: Option<&str>,
    ) -> bool {
        let mut out: Vec<ColumnRun> = Vec::new();
        let mut touched = false;
        let mut covered: Vec<(u32, u32)> = Vec::new();
        for (low, high, attrs) in std::mem::take(&mut self.runs) {
            if high < first || low > last {
                out.push((low, high, attrs));
                continue;
            }
            if low < first {
                out.push((low, first - 1, attrs.clone()));
            }
            let mut middle = attrs.clone();
            apply(&mut middle, changes, width_default);
            touched |= middle != attrs;
            out.push((low.max(first), high.min(last), middle));
            covered.push((low.max(first), high.min(last)));
            if high > last {
                out.push((last + 1, high, attrs));
            }
        }
        covered.sort_unstable();
        let mut gaps = Vec::new();
        let mut position = first;
        for (low, high) in covered {
            if low > position {
                gaps.push((position, low - 1));
            }
            position = position.max(high.saturating_add(1));
        }
        if position <= last {
            gaps.push((position, last));
        }
        for (low, high) in gaps {
            let mut fresh = Vec::new();
            apply(&mut fresh, changes, width_default);
            if !fresh.is_empty() {
                touched = true;
                out.push((low, high, fresh));
            }
        }
        out.sort_by_key(|run| (run.0, run.1));
        out.retain(|(_, _, attrs)| !attrs.is_empty());
        self.runs = out;
        self.changed |= touched;
        touched
    }

    /// The runs as written: neighbours with the same attributes joined.
    fn merged(&self) -> Vec<ColumnRun> {
        let mut merged: Vec<ColumnRun> = Vec::new();
        for (low, high, attrs) in &self.runs {
            match merged.last_mut() {
                Some(last) if last.1 + 1 == *low && last.2 == *attrs => last.1 = *high,
                _ => merged.push((*low, *high, attrs.clone())),
            }
        }
        merged
    }
}

fn apply(attrs: &mut Vec<(String, String)>, changes: &[(&str, Option<&str>)], width_default: Option<&str>) {
    for (name, value) in changes {
        match value {
            None => attrs.retain(|(n, _)| n != name),
            Some(value) => match attrs.iter_mut().find(|(n, _)| n == name) {
                Some(found) => (*value).clone_into(&mut found.1),
                None => attrs.push(((*name).to_owned(), (*value).to_owned())),
            },
        }
    }
    if let Some(width) = width_default {
        if !attrs.is_empty() && !attrs.iter().any(|(n, _)| n == "width") {
            attrs.push(("width".into(), width.to_owned()));
        }
    }
}

/// Whether a row has a height of its own of 0 points.
fn zero_height(row: &Element) -> bool {
    flag(row.attribute(None, "customHeight"))
        && row.attribute(None, "ht").and_then(|h| h.trim().parse::<f64>().ok()) == Some(0.0)
}

/// Whether an attribute's value is on (`1`, `true`).
fn flag(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_lowercase().as_str(), "1" | "true"))
}

impl SheetEdit {
    /// The sheet's `cols` as runs.
    pub(crate) fn columns(&self) -> ColumnRuns {
        let mut runs = Vec::new();
        for cols in self.root.child_elements().filter(|c| is(c, "cols")).take(1) {
            for col in cols.child_elements().filter(|c| is(c, "col")) {
                let number = |n| {
                    col.attribute(None, n)
                        .filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
                        .and_then(|v| v.parse::<u32>().ok())
                };
                if let (Some(low), Some(high)) = (number("min"), number("max")) {
                    let attrs = col
                        .attributes()
                        .iter()
                        .filter(|a| !matches!(a.name.local(), "min" | "max"))
                        .map(|a| (a.name.local().to_owned(), a.value.to_string()))
                        .collect();
                    runs.push((low, high, attrs));
                }
            }
        }
        ColumnRuns { runs, changed: false }
    }

    /// `columns` written as the sheet's `cols` (taken out when it holds none), where they
    /// changed.
    pub(crate) fn put_columns(&mut self, columns: &ColumnRuns) {
        if !columns.changed {
            return;
        }
        let merged = columns.merged();
        let cols = (!merged.is_empty()).then(|| {
            let children = merged
                .iter()
                .map(|(low, high, attrs)| {
                    let (low, high) = (low.to_string(), high.to_string());
                    let mut ordered: Vec<(&str, &str)> = vec![("min", &low), ("max", &high)];
                    for name in COL_ORDER {
                        if let Some((n, v)) = attrs.iter().find(|(n, _)| n == name) {
                            ordered.push((n, v));
                        }
                    }
                    for (n, v) in attrs.iter().filter(|(n, _)| !COL_ORDER.contains(&n.as_str())) {
                        ordered.push((n, v));
                    }
                    Node::Element(Arc::new(element(&self.root, "col", &ordered, Vec::new())))
                })
                .collect();
            element(&self.root, "cols", &[], children)
        });
        self.put_child("cols", cols);
    }

    /// The root's first child `name` replaced by `node` (taken out for `None`), or `node`
    /// put in among the children in schema order; `sheetData`'s place found again.
    pub(super) fn put_child(&mut self, name: &str, node: Option<Element>) {
        let existing = places(&self.root, name).next().map(|(i, _)| i);
        let root = match (existing, node) {
            (Some(at), Some(node)) => replace_child(&self.root, at, Node::Element(Arc::new(node))),
            (Some(at), None) => remove_child(&self.root, at),
            (None, None) => return,
            (None, Some(node)) => {
                let later = SHEET_ORDER
                    .iter()
                    .position(|n| *n == name)
                    .and_then(|at| SHEET_ORDER.get(at + 1..))
                    .unwrap_or_default();
                let at = self
                    .root
                    .children()
                    .iter()
                    .position(|n| n.as_element().is_some_and(|e| later.contains(&local(e))))
                    .unwrap_or(self.root.children().len());
                insert_child(&self.root, at, Node::Element(Arc::new(node)))
            }
        };
        self.root = Arc::new(root);
        self.data = places(&self.root, "sheetData").next().map_or(self.data, |(i, _)| i);
        self.not_plain();
        self.changed = true;
    }

    /// The sheet's default column width as `sheetFormatPr` states it: `defaultColWidth`,
    /// `baseColWidth`, and whether the sheet has a `sheetFormatPr`.
    pub(crate) fn sheet_format(&self) -> (Option<String>, Option<String>, bool) {
        match self.root.child_elements().find(|c| is(c, "sheetFormatPr")) {
            None => (None, None, false),
            Some(node) => (
                node.attribute(None, "defaultColWidth").map(str::to_owned),
                node.attribute(None, "baseColWidth").map(str::to_owned),
                true,
            ),
        }
    }

    /// Row `row`'s own format (`s` with `customFormat`): 0 where it has none.
    pub(crate) fn row_style(&self, row: u32) -> u32 {
        self.row_place(i64::from(row))
            .and_then(|place| self.row(place))
            .filter(|node| flag(node.attribute(None, "customFormat")))
            .and_then(|node| {
                node.attribute(None, "s")
                    .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                    .and_then(|s| s.parse().ok())
            })
            .unwrap_or(0)
    }

    /// Row `row` given its own format (`s`, `customFormat="1"`), or with 0 none; whether
    /// anything changed. Its cells keep theirs.
    pub(crate) fn set_row_style(&mut self, row: u32, style: u32) -> Result<bool, SheetsError> {
        if self.row_style(row) == style {
            return Ok(false);
        }
        let style_text = style.to_string();
        let set: &[(&str, Option<&str>)] = if style == 0 {
            &[("s", None), ("customFormat", None)]
        } else {
            &[("s", Some(&style_text)), ("customFormat", Some("1"))]
        };
        self.change_row(row, style != 0, set)
    }

    /// Row `row` given a height in points (`ht`, `customHeight="1"`), or with `None` its
    /// height taken away; whether anything changed.
    pub(crate) fn set_row_height(&mut self, row: u32, height: Option<f64>) -> Result<bool, SheetsError> {
        let wanted = height.map(ooxml_base::pyfmt::number_text);
        let node = self.row_place(i64::from(row)).and_then(|place| self.row(place));
        let same = match (&wanted, &node) {
            (None, None) => true,
            (None, Some(node)) => {
                node.attribute(None, "ht").is_none() && node.attribute(None, "customHeight").is_none()
            }
            (Some(w), Some(node)) => {
                node.attribute(None, "ht") == Some(w.as_str()) && flag(node.attribute(None, "customHeight"))
            }
            (Some(_), None) => false,
        };
        if same {
            return Ok(false);
        }
        let set: Vec<(&str, Option<&str>)> = match &wanted {
            None => vec![("ht", None), ("customHeight", None)],
            Some(w) => vec![("ht", Some(w.as_str())), ("customHeight", Some("1"))],
        };
        self.change_row(row, wanted.is_some(), &set)
    }

    /// Whether row `row` is hidden (`hidden`; a row of height 0 too, as Excel saves it hidden:
    /// excel/observations/merge-excel.json, zero_height_row).
    pub(crate) fn row_hidden(&self, row: u32) -> bool {
        self.row_place(i64::from(row))
            .and_then(|place| self.row(place))
            .is_some_and(|node| flag(node.attribute(None, "hidden")) || zero_height(&node))
    }

    /// Row `row` hidden or shown; whether anything changed. A row shown that had height 0
    /// gets its height back (`ht` taken away), as it fits its text.
    pub(crate) fn set_row_hidden(&mut self, row: u32, hidden: bool) -> Result<bool, SheetsError> {
        if self.row_hidden(row) == hidden {
            return Ok(false);
        }
        let zero = self
            .row_place(i64::from(row))
            .and_then(|place| self.row(place))
            .is_some_and(|node| zero_height(&node));
        let set: &[(&str, Option<&str>)] = match (hidden, zero) {
            (true, _) => &[("hidden", Some("1"))],
            (false, true) => &[("hidden", None), ("ht", None), ("customHeight", None)],
            (false, false) => &[("hidden", None)],
        };
        self.change_row(row, hidden, set)
    }

    /// Row `row`'s attributes set or taken away, the row made where `create` and there is
    /// none; a row left with nothing but its number and spans taken out.
    fn change_row(&mut self, row: u32, create: bool, set: &[(&str, Option<&str>)]) -> Result<bool, SheetsError> {
        let place = match self.row_place(i64::from(row)) {
            Some(place) => place,
            None if create => self.new_row(i64::from(row))?,
            None => return Ok(false),
        };
        let mut node = self
            .row(place)
            .map(|r| r.as_ref().clone())
            .ok_or_else(|| SheetsError::NoSheetData(self.part.clone()))?;
        for (name, value) in set {
            node = match value {
                Some(value) => with_attr(&node, name, value),
                None => without_attr(&node, name),
            };
        }
        self.not_plain();
        let bare = node.children().is_empty()
            && node
                .attributes()
                .iter()
                .all(|a| matches!(a.name.local(), "r" | "spans"));
        if bare {
            self.remove_row(place)?;
        } else {
            self.put_row(place, node);
        }
        self.changed = true;
        Ok(true)
    }

    /// The positions in `area` that hold a cell, row by row in document order.
    ///
    /// # Errors
    /// As [`SheetEdit::flush`]; a cell reference that cannot be read.
    pub(crate) fn cells_in(&mut self, area: Area) -> Result<Vec<Cell>, SheetsError> {
        self.materialize(crate::store::rows::TreeReason::Area)?;
        self.flush()?;
        let mut out = Vec::new();
        for (number, place) in self.rows.iter() {
            let Ok(number) = u32::try_from(number) else { continue };
            if !(area.first.row..=area.last.row).contains(&number) {
                continue;
            }
            let Some(row) = self.row(place) else { continue };
            for (column, _, _) in cells(&row)? {
                if (area.first.column..=area.last.column).contains(&column) {
                    out.push(Cell { row: number, column });
                }
            }
        }
        Ok(out)
    }

    /// The sheet's first `sheetView`, if any.
    fn view(&self) -> Option<Arc<Element>> {
        let views = self.root.child_elements().find(|c| is(c, "sheetViews"))?;
        views.child_elements().find(|c| is(c, "sheetView")).cloned()
    }

    /// `view` written as the first `sheetView` (its `sheetViews` made where there is none).
    fn put_view(&mut self, view: Element) {
        let views = self.root.child_elements().find(|c| is(c, "sheetViews")).cloned();
        let views = match views {
            Some(views) => {
                let at = places(&views, "sheetView").next().map(|(i, _)| i);
                match at {
                    Some(at) => replace_child(&views, at, Node::Element(Arc::new(view))),
                    None => insert_child(&views, views.children().len(), Node::Element(Arc::new(view))),
                }
            }
            None => element(&self.root, "sheetViews", &[], vec![Node::Element(Arc::new(view))]),
        };
        self.put_child("sheetViews", Some(views));
    }

    /// The top `rows` and left `columns` frozen (both 0: unfrozen), as Excel's Freeze Panes
    /// writes it; whether anything changed.
    pub(crate) fn freeze(&mut self, rows: u32, columns: u32) -> Result<bool, SheetsError> {
        let before = self.view();
        let view = before
            .as_deref()
            .cloned()
            .unwrap_or_else(|| element(&self.root, "sheetView", &[("workbookViewId", "0")], Vec::new()));
        let pane = view.child_elements().find(|c| is(c, "pane")).cloned();
        let selections: Vec<Arc<Element>> = view.child_elements().filter(|c| is(c, "selection")).cloned().collect();
        let mut kept: Vec<Node> = view
            .children()
            .iter()
            .filter(|n| !n.as_element().is_some_and(|e| is(e, "pane") || is(e, "selection")))
            .cloned()
            .collect();
        let mut front = if rows > 0 || columns > 0 {
            frozen_panes(&view, rows, columns)?
        } else {
            unfrozen_selection(pane.as_deref(), &selections)
        };
        front.append(&mut kept);
        let view = view.with_children(ooxml_xml::Children::from_vec(front));
        if before.as_deref() == Some(&view) || (before.is_none() && rows == 0 && columns == 0) {
            return Ok(false);
        }
        self.put_view(view);
        Ok(true)
    }

    /// The sheet's gridlines shown or hidden (`showGridLines`, written first as Excel
    /// writes it); whether anything changed.
    pub(crate) fn set_gridlines(&mut self, shown: bool) -> bool {
        let before = self.view();
        let now = before.as_ref().is_none_or(|v| {
            !matches!(
                v.attribute(None, "showGridLines")
                    .map(|g| g.trim().to_lowercase())
                    .as_deref(),
                Some("0" | "false")
            )
        });
        if now == shown {
            return false;
        }
        let view = before
            .as_deref()
            .cloned()
            .unwrap_or_else(|| element(&self.root, "sheetView", &[("workbookViewId", "0")], Vec::new()));
        let view = if shown {
            without_attr(&view, "showGridLines")
        } else {
            with_attr_first(&view, "showGridLines", "0")
        };
        self.put_view(view);
        true
    }
}

/// The `pane` and `selection`s Excel's Freeze Panes writes for the top `rows` and left
/// `columns` (at least one of them more than 0).
fn frozen_panes(view: &Element, rows: u32, columns: u32) -> Result<Vec<Node>, SheetsError> {
    let mut front: Vec<Node> = Vec::new();
    let top_left = Cell {
        row: rows + 1,
        column: columns + 1,
    };
    let reference = top_left.reference()?;
    let (x, y) = (columns.to_string(), rows.to_string());
    let active = match (rows > 0, columns > 0) {
        (true, true) => "bottomRight",
        (true, false) => "bottomLeft",
        _ => "topRight",
    };
    let mut attributes: Vec<(&str, &str)> = Vec::new();
    if columns > 0 {
        attributes.push(("xSplit", &x));
    }
    if rows > 0 {
        attributes.push(("ySplit", &y));
    }
    attributes.extend([
        ("topLeftCell", reference.as_str()),
        ("activePane", active),
        ("state", "frozen"),
    ]);
    front.push(Node::Element(Arc::new(element(view, "pane", &attributes, Vec::new()))));
    let mut panes = Vec::new();
    if columns > 0 {
        panes.push((
            "topRight",
            Cell {
                row: 1,
                column: columns + 1,
            },
        ));
    }
    if rows > 0 {
        panes.push((
            "bottomLeft",
            Cell {
                row: rows + 1,
                column: 1,
            },
        ));
    }
    if rows > 0 && columns > 0 {
        panes.push(("bottomRight", top_left));
    }
    for (name, cell) in panes {
        let at = cell.reference()?;
        let attributes = [("pane", name), ("activeCell", at.as_str()), ("sqref", at.as_str())];
        front.push(Node::Element(Arc::new(element(
            view,
            "selection",
            &attributes,
            Vec::new(),
        ))));
    }
    Ok(front)
}

/// The selection an unfrozen sheet keeps.
fn unfrozen_selection(pane: Option<&Element>, selections: &[Arc<Element>]) -> Vec<Node> {
    // decision xlsx-unfreeze-keeps-active-cell-2026-12-09: the active pane's selection
    // stays as the sheet's own (Excel); else the first naming no pane (0.1)
    let active = pane
        .as_ref()
        .map(|p| p.attribute(None, "activePane").unwrap_or("topLeft").to_owned());
    let chosen = active
        .and_then(|name| {
            selections
                .iter()
                .find(|s| s.attribute(None, "pane") == Some(name.as_str()))
        })
        .map(|s| without_attr(s, "pane"))
        .or_else(|| {
            selections
                .iter()
                .find(|s| s.attribute(None, "pane").is_none())
                .map(|s| s.as_ref().clone())
        });
    chosen.map(|s| Node::Element(Arc::new(s))).into_iter().collect()
}
