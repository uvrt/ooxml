//! Owns: `ppt_edit_table`'s `fit_rows` to an `end`, the y on the slide where the last row ends, and over
//! several tables, `targets`, that get the same rows and one text size (decision table-end-2026-12-29). The
//! header is as tall as its text; the other rows are alike where their texts allow it. Text that does not fit
//! is made smaller, all of it by as much and as little as does it ([`steps`]): never below the least size the
//! application allows a table's text, and never larger than it was. The reply is [`said`]'s.
//!
//! Must not: lay a text out or say what a smaller one is (`ooxml_slides_layout::fit`).

mod said;
mod steps;

use super::edit_table::{forms, found_table, frame_height, named_rows};
use super::from::again;
use super::{set_frame_extent, table_in, with_table};
use crate::args::{EditTable, EditTableAction};
use crate::call::DeckCall;
use crate::checks::{place_of, Measuring};
use crate::edit::{DeckEdit, Working};
use crate::shapes::change_shape;
use crate::text::{text_address, waiting_form, Found};
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_drawingml::tree::Table;
use ooxml_slides::table::{self as model, table_of};
use ooxml_slides::{Deck, Sheet, EMU_PER_POINT};
use ooxml_slides_layout::fit::{fit_table, OneTable};
use ooxml_slides_layout::{resolve_table, OnlyCells, SheetContext};
use ooxml_tools::news::News;
use ooxml_tools::{ArgEnum, Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use said::{answer, list, tenth};
use serde_json::{json, Value};
use steps::{fit, needs, share};

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides:fit_end";
/// The least size of a table's text, points, where the application names none: the smallest in PowerPoint's
/// own list of sizes.
const LEAST: f64 = 8.0;

fn refused(at: &str, message: impl Into<String>, way_out: WayOut) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(at)
}

/// The call `retry` for one of its tables, `table`.
fn one_of(mut retry: TryCall, table: &str) -> WayOut {
    retry.arguments.shift_remove("targets");
    retry.arguments.insert("target".into(), Value::from(table));
    WayOut::call(retry)
}

/// The tables a call names: its `target` and its `targets`, each once.
///
/// # Errors
/// None; or more than one for an action that changes one.
pub(super) fn tables(args: &EditTable, call: &DeckCall<'_>) -> Result<Vec<String>, ToolError> {
    let mut tables: Vec<String> = Vec::new();
    let given = args.target.iter().chain(args.targets.iter().flatten());
    for table in given.filter(|table| !table.trim().is_empty()) {
        if !tables.contains(table) {
            tables.push(table.clone());
        }
    }
    let mut retry = again(call);
    let Some(first) = tables.first() else {
        retry.fill = vec!["target".into()];
        return Err(refused("target", "'target' is required", one_of(retry, "<target>")));
    };
    if tables.len() > 1 && !is_for(args, &tables) {
        let action = args.action.as_str();
        let message = format!("targets is for fit_rows; {action} changes one table: one call for each, in one batch");
        return Err(refused("targets", message, one_of(retry, first)));
    }
    Ok(tables)
}

/// Whether the call is this module's: `fit_rows` to an `end` or over several tables, and `set_heights` that
/// gives an `end` and no sizes.
pub(super) fn is_for(args: &EditTable, tables: &[String]) -> bool {
    match args.action {
        EditTableAction::FitRows => args.end.is_some() || tables.len() > 1,
        EditTableAction::SetHeights => args.end.is_some() && args.sizes.as_ref().is_none_or(Vec::is_empty),
        _ => false,
    }
}

/// What a call that is not says of an `end` it gave all the same.
pub(super) fn ignored(args: &EditTable) -> Option<String> {
    let action = args.action.as_str();
    (args.end).map(|_| format!("end is for fit_rows; {action} ignored it: call the action fit_rows with it"))
}

/// `ppt_edit_table`, for a call that [`is_for`] says is this module's.
pub(super) fn fit_end(args: &EditTable, tables: &[String], call: &DeckCall<'_>) -> ToolResult {
    fitted(args, tables, call).map_or_else(ToolResult::failed, ToolResult::done)
}

fn fitted(args: &EditTable, tables: &[String], call: &DeckCall<'_>) -> Result<Done, ToolError> {
    for table in tables {
        found_table(call.deck, table)?;
    }
    forms(args, call)?;
    let edit = FitEnd {
        args,
        tables,
        least: call.checking.minimums.get("table").copied().unwrap_or(LEAST),
        measuring: call.measuring(),
        retry: again(call),
    };
    let edited = call.editor()?.run(&edit)?;
    let changed = edited.out.get("changed").cloned().unwrap_or_default();
    let changed: Vec<String> = serde_json::from_value(changed).unwrap_or_default();
    let end = args
        .end
        .map_or_else(String::new, |end| format!(" to {} pt", fixed6_trimmed(end)));
    let same = if changed.is_empty() { ": no change" } else { "" };
    let mut done = Done::new(format!("fit_rows on {}{end}{same}", list(tables)));
    done.changed = changed;
    let data = edited.out.get("data").cloned().unwrap_or_default();
    let news = News::default().of(&data, &["tables", "heights", "past", "text", "note"]);
    done.news = Some(news.into());
    done.data = Some(data.into());
    if args.action == EditTableAction::SetHeights {
        let read = "set_heights with end and without sizes read as fit_rows: the rows share the room down to end";
        done.warnings.push(read.into());
    }
    Ok(done)
}

