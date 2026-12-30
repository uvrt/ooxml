//! Owns: `ppt_edit_table`'s `fit_columns` (decision table-columns-2026-12-30): each column, or each of
//! `columns`, as wide as its widest text with its insets and its icons, `rest` as wide as what is left of the
//! width they had together, and where that is too little which gives ([`share`]). A column that asks for
//! nothing that can be told, one without text or with turned text, stays as wide as it is. The reply is the
//! widths, which columns' texts take more than one line, and by how much the table got wider.
//!
//! Must not: measure a text (`ooxml_slides_layout::fit`), move an icon (`crate::shapes::bonded`), or fit a
//! row: `fit_rows` does, after it.

mod icons;
mod share;

use super::edit_table::{forms, found_table, named};
use super::fit_end::{ignored, refused, tenth};
use super::from::again;
use super::{set_frame_extent, table_in, with_table};
use crate::args::{EditTable, EditTableAction};
use crate::call::DeckCall;
use crate::checks::{measured_table, Measuring};
use crate::edit::{DeckEdit, Working};
use crate::shapes::change_shape;
use crate::text::{text_address, waiting_form};
use icons::{icons, Icons, Kept};
use ooxml_drawingml::drawable::TextBody;
use ooxml_slides::table::{self as model, table_of};
use ooxml_slides::Sheet;
use ooxml_slides_layout::checks::WRAP_MARGIN;
use ooxml_slides_layout::fit::{Across, OneTable, Widths};
use ooxml_slides_layout::OnlyCells;
use ooxml_tools::news::News;
use ooxml_tools::{Done, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{json, Map, Value};
use share::{share, Column, Over, TENTH};

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides:fit_columns";

/// Whether the call is this module's: `fit_columns`, and `set_widths` that names a `rest` and gives no sizes.
pub(super) fn is_for(args: &EditTable) -> bool {
    let no_sizes = || args.sizes.as_ref().is_none_or(Vec::is_empty);
    match args.action {
        EditTableAction::FitColumns => true,
        EditTableAction::SetWidths => args.rest.is_some() && no_sizes(),
        _ => false,
    }
}

/// `ppt_edit_table`, for a call that [`is_for`] says is this module's; `tables`: the one it names.
pub(super) fn fit_columns(args: &EditTable, tables: &[String], call: &DeckCall<'_>) -> ToolResult {
    let table = tables.first().map_or("", String::as_str);
    fitted(args, table, call).map_or_else(ToolResult::failed, ToolResult::done)
}

fn fitted(args: &EditTable, table: &str, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    found_table(call.deck, table)?;
    forms(args, call)?;
    let edit = FitColumns {
        args,
        table,
        measuring: call.measuring(),
        retry: again(call),
    };
    let edited = call.editor()?.run(&edit)?;
    let changed = edited.out.get("changed").cloned().unwrap_or_default();
    let changed: Vec<String> = serde_json::from_value(changed).unwrap_or_default();
    let same = if changed.is_empty() { ": no change" } else { "" };
    let mut done = Done::new(format!("fit_columns on {table}{same}"));
    done.changed = changed;
    let data = edited.out.get("data").cloned().unwrap_or_default();
    done.news = Some(News::default().of(&data, &["widths", "wraps", "past", "note"]).into());
    done.data = Some(data.into());
    if args.action == EditTableAction::SetWidths {
        let read = "set_widths with rest and without sizes read as fit_columns: each column as wide as its text";
        done.warnings.push(read.into());
    }
    done.warnings.extend(ignored(args));
    Ok(done)
}

/// The edit: the table's columns, and its frame as wide as they are.
struct FitColumns<'a> {
    args: &'a EditTable,
    table: &'a str,
    measuring: Measuring<'a>,
    /// The call made again: a refusal's way out.
    retry: TryCall,
}

/// The columns a call fits, and which of them takes the rest, by its place among them.
type Chosen = (Vec<usize>, Option<usize>);

