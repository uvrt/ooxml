//! Owns: `ppt_read_slides`' `room` ([`room`]): about how much text a shape, a table's cell or its
//! column holds before any is written, its place filled with the words there now, or a sentence
//! in its language, and laid out (`ooxml_slides_layout::room`). An estimate: other words run
//! otherwise, which the `room` a changing call tells of the text it wrote does not have.
//!
//! Must not: change the deck, or lay out.

use crate::args::{ReadSlides, ReadSlidesDetail};
use crate::call::DeckCall;
use crate::checks::measured_shape;
use crate::checks::room::room_into;
use crate::text::{cells, resolve_shape_of, shape_options, text_address, Found};
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::drawable::TextBody;
use ooxml_slides::Sheet;
use ooxml_slides_layout::checks::fit_facts;
use ooxml_slides_layout::fit::{fit_shape_with, fit_table, OneTable};
use ooxml_slides_layout::room::{filled, filler, Filler};
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};
use std::cell::Cell;

/// The most targets one call answers.
const TARGETS: usize = 40;
/// The most entries for a column's rows; `more` counts the rows of the rest.
const ROWS: usize = 40;
/// What the numbers are.
const NOTE: &str =
    "estimates: the place filled with the words `from` names and laid out; other words can take a line more. \
                    A table's rows: what keeps each as tall as it is drawn now";

/// What a target names.
#[derive(Clone, Copy)]
enum Place {
    Shape,
    Cell(usize, usize),
    Column(usize),
}

/// The warnings for `targets` or `size` given with a detail that does not take them.
pub(super) fn ignored(args: &ReadSlides) -> Vec<String> {
    let (room, write) = (
        args.detail == ReadSlidesDetail::Room,
        args.detail == ReadSlidesDetail::Write,
    );
    let targets = args.targets.is_some() && !room && !write;
    let targets = targets.then_some("targets ignored: only details room and write take them");
    let size = (args.size.is_some() && !room).then_some("size ignored: only detail room takes it");
    targets.into_iter().chain(size).map(str::to_owned).collect()
}

/// `room`: each target's.
///
/// # Errors
/// No targets, or more than [`TARGETS`]; a target that names no shape, cell or column of a slide's.
pub(super) fn room(args: &ReadSlides, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let targets = args.targets.as_deref().unwrap_or_default();
    if targets.is_empty() || targets.len() > TARGETS {
        let options = call
            .deck
            .slides()
            .first()
            .map(|slide| shape_options(call.deck, &slide.part, &slide.id.to_string()));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("detail room needs 1 to {TARGETS} targets: shapes (256.5), cells (256.7/cell1,1) or columns (256.7/col2)"),
            options
                .and_then(WayOut::names)
                .unwrap_or_else(|| WayOut::one(Value::from("256.5"))),
        )
        .at("targets"));
    }
    let mut told = Vec::with_capacity(targets.len());
    for (i, target) in targets.iter().enumerate() {
        let (found, place) =
            named(call, target, &format!("targets[{i}]")).map_err(|e| e.at(format!("targets[{i}]")))?;
        let mut entry = Map::new();
        entry.insert("target".into(), Value::from(target.as_str()));
        match measured(call, &found, place, args.size) {
            Some(said) => entry.extend(said),
            None => drop(entry.insert("no_room".into(), Value::from("it holds no text"))),
        }
        told.push(Value::Object(entry));
    }
    let mut done = Done::new(format!("About how much text fits {} target(s)", targets.len()));
    done.data = Some(json!({"targets": told, "note": NOTE}).into());
    if args.slides.is_some() || args.cursor.is_some() {
        done.warnings
            .push("slides and cursor ignored: detail room reads its targets".to_owned());
    }
    Ok(done)
}

/// The shape and the place in it `target` names.
fn named(call: &DeckCall<'_>, target: &str, field: &str) -> Result<(Found, Place), ToolError> {
    let (head, step) = target.split_once('/').map_or((target, None), |(h, s)| (h, Some(s)));
    let found = resolve_shape_of(call.deck, head, target, field)?;
    let address = text_address(&found, None);
    let refused = |message: String, options: Vec<String>| {
        let way_out = WayOut::names(options).unwrap_or_else(|| WayOut::one(Value::from(address.as_str())));
        ToolError::refusal(
            Refusal::InvalidArguments,
            format!("{}: {message}", repr_str(target)),
            way_out,
        )
    };
    if !matches!(found.sheet, Sheet::Slide(_)) {
        let slides = call
            .deck
            .slides()
            .iter()
            .take(50)
            .map(|s| format!("s:{}", s.id))
            .collect();
        return Err(refused(
            "room is of a slide's shapes, not a layout's or master's".into(),
            slides,
        ));
    }
    let shape = found.element(call.deck);
    let table = shape.as_deref().and_then(cells::table_of);
    let place = match (step, table) {
        (None, None) => Place::Shape,
        (Some(step), Some(table)) => {
            let column = step.strip_prefix("col").and_then(|c| c.parse().ok());
            match (cells::cell_step(step), column) {
                (Some(cell), _) => {
                    found.cell(call.deck, target, cell, field)?;
                    Place::Cell(cell.0, cell.1)
                }
                (None, Some(column)) if column < cells::columns(table) => Place::Column(column),
                _ => {
                    return Err(refused(
                        steps_of(&address),
                        vec![format!("{address}/col0"), format!("{address}/cell0,0")],
                    ))
                }
            }
        }
        (None, Some(_)) => {
            return Err(refused(
                steps_of(&address),
                vec![format!("{address}/col0"), format!("{address}/cell0,0")],
            ))
        }
        (Some(_), None) => return Err(refused("name the shape alone".into(), Vec::new())),
    };
    Ok((found, place))
}

