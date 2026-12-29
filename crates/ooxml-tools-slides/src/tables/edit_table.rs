//! Owns: `ppt_edit_table` (pptx-agent 0.1's): the table found ([`found_table`]), the call's
//! forms checked in 0.1's order, and its structure actions -- `set_cells` (each cell by
//! position or by label, `crate::labels`; its text written as `ppt_set_text` writes a cell,
//! the values written by reference kept, a cell's symbol a run before its text,
//! `crate::text::symbol`), `insert_row`, `delete_row`, `insert_column`,
//! `delete_column`, `merge` and `split` (`ooxml_slides::table::structure`) -- with the table's
//! source record and its cells' facts following the change (`ooxml_slides::provenance`), the
//! frame kept in step with the grid (a row's height as drawn, through the layout; a column's
//! width), and the table as the reply reads it.
//!
//! Its look and sizes too: `set_widths` and `set_heights` (each column or row given its size, the frame
//! following), `fit_rows` (rows set to their text's height, the rows changed listed; with an `end` it is
//! `super::fit_end`'s), `format_cells` (fill and borders, `ooxml_slides::table::format`), `set_style`
//! and `set_flags`.
//!
//! `set_cells` from a source too (`from`, `super::from`): the block written from a row, the
//! table's record that of the block. A slide's number by reference in a cell's text (T5),
//! and `fit_rows` on a layout's or master's table, wait for their ports, refused as not
//! supported.
//!
//! Must not: check the deck after the edit (the format's checks) or commit (its editor does).

use super::add_table::again_without;
use super::from::{again, block, fits, Block};
use super::{fit_end, set_frame_extent, style_id, table_in, table_json, with_table};
use crate::args::{EditTable, EditTableAction, EditTableCells, EditTableSide};
use crate::call::DeckCall;
use crate::checks::room::row_changes;
use crate::checks::{row_heights, table_needs, Measuring};
use crate::edit::{DeckEdit, Working};
use crate::read::compact::kind_word;
use crate::read::sheet::pt;
use crate::shapes::{change_shape, emu, fill_of, shape_at};
use crate::text::facts::{by_field, Spot};
use crate::text::spec::{colour_refusal, deck_colour};
use crate::text::symbol::Symbol;
use crate::text::table_text::TableText;
use crate::text::{shape_options, waiting_form, Found};
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_drawingml::shape_props::{Outline, OutlineColour};
use ooxml_slides::provenance::tags::{FACTS_TAG, PROVENANCE_TAG};
use ooxml_slides::provenance::{after_cells, after_column_delete, after_column_insert, after_rows, cells_moved, Moved};
use ooxml_slides::table::format::{self, Border, Side};
use ooxml_slides::table::structure::{self, StructureError};
use ooxml_slides::table::{self as model, table_of, Region};
use ooxml_slides::{Deck, Sheet};
use ooxml_tools::written::Written;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::local;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides:edit_table";