impl DeckEdit for FitColumns<'_> {
    /// It reads its table's frame, the icons tied to its cells, and what its text inherits from.
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let found = found_table(working.deck(), self.table)?;
        if !matches!(found.sheet, Sheet::Slide(_)) {
            return Err(waiting_form(
                "ppt_edit_table",
                "fit_columns on a layout's or master's table",
            ));
        }
        working.reads_design(&found.part);
        working.reads_tied(&found.part);
        let frame = table_in(working, &found.part, &found.local)?;
        let table = table_of(&frame).ok_or_else(|| ToolError::internal("the frame holds no table", WHERE))?;
        let (was, address) = (model::column_widths(table), text_address(&found, None));
        let chosen = self.chosen(was.len())?;
        let header = model::flags(table).on("first_row") && model::rows(table).count() > 1;
        let deck = working.deck().clone();
        let icons = icons(&deck, &found, self.measuring);
        let fitted = measured_table(&deck, &address, OnlyCells::all, self.measuring, |laid| {
            Some(fit((laid, &icons), (&was, header), &chosen))
        });
        let (now, data) = fitted.ok_or_else(|| {
            let message = format!("{address} is not drawn on its slide (hidden, or without a frame)");
            refused("target", message, WayOut::one(Value::from("ppt_read_slides")))
        })?;
        if now == was {
            return Ok(json!({"changed": [], "data": data}));
        }
        change_shape(working, &found.part, &found.local, |shape, _| {
            with_table(shape, |table| {
                for (column, width) in now.iter().enumerate() {
                    model::set_column_width(table, column, *width);
                }
            });
            set_frame_extent(shape, Some(now.iter().sum()), None);
            Some(())
        })?;
        Ok(json!({"changed": [address], "data": data}))
    }
}

impl FitColumns<'_> {
    /// Which of the table's `count` columns the call fits.
    ///
    /// # Errors
    /// A column the table does not have; a `rest` that is not one of `columns`.
    fn chosen(&self, count: usize) -> Result<Chosen, ToolError> {
        let given = named(self.args.columns.as_deref(), count, "column")?;
        let rest = self.args.rest.as_ref().map(std::slice::from_ref);
        let rest = named(rest, count, "column").map_err(|error| error.at("rest"))?;
        let rest = rest.and_then(|rest| rest.first().copied());
        let mut columns = given.unwrap_or_else(|| (0..count).collect());
        columns.sort_unstable();
        columns.dedup();
        let place = rest.map(|rest| columns.binary_search(&rest));
        if let (Some(rest), Some(Err(at))) = (rest, place) {
            let mut retry = self.retry.clone();
            columns.insert(at, rest);
            retry.arguments.insert("columns".into(), json!(columns));
            let message = format!("rest {rest} is not in columns: it is one of the columns fitted");
            return Err(refused("rest", message, WayOut::call(retry)));
        }
        Ok((columns, place.and_then(Result::ok)))
    }
}

/// `width`, EMU, with what PowerPoint may want beyond it, in whole tenths of a point.
fn spared(width: f64) -> i64 {
    // (a width that is a tenth but for the last bit of a sum is that tenth)
    ((width + WRAP_MARGIN as f64) / TENTH as f64 - 1e-6).ceil() as i64 * TENTH
}