/// The edit: the tables' rows, and their text where it has to be smaller.
struct FitEnd<'a> {
    args: &'a EditTable,
    tables: &'a [String],
    /// The least size of a table's text, points.
    least: f64,
    measuring: Measuring<'a>,
    /// The call made again: a refusal's way out.
    retry: TryCall,
}

/// One table of the call, as a prepare finds it.
struct Side {
    found: Found,
    address: String,
    /// Its top on the slide, EMU, and how many of the slide's EMU one of its own is (its group's scale).
    top: f64,
    scale: f64,
    /// Its rows' stored heights and its frame's, EMU of its own.
    stored: Vec<i64>,
    frame_h: i64,
    header: bool,
}

/// What the call asks of its tables, which are alike.
struct Asked {
    names: Vec<String>,
    top: f64,
    scale: f64,
    /// Each row's least height, EMU of the tables' own, 0 for its text's; `None`: it shares the room.
    rows: Vec<Option<i64>>,
    /// The room down to the end; `None` without one.
    room: Option<i64>,
}

impl DeckEdit for FitEnd<'_> {
    /// It reads its tables' frames, and what their text inherits from.
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let sides = self.tables.iter().map(|table| self.side(working, table));
        let sides: Vec<Side> = sides.collect::<Result<_, _>>()?;
        let asked = self.asked(&sides)?;
        let deck = working.deck().clone();
        self.laid(&deck, &sides, |tables| -> Result<Value, ToolError> {
            let found = fit(tables, &asked.rows, asked.room, self.least);
            let smallest = || needs(found.smaller.iter().flatten().map(|(_, table)| table));
            let every = vec![None; asked.rows.len()];
            if found.past > 0 && self.named() && share(&smallest(), &every, asked.room.unwrap_or(0)).is_ok() {
                let mut retry = self.retry.clone();
                retry.arguments.shift_remove("rows");
                let message = "the other rows leave the rows named too little room; without rows all of them share it";
                return Err(refused("rows", message, WayOut::call(retry)));
            }
            let mut changed = Vec::new();
            for ((side, was), now) in sides.iter().zip(tables).zip(&found.smaller) {
                let text = now.as_ref().map(|(_, now)| (was, now));
                if self.write(working, side, &found.heights, text)? {
                    changed.push(side.address.as_str());
                }
            }
            Ok(json!({"changed": changed, "data": answer(&asked, tables, &found)}))
        })?
    }
}