/// `ppt_edit_table`.
pub fn edit_table(args: &EditTable, call: &DeckCall<'_>) -> ToolResult {
    let target = match fit_end::tables(args, call) {
        Ok(tables) if fit_end::is_for(args, &tables) => return fit_end::fit_end(args, &tables, call),
        Ok(tables) => tables.into_iter().next().unwrap_or_default(),
        Err(error) => return ToolResult::failed(error),
    };
    let found = match found_table(call.deck, &target) {
        Ok(found) => found,
        Err(error) => return ToolResult::failed(error),
    };
    if let Err(error) = forms(args, call) {
        return ToolResult::failed(error);
    }
    let picked = (
        args.from_columns.as_deref(),
        args.header.as_deref(),
        args.date_format.as_deref(),
    );
    let from = match args.from_.as_deref() {
        Some(given) => match block(call, given, picked, args.index.map_or(0, index)) {
            Ok(block) => Some(block),
            Err(error) => return ToolResult::failed(error),
        },
        None => None,
    };
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let edit = EditTableEdit {
        args,
        target: &target,
        written: call.written,
        found: &found,
        measuring: call.measuring(),
        from: from.as_ref(),
        retry: again(call),
    };
    let edited = match editor.run(&edit) {
        Ok(edited) => edited,
        Err(error) => return ToolResult::failed(error),
    };
    let address = address(&found);
    let summary = edited
        .out
        .get("summary")
        .and_then(Value::as_str)
        .map_or_else(|| format!("{} on table {address}", args.action.as_str()), str::to_owned);
    let mut done = Done::new(summary);
    done.changed = edited
        .out
        .get("changed")
        .and_then(Value::as_array)
        .map(|c| c.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    done.data = edited.out.get("table").cloned().map(Into::into);
    done.warnings = edited
        .out
        .get("warnings")
        .and_then(Value::as_array)
        .map(|w| w.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let table = edited.out.get("table").unwrap_or(&Value::Null);
    let side = |at: usize| edited.out.pointer(&format!("/frame/{at}")).and_then(Value::as_i64);
    let frame = (side(0).unwrap_or_default(), side(1).unwrap_or_default());
    done.news = Some(super::news::edited(table, frame, args.from_.is_some()).into());
    if args.fit_rows == Some(true) && args.action != EditTableAction::SetCells {
        done.warnings.push(format!(
            "fit_rows is for set_cells; {} ignored it: call the action fit_rows",
            args.action.as_str()
        ));
    }
    done.warnings.extend(fit_end::ignored(args));
    ToolResult::done(done)
}

/// The frame's address, as 0.1 writes it (`256.7`).
fn address(found: &Found) -> String {
    format!("{}.{}", found.sheet, found.local)
}

/// The table `target` names (0.1's `_table`).
///
/// # Errors
/// 0.1's: the shape not found; a shape that holds no table, `invalid_arguments` at `target`
/// offering the sheet's graphic frames.
pub(super) fn found_table(deck: &Deck, target: &str) -> Result<Found, ToolError> {
    let found = shape_at(deck, target, "target")?;
    let element = found.element(deck);
    if element.as_deref().and_then(table_of).is_some() {
        return Ok(found);
    }
    let kind = kind_word(element.as_deref().map_or("", local));
    let sheet = found.sheet.to_string();
    let frames: Vec<String> = shape_options(deck, &found.part, &sheet)
        .into_iter()
        .filter(|o| o.contains("(graphic_frame"))
        .collect();
    let way_out = WayOut::names(frames).unwrap_or_else(|| WayOut::one(Value::from("ppt_add_table")));
    Err(ToolError::refusal(
        Refusal::InvalidArguments,
        format!("{target} is a {kind}, not a table"),
        way_out,
    )
    .at("target"))
}

/// The forms checked before the action, in 0.1's order: `from` (with another action, or
/// beside `cells`), `from`'s own options without it; then a slide's number by reference.
///
/// # Errors
/// As 0.1 refuses them; the waiting forms as not supported.
pub(super) fn forms(args: &EditTable, call: &DeckCall<'_>) -> Result<(), ToolError> {
    let action = args.action;
    if args.from_.is_some() {
        if action != EditTableAction::SetCells {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{} takes no from; from is for set_cells", action.as_str()),
                WayOut::one(Value::from("set_cells")),
            )
            .at("from"));
        }
        if args.cells.is_some() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "from replaces cells: give one",
                WayOut::call(again_without(call, "cells")),
            )
            .at("cells"));
        }
        return Ok(());
    }
    for (name, given) in [
        ("from_columns", args.from_columns.is_some()),
        ("header", args.header.is_some()),
        ("date_format", args.date_format.is_some()),
    ] {
        if given {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("{name} is for from; give from too"),
                WayOut::call(again_without(call, name)),
            )
            .at(name));
        }
    }
    Ok(())
}

/// A field an action needs, refused as 0.1 refuses it where it is missing.
fn need<'v, T>(action: EditTableAction, name: &str, value: Option<&'v T>) -> Result<&'v T, ToolError> {
    value.ok_or_else(|| {
        ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{} needs {name}", action.as_str()),
            WayOut::one(Value::from(name)),
        )
        .at(name)
    })
}

/// A whole number from the call (0 to 10000 by the schema) as an index.
fn index(value: i64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// The edit: the action taken, the records followed, the table read.
struct EditTableEdit<'a> {
    args: &'a EditTable,
    target: &'a str,
    /// The values the host wrote into the cells' text by reference.
    written: &'a [Written],
    /// The table: as the call found it, then as each prepare finds it again on the version
    /// it runs on (another writer may have moved it to another part, or taken it out).
    found: &'a Found,
    measuring: Measuring<'a>,
    /// The cells' text from a source (`set_cells` with `from`).
    from: Option<&'a Block>,
    /// The call made again: the way out of a block too big for the table.
    retry: TryCall,
}

impl DeckEdit for EditTableEdit<'_> {
    /// Every action reads its table's frame (its cells, grid, rows and records) and its tags;
    /// a size fitted to the text, and a style named, the layout, master and theme the text
    /// inherits from and the deck's table styles. A source's rows were resolved by the host
    /// before the call, never from the deck's version.
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let found = found_table(working.deck(), self.target)?;
        let this = EditTableEdit {
            found: &found,
            retry: self.retry.clone(),
            ..*self
        };
        this.prepared(working)
    }
}