/// The widths of the columns of `laid`, which `were` so wide, once those `chosen` are fitted, and what the
/// call answers; `header`: whether its first row is one.
fn fit(
    (laid, icons): (&OneTable<'_>, &Icons),
    (were, header): (&[i64], bool),
    (chosen, rest): &Chosen,
) -> (Vec<i64>, Map<String, Value>) {
    let width = |column: &usize| were.get(*column).copied().unwrap_or(0);
    // what each column's texts need as they are, and the widths made of it
    let mut needs: Vec<(Option<f64>, Column)> = vec![(None, Column::held(0)); were.len()];
    let mut turned = vec![false; were.len()];
    let mut over = Vec::new();
    for (row, cells) in laid.table.rows.iter().enumerate() {
        for (column, cell) in cells.cells.iter().enumerate() {
            let Some(across) = laid.across((row, column)) else {
                continue;
            };
            let kept = icons.get(&(row, column)).copied().unwrap_or_default();
            let kept = kept.over(laid.scale_across());
            let Some(need) = kept.with(across, cell.text.as_ref()) else {
                if let (Across::Turned, Some(turned)) = (across, turned.get_mut(column)) {
                    *turned = true;
                }
                continue;
            };
            if cell.grid_span > 1 {
                let last = column + usize::try_from(cell.grid_span).unwrap_or(1);
                over.push((column..last.min(were.len()), need));
            } else if let Some((whole, widths)) = needs.get_mut(column) {
                *whole = Some(whole.unwrap_or(0.0).max(need.whole));
                let body = if header && row == 0 { need.word } else { need.whole };
                widths.whole = widths.whole.max(spared(need.whole));
                widths.body = widths.body.max(spared(body));
                widths.word = widths.word.max(spared(need.word));
                widths.least = widths.least.max(spared(need.least));
            }
        }
    }
    let columns = chosen
        .iter()
        .map(|column| match (needs.get(*column), turned.get(*column)) {
            (Some((Some(_), widths)), Some(false)) => *widths,
            _ => Column::held(width(column)),
        });
    // of a merged cell the columns that stay have their part
    let over = over.into_iter().map(|(columns, need)| {
        let stay: i64 = columns.clone().filter(|c| !chosen.contains(c)).map(|c| width(&c)).sum();
        Over {
            columns: columns.filter_map(|c| chosen.binary_search(&c).ok()).collect(),
            word: spared(need.word) - stay,
            least: spared(need.least) - stay,
        }
    });
    let shared = share(
        columns.collect(),
        &over.collect::<Vec<_>>(),
        *rest,
        chosen.iter().map(width).sum(),
    );
    let mut now = were.to_vec();
    for (column, width) in chosen.iter().zip(&shared.widths) {
        if let Some(now) = now.get_mut(*column) {
            *now = *width;
        }
    }
    let wraps = |column: &usize| {
        let whole = needs.get(*column).and_then(|(whole, _)| *whole);
        whole.is_some_and(|whole| now.get(*column).is_some_and(|now| (*now as f64) < whole.floor()))
    };
    let wraps: Vec<usize> = (0..now.len()).filter(wraps).collect();
    let mut data = Map::new();
    data.insert("widths".into(), now.iter().map(|width| tenth(*width as f64)).collect());
    if !wraps.is_empty() {
        data.insert("wraps".into(), json!(wraps));
    }
    if shared.past > 0 {
        data.insert("past".into(), Value::from(tenth(shared.past as f64)));
        let note = "the table got wider by past, or a word would be cut: smaller text (ppt_format_text) or fewer \
                    columns fit the width it had";
        data.insert("note".into(), Value::from(note));
    }
    (now, data)
}

impl Kept {
    /// It in the EMU of a table of which one is `scale` of the slide's.
    fn over(self, scale: f64) -> Kept {
        Kept {
            widest: self.widest / scale,
            left: self.left / scale,
            right: self.right / scale,
        }
    }

    /// What a cell that asks for `across` needs with its icons beside its `text`; `None` where that says
    /// nothing.
    fn with(self, across: Across, text: Option<&TextBody>) -> Option<Widths> {
        let insets = text.map_or((INSET, INSET), |text| {
            (text.properties.margin_left, text.properties.margin_right)
        });
        let icon = (self.widest > 0.0).then_some(self.widest + insets.0 + insets.1);
        let beside = (self.left - insets.0).max(0.0) + (self.right - insets.1).max(0.0);
        let wide = |width: f64| (width + beside).max(icon.unwrap_or(0.0));
        match across {
            Across::Turned => None,
            Across::Empty => icon.map(|icon| Widths {
                whole: icon,
                word: icon,
                least: icon,
            }),
            Across::Text(widths) => Some(Widths {
                whole: wide(widths.whole),
                word: wide(widths.word),
                least: wide(widths.least),
            }),
        }
    }
}

/// A cell's left and right inset where it says none, EMU.
const INSET: f64 = 91_440.0;
