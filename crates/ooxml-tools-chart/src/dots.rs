//! Owns: a lying dot chart ([`ooxml_chart::dots`]) under the chart tools: read and planned on
//! the plain dot chart it stands for ([`seen`]), an edit made on that and written back with
//! the columns its unseen parts draw from kept beside the table ([`through`]), those of a new
//! chart's workbook ([`add_helpers`]), and the refusal of an edit of one a person took apart
//! ([`taken_apart`]). Any other chart passes as it is.
//!
//! Must not: overwrite a cell a person filled: one in the way is said, as [`crate::block`]
//! says it of the chart's data.

use crate::edit_chart::read_call;
use crate::keeper::{not_supported, refused, sheets_error};
use crate::workbook::workbook_part;
use crate::{ChartAction, EditChart, Warnings};
use ooxml_chart::dots::{self, HelperColumn, State};
use ooxml_chart::edit::{GraphicError, GraphicParts, PartWrite};
use ooxml_opc::{Limits, Package};
use ooxml_sheets::write::{Cached, CellWrite};
use ooxml_sheets::{column_letters, parse_formula, Cell, NewBook, NewCell, NewValue, SheetsError, WorkbookWriter};
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::view::{child, elements, local, text};
use ooxml_xml::Element;
use std::sync::Arc;

/// Why a formula filled down past the chart's cells is not taken out of them.
const NOT_MOVED: &str = "a formula filled down that cannot be moved";

/// The chart part `root` as a reader sees it.
pub(crate) fn seen(root: &Arc<Element>) -> Arc<Element> {
    dots::view(root).map_or_else(|| Arc::clone(root), Arc::new)
}

/// Why no edit is made of the chart `root`, where it is a horizontal dot chart someone took
/// apart: an edit of its parts would part them further. Its title and its text take one.
pub(crate) fn taken_apart(args: &EditChart, root: &Element) -> Option<ToolError> {
    let State::Broken(why) = dots::state(root) else {
        return None;
    };
    if matches!(args.action, ChartAction::SetTitle | ChartAction::SetTextStyle) {
        return None;
    }
    let message = format!(
        "{}: this was a horizontal dot chart and was changed by hand: {why}. It reads as the bars and scatter it is \
         made of, and edit_chart would move those apart; add it again (chart_type dot, orientation horizontal) from \
         what read gives, or edit it in PowerPoint",
        args.target
    );
    Some(ToolError::refusal(
        Refusal::InvalidArguments,
        message,
        WayOut::call(read_call(args)),
    ))
}

/// `edit` of the chart `part` made on the chart as a reader sees it, then written as the
/// chart it is; `address` and `document` name them in a refusal.
///
/// # Errors
/// The edit's; a cell in the way of the helper columns; a workbook that cannot be written.
pub(crate) fn through(
    package: &Package,
    part: &str,
    (address, document): (&str, &str),
    edit: &dyn Fn(&Package) -> Result<GraphicParts<Warnings>, GraphicError>,
) -> Result<GraphicParts<Warnings>, GraphicError> {
    let Some(tree) = package.tree(part)? else {
        return edit(package);
    };
    let before = tree.root();
    let (Some(view), Some(column)) = (dots::view(before), dots::places_column(before)) else {
        return edit(package);
    };
    let held = dots::helper_columns(&view, column).unwrap_or_default();
    let sheet = sheet_of(&view);
    // the helper columns out of the way of the edit, which keeps the table as any chart's
    let book = workbook_part(package, part, before, document).ok().and_then(Result::ok);
    let mut edited = package.with_new_tree(part, tree.with_root(Arc::new(view.clone())));
    let mut cleared = None;
    if let (Some(book), Some(sheet)) = (&book, &sheet) {
        let bytes = package.read(book)?.ok_or_else(|| GraphicError::no_part(book))?;
        if let Some(bytes) = without_helpers(&bytes, sheet, &held)? {
            edited = edited.with_bytes(book, Arc::clone(&bytes));
            cleared = Some(bytes);
        }
    }
    let mut made = edit(&edited)?.without_unchanged(&edited)?;
    if made.writes.is_empty() {
        return Ok(made);
    }
    let mut after = Arc::new(view);
    let mut bytes = None;
    made.writes.retain(|write| match write {
        PartWrite::Tree(name, tree) if name == part => {
            after = Arc::clone(tree.root());
            false
        }
        PartWrite::Bytes(name, given) if Some(name) == book.as_ref() => {
            bytes = Some(Arc::clone(given));
            false
        }
        _ => true,
    });
    let apart = || not_supported("a horizontal dot chart whose data is not in columns");
    let start = dots::helper_start(&after, Some(column)).ok_or_else(apart)?;
    let columns = dots::helper_columns(&after, start).ok_or_else(apart)?;
    let root = dots::written(&after, before, start).ok_or_else(apart)?;
    made.writes
        .push(PartWrite::Tree(part.to_owned(), tree.with_root(Arc::new(root))));
    if let (Some(book), Some(sheet), Some(cleared)) = (book, sheet, cleared) {
        if bytes.is_some() || columns != held {
            let given = with_helpers(address, bytes.unwrap_or(cleared), &sheet, &columns)?;
            made.writes.push(PartWrite::Bytes(book.clone(), given));
            if !made.read.contains(&book) {
                made.read.push(book);
            }
        }
    }
    Ok(made)
}