impl EditTableEdit<'_> {
    /// [`DeckEdit::prepare`] on the table as this prepare found it.
    fn prepared(&self, working: &mut Working) -> Result<Value, ToolError> {
        let found = self.found;
        working.reads_shape(&found.part, &found.local);
        let address = address(found);
        let frame = Spot::of(found, None);
        let record = frame.record(working, PROVENANCE_TAG)?;
        let mut changed = vec![Value::from(address.clone())];
        // the deck the written text's rows are measured on, to say which it made taller
        let on_slide = matches!(found.sheet, Sheet::Slide(_));
        let writes = self.args.action == EditTableAction::SetCells && on_slide;
        let before = if writes { Some(working.deck_now()?) } else { None };
        let was = frame_height(&table_in(working, &found.part, &found.local)?);
        let Acted {
            after,
            moved,
            gone,
            summary,
            extra,
            warnings,
            written,
        } = self.act(working, record.as_ref(), &address, &mut changed)?;
        if after != record {
            frame.store(working, PROVENANCE_TAG, after.as_ref())?;
        }
        if let Some(moved) = moved {
            let kept = frame.record(working, FACTS_TAG)?;
            if let Some(facts) = cells_moved(kept.as_ref(), moved, &gone) {
                frame.store(working, FACTS_TAG, facts.as_ref())?;
            }
        }
        let frame_h = match (&before, self.args.fit_rows) {
            (Some(_), Some(true)) if !written.is_empty() => Some(self.fit_written(working, &address, &written)?),
            _ => None,
        };
        let fitted = frame_h.is_some();
        let element = table_in(working, &found.part, &found.local)?;
        let table = table_of(&element).ok_or_else(|| ToolError::internal("the frame holds no table", WHERE))?;
        let mut data = match frame_h {
            Some((from, to)) => json!({"address": address, "frame_h": {"from": from, "to": to}}),
            None => table_json(working.deck(), &address, table)?,
        };
        if let (Some(data), Some(before)) = (data.as_object_mut(), before.filter(|_| !written.is_empty())) {
            working.reads_design(&found.part);
            if let Some(rows) = row_changes((&before, table), &address, &written, fitted, self.measuring) {
                data.insert("row_changes".into(), rows);
            }
        }
        if let (Some(data), Some(extra)) = (data.as_object_mut(), extra) {
            if extra.get("unchanged") == Some(&Value::Bool(true)) {
                changed.clear();
            }
            data.extend(extra.into_iter().filter(|(k, _)| k != "unchanged"));
        }
        Ok(json!({
            "changed": changed,
            "summary": summary,
            "table": data,
            "frame": [was, frame_height(&element)],
            "warnings": warnings,
        }))
    }
}

/// What an action did to the table's records: the table record after it, how its cells moved
/// (none: the facts stay), the cells written some other way (their facts go).
struct Acted {
    after: Option<Map<String, Value>>,
    moved: Option<Moved>,
    gone: Vec<(usize, usize)>,
    /// The reply's summary where it is not "{action} on table {address}".
    summary: Option<String>,
    /// What the reply's data says besides the table (`fit_rows`'s); `unchanged` empties
    /// `changed`.
    extra: Option<Map<String, Value>>,
    /// The reply's warnings.
    warnings: Vec<String>,
    /// The cells `set_cells` wrote.
    written: Vec<(usize, usize)>,
}

impl Acted {
    fn new(after: Option<Map<String, Value>>, moved: Option<Moved>, gone: Vec<(usize, usize)>) -> Self {
        Self {
            after,
            moved,
            gone,
            summary: None,
            extra: None,
            warnings: Vec::new(),
            written: Vec::new(),
        }
    }

    /// An action that leaves the records as they are.
    fn kept(record: Option<&Map<String, Value>>) -> Self {
        Self::new(record.cloned(), None, Vec::new())
    }
}