impl FitEnd<'_> {
    /// Whether the call names rows.
    fn named(&self) -> bool {
        self.args.rows.as_ref().is_some_and(|rows| !rows.is_empty())
    }

    /// The table `target` as the edit finds it.
    ///
    /// # Errors
    /// As [`found_table`]; on a layout or master; not drawn, or turned, so that no y is its last row's end.
    fn side(&self, working: &mut Working, target: &str) -> Result<Side, ToolError> {
        let found = found_table(working.deck(), target)?;
        if !matches!(found.sheet, Sheet::Slide(_)) {
            return Err(waiting_form(
                "ppt_edit_table",
                "fit_rows on a layout's or master's table",
            ));
        }
        working.reads_design(&found.part);
        let frame = table_in(working, &found.part, &found.local)?;
        let table = table_of(&frame).ok_or_else(|| ToolError::internal("the frame holds no table", WHERE))?;
        let address = text_address(&found, None);
        let deck = working.deck();
        let placement = place_of(deck, &address).and_then(|(_, path)| {
            let sheet = SheetContext::new(deck, self.measuring.office, &found.part).ok()??;
            sheet.placement(&path)
        });
        let placement = placement.ok_or_else(|| not_drawn(&address))?;
        if placement.turned() {
            let doc = self.retry.arguments.get("doc").cloned().unwrap_or_default();
            let level = json!({"doc": doc, "items": [{"targets": [address], "rotation": 0}]});
            let level = TryCall {
                tool: "ppt_set_shape".into(),
                arguments: level.as_object().cloned().unwrap_or_default(),
                fill: Vec::new(),
            };
            let message = format!("{address} is turned, or a group it is in: its last row ends at no one y");
            return Err(refused("target", message, WayOut::call(level)));
        }
        // from its top a million of its EMU down
        let down = placement.rect_on_slide((0.0, 0.0, 0.0, 1e6), (1.0, 1.0));
        let (_, top, _, below) = down.ok_or_else(|| not_drawn(&address))?;
        let stored = model::row_heights(table);
        Ok(Side {
            top,
            scale: (below - top) / 1e6,
            frame_h: frame_height(&frame),
            header: model::flags(table).on("first_row") && stored.len() > 1,
            stored,
            found,
            address,
        })
    }

    /// What the call asks of its tables `sides`.
    ///
    /// # Errors
    /// Tables that cannot have the same rows; a row they do not have; an `end` not below their top.
    fn asked(&self, sides: &[Side]) -> Result<Asked, ToolError> {
        let first = sides.first().ok_or_else(|| ToolError::internal("no table", WHERE))?;
        let end = self.args.end.map(|end| end * EMU_PER_POINT);
        // (a tenth of a point nobody sees)
        let elsewhere = |side: &Side| (side.top - first.top).abs() > 1270.0 || side.scale != first.scale;
        let each = |of: &dyn Fn(&Side) -> String| list(&sides.iter().map(of).collect::<Vec<_>>());
        let apart = if sides.iter().any(|side| side.stored.len() != first.stored.len()) {
            Some(format!("have {} rows", each(&|side| side.stored.len().to_string())))
        } else if end.is_some() && sides.iter().any(elsewhere) {
            Some(format!("start at y {}", each(&|side| fixed6_trimmed(tenth(side.top)))))
        } else {
            None
        };
        if let Some(apart) = apart {
            let message = format!("the tables {apart}, so their rows cannot be the same: one call for each table");
            return Err(refused("targets", message, one_of(self.retry.clone(), &first.address)));
        }
        let top = tenth(first.top);
        if let Some(end) = end.filter(|end| *end <= first.top) {
            let message = format!(
                "end {} is not below the table's top, {}: end is the y on the slide where its last row ends",
                fixed6_trimmed(tenth(end)),
                fixed6_trimmed(top)
            );
            return Err(refused("end", message, WayOut::one(json!({"top": top}))));
        }
        let named = named_rows(self.args, first.stored.len())?;
        let header = named.is_none() && sides.iter().any(|side| side.header);
        let least = |row: usize| match &named {
            // a row not named keeps what it has: the taller of tables side by side
            Some(named) if !named.contains(&row) => sides.iter().filter_map(|side| side.stored.get(row)).max().copied(),
            _ => (header && row == 0).then_some(0),
        };
        Ok(Asked {
            names: sides.iter().map(|side| side.address.clone()).collect(),
            top: first.top,
            scale: first.scale,
            rows: (0..first.stored.len()).map(least).collect(),
            room: end.map(|end| ((end - first.top) / first.scale) as i64),
        })
    }

    /// What `work` makes of the tables `sides`, each laid out with every cell, and nothing else of their
    /// slides.
    fn laid<T>(&self, deck: &Deck, sides: &[Side], work: impl FnOnce(&[OneTable<'_>]) -> T) -> Result<T, ToolError> {
        let every = |table: &Table| {
            let rows = table.rows.iter().enumerate();
            let cells = rows.flat_map(|(r, row)| (0..row.cells.len()).map(move |c| (r, c)));
            OnlyCells {
                cells: cells.collect(),
                rows: Vec::new(),
            }
        };
        let fonts = self.measuring.measure(deck);
        let resolved = sides.iter().map(|side| {
            let (entry, path) = place_of(deck, &side.address)?;
            let slide = resolve_table(deck, self.measuring.office, entry, &path, every).ok()??;
            Some((self.measuring.fitting(deck, entry, &fonts), slide, path))
        });
        let resolved: Vec<_> = resolved.collect();
        let tables = resolved.iter().zip(sides).map(|(resolved, side)| {
            let table = resolved.as_ref();
            let table = table.and_then(|(fitting, slide, path)| fit_table(fitting, slide, path));
            table.ok_or_else(|| not_drawn(&side.address))
        });
        Ok(work(&tables.collect::<Result<Vec<_>, _>>()?))
    }

    /// `heights` written in the table `side`, and its `text` where that is made another (from, to): whether
    /// that changed it. A row of one table that `rows` does not name keeps its stored height.
    fn write(
        &self,
        working: &mut Working,
        side: &Side,
        heights: &[i64],
        text: Option<(&OneTable<'_>, &OneTable<'_>)>,
    ) -> Result<bool, ToolError> {
        let named = named_rows(self.args, heights.len())?.filter(|_| self.tables.len() == 1);
        let rows = heights.iter().copied().enumerate();
        let rows: Vec<(usize, i64)> = rows
            .filter(|(row, _)| named.as_ref().is_none_or(|named| named.contains(row)))
            .collect();
        let total: i64 = heights.iter().sum();
        let text = text.filter(|(was, now)| was.table != now.table);
        let as_stored = rows.iter().all(|(row, height)| side.stored.get(*row) == Some(height));
        if as_stored && text.is_none() && side.frame_h == total {
            return Ok(false);
        }
        change_shape(working, &side.found.part, &side.found.local, |shape, _| {
            with_table(shape, |table| {
                if let Some((was, now)) = text {
                    model::resize_texts(table, &was.table, &now.table);
                }
                model::set_row_heights(table, &rows);
            });
            set_frame_extent(shape, None, Some(total));
            Some(())
        })?;
        Ok(true)
    }
}

/// The refusal of a table that is hidden, or without a frame.
fn not_drawn(address: &str) -> ToolError {
    let message = format!("{address} is not drawn on its slide (hidden, or without a frame)");
    refused("target", message, WayOut::one(Value::from("ppt_read_slides")))
}