fn steps_of(table: &str) -> String {
    format!("of a table, name a column ({table}/col0) or a cell ({table}/cell0,0) it has")
}

fn from(filler: Filler) -> Value {
    Value::from(match filler {
        Filler::Text => "the text there now".to_owned(),
        Filler::Sample(language) => format!("a sample sentence ({language})"),
    })
}

/// What `place` of `found` holds, its text `size` points where stated; `None` where it holds
/// none (a picture, a cell a merged one covers).
fn measured(call: &DeckCall<'_>, found: &Found, place: Place, size: Option<f64>) -> Option<Map<String, Value>> {
    let address = text_address(found, None);
    measured_shape(
        call.deck,
        &address,
        call.measuring(),
        |fitting, slide, _, path| match place {
            Place::Shape => {
                let said = Cell::new(None);
                let fit = fit_shape_with(fitting, slide, path, &|body: TextBody, area| {
                    let (words, from) = filler(&[&body], call.language);
                    said.set(Some(from));
                    filled(&body, &words, size, area)
                })?;
                let mut out = Map::new();
                if fit.layout.body.properties.wrap == "none" {
                    out.insert("no_room".into(), Value::from("its lines do not wrap"));
                    return Some(out);
                }
                let facts = fit_facts(&fit, fitting.measure);
                match &facts.room {
                    Some(room) => room_into(room, false, &mut out),
                    None => drop(out.insert("no_room".into(), Value::from("more than one call lays out"))),
                }
                out.insert("per_line".into(), Value::from(fit.per_line()));
                out.insert("from".into(), from(said.get()?));
                Some(out)
            }
            Place::Cell(row, column) => {
                let table = fit_table(fitting, slide, path)?;
                let (words, said) = filler(&[table.text((row, column))?], call.language);
                let (mut out, per_line) = cell(&table, (row, column), &words, size)?;
                out.insert("per_line".into(), Value::from(per_line));
                out.insert("from".into(), from(said));
                Some(out)
            }
            Place::Column(column) => {
                let table = fit_table(fitting, slide, path)?;
                let bodies: Vec<&TextBody> = (0..table.stated().len())
                    .filter_map(|r| table.text((r, column)))
                    .collect();
                let (words, said) = filler(&bodies, call.language);
                let (rows, per_line) = rows(&table, column, &words, size);
                let mut out = Map::new();
                out.insert("per_line".into(), Value::from(per_line?));
                out.insert("rows".into(), Value::from(rows));
                out.insert("from".into(), from(said));
                Some(out)
            }
        },
    )
}

/// What keeps the rows of the cell `at` as tall as they are drawn, and how many characters a
/// line holds.
fn cell(
    table: &OneTable<'_>,
    at: (usize, usize),
    words: &str,
    size: Option<f64>,
) -> Option<(Map<String, Value>, usize)> {
    let height: f64 = table.fit.row_heights.get(table.rows_of(at))?.iter().sum();
    let text = filled(table.text(at)?, words, size, (table.width_of(at), height));
    let (room, per_line) = table.room(at, &text, height);
    let mut out = Map::new();
    room_into(&room, false, &mut out);
    Some((out, per_line))
}

/// Each row of `column`, those after one another that hold the same as one entry (`to`), and how
/// many characters a line holds: of the first row below the header, where there is one.
fn rows(table: &OneTable<'_>, column: usize, words: &str, size: Option<f64>) -> (Vec<Value>, Option<usize>) {
    let mut out: Vec<(usize, usize, Map<String, Value>)> = Vec::new();
    let mut lines = Vec::new();
    for row in 0..table.stated().len() {
        let Some((said, per_line)) = cell(table, (row, column), words, size) else {
            continue;
        };
        lines.push(per_line);
        match out.last_mut() {
            Some((_, to, last)) if *last == said => *to = row,
            _ => out.push((row, row, said)),
        }
    }
    let more: usize = out.iter().skip(ROWS).map(|(from, to, _)| to - from + 1).sum();
    let entry = |(from, to, said): &(usize, usize, Map<String, Value>)| {
        let mut entry = Map::new();
        entry.insert("row".into(), Value::from(*from));
        if to > from {
            entry.insert("to".into(), Value::from(*to));
        }
        entry.extend(said.clone());
        Value::Object(entry)
    };
    let mut listed: Vec<Value> = out.iter().take(ROWS).map(entry).collect();
    if more > 0 {
        listed.push(json!({ "more": more }));
    }
    (listed, lines.get(1).or(lines.first()).copied())
}