impl EditTableEdit<'_> {
    /// The action taken on the table.
    fn act(
        &self,
        working: &mut Working,
        record: Option<&Map<String, Value>>,
        address: &str,
        changed: &mut Vec<Value>,
    ) -> Result<Acted, ToolError> {
        let address = address.to_owned();
        Ok(match self.args.action {
            EditTableAction::SetCells if self.from.is_some() => self.set_from(working, &address, changed)?,
            EditTableAction::SetCells => {
                let cells = need(self.args.action, "cells", self.args.cells.as_ref())?;
                let mut notes = Vec::new();
                let written = self.set_cells(working, cells, changed, &mut notes)?;
                let mut acted = Acted::new(after_cells(record, &written), None, Vec::new());
                acted.warnings = notes;
                acted.written = written;
                acted
            }
            EditTableAction::InsertRow => {
                let at = self.structure(working, |table| {
                    structure::insert_row(table, &address, self.args.index.map(index), self.args.like.map(index))
                })?;
                self.frame_to_rows(working)?;
                Acted::new(after_rows(record, at, 1), Some(Moved::RowIn(at)), Vec::new())
            }
            EditTableAction::DeleteRow => {
                let at = index(*need(self.args.action, "index", self.args.index.as_ref())?);
                self.structure(working, |table| structure::delete_row(table, &address, at))?;
                self.frame_to_rows(working)?;
                Acted::new(after_rows(record, at, -1), Some(Moved::RowOut(at)), Vec::new())
            }
            EditTableAction::InsertColumn => {
                let (at, width) = self.structure(working, |table| {
                    structure::insert_column(table, &address, self.args.index.map(index), self.args.like.map(index))
                })?;
                self.grow_frame(working, width)?;
                Acted::new(after_column_insert(record, at), Some(Moved::ColumnIn(at)), Vec::new())
            }
            EditTableAction::DeleteColumn => {
                let at = index(*need(self.args.action, "index", self.args.index.as_ref())?);
                let width = self.structure(working, |table| structure::delete_column(table, &address, at))?;
                self.grow_frame(working, -width)?;
                Acted::new(after_column_delete(record, at), Some(Moved::ColumnOut(at)), Vec::new())
            }
            EditTableAction::Merge => {
                let span = need(self.args.action, "span", self.args.span.as_ref())?;
                let area = Region {
                    top: index(span.row),
                    left: index(span.col),
                    bottom: index(span.to_row.unwrap_or(span.row)),
                    right: index(span.to_col.unwrap_or(span.col)),
                };
                self.structure(working, |table| structure::merge(table, &address, area))?;
                let merged: Vec<(usize, usize)> = (area.top..=area.bottom)
                    .flat_map(|row| (area.left..=area.right).map(move |column| (row, column)))
                    .collect();
                Acted::new(after_cells(record, &merged), Some(Moved::None), merged)
            }
            EditTableAction::Split => {
                let span = need(self.args.action, "span", self.args.span.as_ref())?;
                let (row, column) = (index(span.row), index(span.col));
                self.structure(working, |table| structure::split(table, &address, row, column))?;
                Acted::new(record.cloned(), None, Vec::new())
            }
            _ => self.look(working, record, &address)?,
        })
    }

    /// The sizing, format, style and flag actions: the table's look and sizes, its cells as
    /// they were.
    fn look(
        &self,
        working: &mut Working,
        record: Option<&Map<String, Value>>,
        address: &str,
    ) -> Result<Acted, ToolError> {
        Ok(match self.args.action {
            EditTableAction::SetWidths => {
                let sizes = need(self.args.action, "sizes", self.args.sizes.as_ref())?;
                let count = self.table_size(working)?.1;
                let pairs = sized(sizes, self.args.columns.as_deref(), count, "column")?;
                let grown = self.change_table(working, |table| {
                    pairs
                        .iter()
                        .filter_map(|(column, value)| model::set_column_width(table, *column, emu(*value)))
                        .sum::<i64>()
                })?;
                self.grow_frame(working, grown)?;
                Acted::kept(record)
            }
            EditTableAction::SetHeights => {
                let sizes = need(self.args.action, "sizes", self.args.sizes.as_ref())?;
                let count = self.table_size(working)?.0;
                let pairs: Vec<(usize, i64)> = sized(sizes, self.args.rows.as_deref(), count, "row")?
                    .into_iter()
                    .map(|(row, value)| (row, emu(value)))
                    .collect();
                self.change_table(working, |table| model::set_row_heights(table, &pairs))?;
                self.frame_to_rows(working)?;
                Acted::kept(record)
            }
            EditTableAction::FitRows => self.fit_rows(working, record, address)?,
            EditTableAction::FormatCells => {
                self.format_cells(working)?;
                Acted::kept(record)
            }
            EditTableAction::SetStyle => {
                let style = need(self.args.action, "style", self.args.style.as_ref())?;
                working.reads_design(&self.found.part);
                let id = style_id(working.deck(), Some(style))?.unwrap_or_default();
                self.change_table(working, |table| format::set_style_id(table, &id))?;
                Acted::kept(record)
            }
            EditTableAction::SetFlags => {
                let flags = need(self.args.action, "flags", self.args.flags.as_ref())?;
                let changes: Vec<(&str, bool)> = [
                    ("first_row", flags.first_row),
                    ("last_row", flags.last_row),
                    ("first_column", flags.first_column),
                    ("last_column", flags.last_column),
                    ("banded_rows", flags.banded_rows),
                    ("banded_columns", flags.banded_columns),
                ]
                .into_iter()
                .filter_map(|(name, value)| value.map(|v| (name, v)))
                .collect();
                if changes.is_empty() {
                    let names = model::FLAGS.iter().map(|(name, _)| (*name).to_owned());
                    return Err(ToolError::refusal(
                        Refusal::InvalidArguments,
                        "set_flags needs a flag",
                        WayOut::names(names).unwrap_or_else(|| WayOut::one(Value::from("first_row"))),
                    )
                    .at("flags"));
                }
                self.change_table(working, |table| format::set_flags(table, &changes))?;
                Acted::kept(record)
            }
            _ => return Err(ToolError::internal("a cell or structure action came to look", WHERE)),
        })
    }

    /// The table's rows and columns, as the edit has left it.
    fn table_size(&self, working: &mut Working) -> Result<(usize, usize), ToolError> {
        let element = table_in(working, &self.found.part, &self.found.local)?;
        let table = table_of(&element).ok_or_else(|| ToolError::internal("the frame holds no table", WHERE))?;
        Ok((model::rows(table).count(), model::grid_columns(table).count()))
    }

    /// The table changed by `change` (stamped first, written where it changes): its answer.
    fn change_table<R>(&self, working: &mut Working, change: impl FnOnce(&mut Owned) -> R) -> Result<R, ToolError> {
        let answer = change_shape(working, &self.found.part, &self.found.local, |frame, _| {
            let mut out = None;
            with_table(frame, |table| out = Some(change(table)));
            out
        })?;
        answer.ok_or_else(|| ToolError::internal("the frame holds no table", WHERE))
    }

    /// `format_cells` (0.1's `_format_cells`): the rows and columns checked, then each cell
    /// given the fill and the borders.
    fn format_cells(&self, working: &mut Working) -> Result<(), ToolError> {
        let args = self.args;
        let borders = args.borders.as_deref().unwrap_or_default();
        if args.fill.is_none() && borders.is_empty() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "format_cells needs fill or borders",
                WayOut::names(["fill".to_owned(), "borders".to_owned()])
                    .unwrap_or_else(|| WayOut::one(Value::from("fill"))),
            )
            .at("fill"));
        }
        let (rows, columns) = self.table_size(working)?;
        let row_list: Vec<usize> = args
            .rows
            .as_ref()
            .map_or_else(|| (0..rows).collect(), |r| r.iter().map(|v| index(*v)).collect());
        let column_list: Vec<usize> = args
            .columns
            .as_ref()
            .map_or_else(|| (0..columns).collect(), |c| c.iter().map(|v| index(*v)).collect());
        if let Some(row) = row_list.iter().find(|r| **r >= rows) {
            return Err(ToolError::refusal(
                Refusal::NotFound,
                format!("no row {row}"),
                WayOut::one(json!({"rows": rows})),
            )
            .at("rows"));
        }
        if let Some(column) = column_list.iter().find(|c| **c >= columns) {
            return Err(ToolError::refusal(
                Refusal::NotFound,
                format!("no column {column}"),
                WayOut::one(json!({"columns": columns})),
            )
            .at("columns"));
        }
        let fill = args.fill.as_deref().map(fill_of).transpose()?;
        let solid = |given: &str| -> Result<OutlineColour, ToolError> {
            Ok(OutlineColour::Solid(deck_colour(given).map_err(colour_refusal)?))
        };
        let bare = Some(solid("tx1")?);
        let mut lines = Vec::with_capacity(borders.len());
        for border in borders {
            let given = border.color.as_deref().map(solid).transpose()?;
            // no line is no fill: one of width 0 with a colour is still a line to PowerPoint
            let (colour, width) = match emu(border.width) {
                0 => (Some(OutlineColour::Hidden), None),
                width => (given, Some(width)),
            };
            let line = Outline {
                colour,
                width,
                ..Outline::default()
            };
            let sides: &[Side] = match border.side {
                EditTableSide::All => &[Side::Top, Side::Bottom, Side::Left, Side::Right],
                EditTableSide::Top => &[Side::Top],
                EditTableSide::Bottom => &[Side::Bottom],
                EditTableSide::Left => &[Side::Left],
                EditTableSide::Right => &[Side::Right],
            };
            lines.extend(sides.iter().map(|side| Border {
                side: *side,
                line: line.clone(),
                bare: bare.clone(),
            }));
        }
        let cells: Vec<(usize, usize)> = row_list
            .iter()
            .flat_map(|row| column_list.iter().map(move |column| (*row, *column)))
            .collect();
        self.change_table(working, |table| {
            format::format_cells(table, &cells, fill.as_ref(), &lines)
        })
    }

    /// `fit_rows` on the rows `chosen`: each set to its text's height, the frame to the rows'
    /// sum as drawn, any other row its stored height or what its text needs (`before`, the stored
    /// heights).
    fn fit_named(
        &self,
        working: &mut Working,
        address: &str,
        chosen: &[usize],
        before: &[i64],
    ) -> Result<(), ToolError> {
        let found = self.found;
        working.reads_design(&found.part);
        let needs = table_needs(&working.deck_now()?, address, self.measuring).unwrap_or_default();
        let chosen: BTreeSet<usize> = chosen.iter().copied().collect();
        let stated: Vec<i64> = before
            .iter()
            .enumerate()
            .map(|(k, stored)| if chosen.contains(&k) { 0 } else { *stored })
            .collect();
        let drawn = row_heights(&needs, &stated);
        let heights: Vec<(usize, i64)> = drawn
            .iter()
            .copied()
            .enumerate()
            .filter(|(k, _)| chosen.contains(k))
            .collect();
        change_shape(working, &found.part, &found.local, |shape, _| {
            with_table(shape, |table| model::set_row_heights(table, &heights));
            set_frame_extent(shape, None, Some(drawn.iter().sum()));
            Some(())
        })?;
        Ok(())
    }

    /// The rows the cells `written` stand in set to their text's height: the frame's height before
    /// and after, points.
    fn fit_written(
        &self,
        working: &mut Working,
        address: &str,
        written: &[(usize, usize)],
    ) -> Result<(Value, Value), ToolError> {
        let element = table_in(working, &self.found.part, &self.found.local)?;
        let table = table_of(&element).ok_or_else(|| ToolError::internal("the frame holds no table", WHERE))?;
        let merged = model::Merged::of(table);
        let mut rows: Vec<usize> = Vec::new();
        for &(row, column) in written {
            let region = merged.at(row, column);
            let last = if (region.top, region.left) == (row, column) {
                region.bottom
            } else {
                row
            };
            rows.extend(row..=last);
        }
        rows.sort_unstable();
        rows.dedup();
        self.fit_named(working, address, &rows, &model::row_heights(table))?;
        let after = table_in(working, &self.found.part, &self.found.local)?;
        Ok((pt(frame_height(&element)), pt(frame_height(&after))))
    }

    /// `fit_rows` (0.1's `_fit_rows_action`): each row named (every row by default) set to
    /// its text's height, the frame to the rows' sum as drawn; the rows changed listed with
    /// their heights before and after (points), and the frame's; no change where every row
    /// already fits.
    fn fit_rows(
        &self,
        working: &mut Working,
        record: Option<&Map<String, Value>>,
        address: &str,
    ) -> Result<Acted, ToolError> {
        let found = self.found;
        let rows = named_rows(self.args, self.table_size(working)?.0)?;
        if !matches!(found.sheet, Sheet::Slide(_)) {
            return Err(waiting_form(
                "ppt_edit_table",
                "fit_rows on a layout's or master's table",
            ));
        }
        let element = table_in(working, &found.part, &found.local)?;
        let before = table_of(&element).map(model::row_heights).unwrap_or_default();
        let extent_before = frame_height(&element);
        match &rows {
            None => {
                super::fit_rows(
                    working,
                    (&found.part, address),
                    &found.local,
                    None,
                    false,
                    self.measuring,
                )?;
            }
            Some(chosen) => self.fit_named(working, address, chosen, &before)?,
        }
        let element = table_in(working, &found.part, &found.local)?;
        let after = table_of(&element).map(model::row_heights).unwrap_or_default();
        let moved: Vec<Value> = before
            .iter()
            .zip(&after)
            .enumerate()
            .filter(|(_, (old, new))| old != new)
            .map(|(k, (old, new))| json!({"row": k, "from": pt(*old), "to": pt(*new)}))
            .collect();
        let height = (pt(extent_before), pt(frame_height(&element)));
        let mut extra = Map::new();
        extra.insert(
            "fit".into(),
            Value::from(moved.iter().take(FIT_LISTED).cloned().collect::<Vec<_>>()),
        );
        if moved.len() > FIT_LISTED {
            extra.insert("rows_left_out".into(), Value::from(moved.len() - FIT_LISTED));
        }
        extra.insert("frame_h".into(), json!({"from": height.0, "to": height.1}));
        let points = |v: &Value| fixed6_trimmed(v.as_f64().unwrap_or(0.0));
        let summary = if moved.is_empty() && height.0 == height.1 {
            extra.insert("unchanged".into(), Value::Bool(true));
            format!(
                "fit_rows on table {address}: no change, every row {}already fits its text",
                if rows.is_some() { "named " } else { "" }
            )
        } else {
            format!(
                "fit_rows on table {address}: {} row(s) set to their text's height; frame {} -> {} pt",
                moved.len(),
                points(&height.0),
                points(&height.1)
            )
        };
        let mut acted = Acted::kept(record);
        acted.summary = Some(summary);
        acted.extra = Some(extra);
        Ok(acted)
    }

    /// The table's structure changed by `change`: its answer, or its refusal in 0.1's code.
    fn structure<R>(
        &self,
        working: &mut Working,
        change: impl FnOnce(&mut ooxml_xml::owned::Owned) -> Result<R, StructureError>,
    ) -> Result<R, ToolError> {
        let answer = change_shape(working, &self.found.part, &self.found.local, |frame, _| {
            let mut out = None;
            with_table(frame, |table| out = Some(change(table)));
            out
        })?;
        match answer {
            Some(Ok(value)) => Ok(value),
            Some(Err(error)) => {
                let shape = table_in(working, &self.found.part, &self.found.local)?;
                Err(refused(error, table_of(&shape)))
            }
            None => Err(ToolError::internal("the frame holds no table", WHERE)),
        }
    }

    /// The frame's height the rows' as drawn (0.1's `_frame_to_rows`): each row its stored
    /// height (a minimum) or its text's, where more; the stored heights off a slide.
    fn frame_to_rows(&self, working: &mut Working) -> Result<(), ToolError> {
        let found = self.found;
        let needs = if matches!(found.sheet, Sheet::Slide(_)) {
            working.reads_design(&found.part);
            table_needs(&working.deck_now()?, &address(found), self.measuring)
        } else {
            None
        };
        let element = table_in(working, &found.part, &found.local)?;
        let stored = table_of(&element).map(model::row_heights).unwrap_or_default();
        let total: i64 = row_heights(&needs.unwrap_or_default(), &stored).iter().sum();
        change_shape(working, &found.part, &found.local, |shape, _| {
            set_frame_extent(shape, None, Some(total));
            Some(())
        })?;
        Ok(())
    }

    /// The frame's width grown by `dx` EMU (0.1's `_grow_frame`).
    fn grow_frame(&self, working: &mut Working, dx: i64) -> Result<(), ToolError> {
        change_shape(working, &self.found.part, &self.found.local, |shape, _| {
            super::grow_frame_width(shape, dx);
            Some(())
        })?;
        Ok(())
    }

    /// `set_cells` from a source (0.1's `_set_from`): the block written from row `index`
    /// (default 0), column 0, each cell's text replaced, the values those cells held by
    /// reference gone; where the table is larger, a warning that its other cells keep their
    /// text; the table's record that of the block.
    fn set_from(&self, working: &mut Working, address: &str, changed: &mut Vec<Value>) -> Result<Acted, ToolError> {
        let found = self.found;
        let block = self
            .from
            .ok_or_else(|| ToolError::internal("set_from without a source", WHERE))?;
        let (rows, columns) = self.table_size(working)?;
        let top = self.args.index.map_or(0, index);
        if top >= rows {
            return Err(ToolError::refusal(
                Refusal::NotFound,
                format!("no row {top}; the table has {rows}"),
                WayOut::one(json!({"rows": rows})),
            )
            .at("index"));
        }
        let room = format!("the table has {} from row {top}", rows - top);
        fits(block, (rows - top, columns), Some(&room), &self.retry)?;
        let mut written = Vec::new();
        let mut table = TableText::of(found);
        for (k, values) in block.texts()?.iter().enumerate() {
            for (column, text) in values.iter().enumerate() {
                let row = top + k;
                table.write(working, (row, column), text)?;
                changed.push(Value::from(format!("{address}/cell{row},{column}")));
                written.push((row, column));
            }
        }
        let said = table.said();
        table.finish(working)?;
        let (need_rows, need_columns) = block.size;
        let mut acted = Acted::new(Some(block.record.clone()), Some(Moved::None), written.clone());
        acted.written = written;
        acted.warnings.extend(said);
        if top + need_rows < rows || need_columns < columns {
            acted.warnings.push(format!(
                "from filled rows {top}-{}, columns 0-{} of a {rows}x{columns} table; the other cells keep their text",
                top + need_rows - 1,
                need_columns.saturating_sub(1)
            ));
        }
        acted.summary = Some(format!("set_cells on table {address} from {}", block.address));
        let mut extra = Map::new();
        extra.insert("from".into(), Value::Object(block.said.clone()));
        acted.extra = Some(extra);
        Ok(acted)
    }

    /// `set_cells`: each cell found (by position or label, against the table as the cells
    /// before it left it) and its text written, keeping its formatting and the values written
    /// by reference, a cell's symbol a run before its text; the cells written, in order.
    fn set_cells(
        &self,
        working: &mut Working,
        cells: &[EditTableCells],
        changed: &mut Vec<Value>,
        notes: &mut Vec<String>,
    ) -> Result<Vec<(usize, usize)>, ToolError> {
        let found = self.found;
        let address = address(found);
        let size = self.table_size(working)?;
        let by_field = by_field(self.written);
        let mut table = TableText::of(found);
        let mut written = Vec::new();
        for (i, cell) in cells.iter().enumerate() {
            let at = cell_of(&mut table, working, size, &address, cell, i)?;
            let before = table.text(working, at)?;
            let field = format!("cells[{i}]");
            let symbol = match &cell.symbol {
                Some(given) => Symbol::parse(given, &format!("{field}.symbol"))?,
                None => None,
            };
            match &symbol {
                Some(symbol) => {
                    notes.extend(symbol.note(working.office(), &format!("{field}.symbol")));
                    table.write(working, at, &format!("{}{}", symbol.ch, cell.text))?;
                    table.write_symbol(working, at, symbol.ch, &symbol.face())?;
                }
                None => table.write(working, at, &cell.text)?,
            }
            // a value written by reference starts after the symbol
            let shift = usize::from(symbol.is_some());
            let placed = by_field.get(format!("{field}.text").as_str());
            let placed: Vec<_> = placed.into_iter().flatten().map(|(at, w)| (at + shift, *w)).collect();
            table.wrote(working, at, before.as_deref(), &placed)?;
            changed.push(Value::from(format!("{address}/cell{},{}", at.0, at.1)));
            written.push(at);
        }
        notes.extend(table.said());
        table.finish(working)?;
        Ok(written)
    }
}