/// The sheet the chart's categories are on.
fn sheet_of(view: &Element) -> Option<String> {
    let plot = child(child(child(view, "chart")?, "plotArea")?, "lineChart")?;
    let names = child(child(plot, "ser")?, "cat")?;
    let reference = elements(names).find(|e| local(e).ends_with("Ref"))?;
    parse_formula(&text(child(reference, "f")?))
        .ok()?
        .map(|range| range.sheet)
}

/// Every cell of `columns`, its header first.
fn cells(columns: &[HelperColumn]) -> impl Iterator<Item = Cell> + '_ {
    columns.iter().flat_map(|c| {
        let rows = std::iter::once(c.header.0).chain(c.cells.iter().map(|cell| cell.row));
        rows.map(|row| Cell { row, column: c.column })
    })
}

/// The workbook without the helper cells `columns`; `None` where it cannot be opened (the
/// edit then says so itself) or lacks the sheet.
fn without_helpers(
    bytes: &Arc<[u8]>,
    sheet: &str,
    columns: &[HelperColumn],
) -> Result<Option<Arc<[u8]>>, GraphicError> {
    let Ok(mut writer) = WorkbookWriter::open(Arc::clone(bytes), &Limits::default()) else {
        return Ok(None);
    };
    if !writer.has_sheet(sheet).map_err(sheets_error)? {
        return Ok(None);
    }
    let own: Vec<Cell> = cells(columns).collect();
    let moved = |text: &str, rows: i64, columns: i64| {
        ooxml_formula::shift(text, rows, columns).map_err(|_| SheetsError::InvalidWrite(NOT_MOVED.to_owned()))
    };
    for cell in &own {
        // a formula filled down is held once, for the cells below too: a person's keep theirs
        writer
            .release_shared(sheet, *cell, &moved, &own)
            .map_err(sheets_error)?;
    }
    for cell in own {
        writer
            .write(sheet, cell, &CellWrite::Blank, Some(0))
            .map_err(sheets_error)?;
    }
    let out = writer.finish().map_err(sheets_error)?;
    Ok(Some(out.map_or_else(|| Arc::clone(bytes), Arc::from)))
}

/// The workbook with the helper cells `columns`, each cell free before.
fn with_helpers(
    address: &str,
    bytes: Arc<[u8]>,
    sheet: &str,
    columns: &[HelperColumn],
) -> Result<Arc<[u8]>, GraphicError> {
    let mut writer = WorkbookWriter::open(Arc::clone(&bytes), &Limits::default()).map_err(sheets_error)?;
    for cell in cells(columns) {
        if !writer.is_empty(sheet, cell).map_err(sheets_error)? {
            let spelled = cell.reference().map_err(|_| not_supported("a cell off the sheet"))?;
            return Err(refused(&format!(
                "{address}: workbook cell {spelled} is in the way of the chart's data growing; move it in Excel first"
            )));
        }
    }
    for column in columns {
        let mut write = |row: u32, value: &CellWrite| {
            let cell = Cell {
                row,
                column: column.column,
            };
            writer.write(sheet, cell, value, None).map_err(sheets_error)
        };
        write(column.header.0, &CellWrite::Text(column.header.1.to_owned()))?;
        for cell in &column.cells {
            let value = match &cell.formula {
                Some(formula) => CellWrite::Formula {
                    text: formula.clone(),
                    cached: Some(Cached::Number(cell.value)),
                },
                None => CellWrite::Number(cell.value),
            };
            write(cell.row, &value)?;
        }
    }
    let out = writer.finish().map_err(sheets_error)?;
    Ok(out.map_or(bytes, Arc::from))
}

/// The helper columns of the new chart `space` put into its workbook `book`; nothing for any
/// other chart.
///
/// # Errors
/// A column past the sheet's last.
pub(crate) fn add_helpers(book: &mut NewBook, space: &Element) -> Result<(), GraphicError> {
    let (Some(view), Some(start)) = (dots::view(space), dots::places_column(space)) else {
        return Ok(());
    };
    let columns = dots::helper_columns(&view, start).unwrap_or_default();
    for column in &columns {
        let mut put = |row: u32, value: NewValue| {
            let cell = NewCell {
                column: column.column,
                value,
                style: 0,
            };
            match book.rows.iter_mut().find(|(at, _)| *at == row) {
                Some((_, cells)) => cells.push(cell),
                None => {
                    let at = book.rows.iter().take_while(|(r, _)| *r < row).count();
                    book.rows.insert(at, (row, vec![cell]));
                }
            }
        };
        put(column.header.0, NewValue::Text(column.header.1.to_owned()));
        for cell in &column.cells {
            let value = match &cell.formula {
                Some(formula) => NewValue::Formula(formula.clone(), cell.value),
                None => NewValue::Number(cell.value),
            };
            put(cell.row, value);
        }
    }
    if let (Some(last), Some((row, _))) = (columns.last(), book.rows.last()) {
        let letters = column_letters(last.column).map_err(|_| not_supported("a new chart past its sheet's columns"))?;
        book.dimension = format!("A1:{letters}{row}");
    }
    Ok(())
}