/// The cell `cell` (the `i`th of `set_cells`) names in `table`, of `rows` and `columns`, as 0.1
/// finds it: each side by position or by label.
///
/// # Errors
/// 0.1's: both or neither of a side; a position past the table; a label naming no row or
/// column, or more than one.
fn cell_of(
    table: &mut TableText<'_>,
    working: &mut Working,
    (rows, columns): (usize, usize),
    address: &str,
    cell: &EditTableCells,
    i: usize,
) -> Result<(usize, usize), ToolError> {
    for (given, label, side) in [
        (cell.row, cell.row_label.as_ref(), "row"),
        (cell.col, cell.col_label.as_ref(), "col"),
    ] {
        let label_name = format!("{side}_label");
        if given.is_some() && label.is_some() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("give {side} or {label_name}, not both"),
                WayOut::names([side.to_owned(), label_name.clone()]).unwrap_or_else(|| WayOut::one(Value::from(side))),
            )
            .at(format!("cells[{i}].{label_name}")));
        }
        if given.is_none() && label.is_none() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("give {side} (from 0) or {label_name}"),
                WayOut::names([side.to_owned(), label_name.clone()]).unwrap_or_else(|| WayOut::one(Value::from(side))),
            )
            .at(format!("cells[{i}].{side}")));
        }
    }
    let (row, column) = (cell.row.map(index), cell.col.map(index));
    if row.is_some_and(|r| r >= rows) || column.is_some_and(|c| c >= columns) {
        let shown = |v: Option<usize>| v.map_or_else(|| "*".to_owned(), |v| v.to_string());
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!(
                "no cell {},{}; the table is {rows}x{columns}",
                shown(row),
                shown(column)
            ),
            size_way_out(rows, columns),
        )
        .at(format!("cells[{i}]")));
    }
    let row = match (row, &cell.row_label) {
        (Some(row), _) => row,
        (None, Some(label)) => table.labelled(working, true)?.find(
            label,
            "row",
            &format!("{address} (labels in column 0)"),
            "ppt_edit_table",
        )?,
        (None, None) => 0,
    };
    let column = match (column, &cell.col_label) {
        (Some(column), _) => column,
        (None, Some(label)) => table.labelled(working, false)?.find(
            label,
            "column",
            &format!("{address} (labels in row 0)"),
            "ppt_edit_table",
        )?,
        (None, None) => 0,
    };
    if table.text(working, (row, column))?.is_none() {
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!("{address}: no cell ({row},{column})"),
            size_way_out(rows, columns),
        ));
    }
    Ok((row, column))
}

/// At most this many rows listed in a `fit_rows` reply; `rows_left_out` counts the rest.
const FIT_LISTED: usize = 40;

/// The rows `fit_rows` is given, of a table of `count`: `None` for every row (`[]`, as strict mode fills
/// it, too).
///
/// # Errors
/// A row the table does not have.
pub(super) fn named_rows(args: &EditTable, count: usize) -> Result<Option<Vec<usize>>, ToolError> {
    let rows: Vec<usize> = args.rows.iter().flatten().map(|row| index(*row)).collect();
    if let Some(row) = rows.iter().find(|row| **row >= count) {
        let last = count.saturating_sub(1);
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!("no row {row}; the table has {count} (rows 0-{last})"),
            WayOut::one(json!({"rows": count})),
        )
        .at("rows"));
    }
    Ok((!rows.is_empty()).then_some(rows))
}

/// A frame's stored height (`p:xfrm/a:ext@cy`), EMU; 0 where it states none.
pub(super) fn frame_height(frame: &ooxml_xml::Element) -> i64 {
    ooxml_xml::view::child(frame, "xfrm")
        .and_then(|x| ooxml_xml::view::child(x, "ext"))
        .and_then(|e| ooxml_xml::view::attr(e, "cy"))
        .and_then(ooxml_base::pystr::py_int)
        .unwrap_or(0)
}

/// `set_widths`/`set_heights`' sizes each with its column or row (0.1's `_sized`): one per
/// `chosen` (`columns`/`rows`), else one for each of the table's `count`.
///
/// # Errors
/// 0.1's: a position past the table, one listed twice, the sizes not one per position.
fn sized(values: &[f64], chosen: Option<&[i64]>, count: usize, what: &str) -> Result<Vec<(usize, f64)>, ToolError> {
    let field = format!("{what}s");
    if let Some(chosen) = chosen {
        if let Some(value) = chosen.iter().map(|v| index(*v)).find(|v| *v >= count) {
            return Err(ToolError::refusal(
                Refusal::NotFound,
                format!("no {what} {value}; the table has {count}"),
                WayOut::one(json!({ field.as_str(): count })),
            )
            .at(field));
        }
        let unique: BTreeSet<i64> = chosen.iter().copied().collect();
        if unique.len() != chosen.len() {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!("a {what} is listed twice"),
                WayOut::one(json!({ field.as_str(): unique.into_iter().collect::<Vec<_>>() })),
            )
            .at(field));
        }
    }
    let order: Vec<usize> = chosen.map_or_else(|| (0..count).collect(), |c| c.iter().map(|v| index(*v)).collect());
    if values.len() != order.len() {
        let hint = if chosen.is_some() {
            String::new()
        } else {
            format!("; or list the {what}s in {field}")
        };
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{} sizes for {} {what}s{hint}", values.len(), order.len()),
            WayOut::one(json!({ "sizes": order.len() })),
        )
        .at("sizes"));
    }
    Ok(order.into_iter().zip(values.iter().copied()).collect())
}

/// The way out of a position past the table: its size.
fn size_way_out(rows: usize, columns: usize) -> WayOut {
    WayOut::one(json!({"rows": rows, "columns": columns}))
}

/// A structure change the table refused, in 0.1's code and words (an `IndexError` is
/// `not_found`, an `ArgumentError` `invalid_arguments`), with the table's size as the way
/// out.
fn refused(error: StructureError, table: Option<&ooxml_xml::Element>) -> ToolError {
    let rows = table.map_or(0, |t| model::rows(t).count());
    let columns = table.map_or(0, |t| model::grid_columns(t).count());
    match error {
        StructureError::Outside(message) => ToolError::refusal(Refusal::NotFound, message, size_way_out(rows, columns)),
        StructureError::Refused(message) => {
            let merged: Vec<Value> = table
                .map(model::regions)
                .unwrap_or_default()
                .into_iter()
                .filter(|r| r.top != r.bottom || r.left != r.right)
                .map(|r| json!({"row": r.top, "col": r.left, "to_row": r.bottom, "to_col": r.right}))
                .collect();
            let way_out = WayOut::options(merged).unwrap_or_else(|| size_way_out(rows, columns));
            ToolError::refusal(Refusal::InvalidArguments, message, way_out)
        }
    }
}

#[cfg(test)]
mod tests;
