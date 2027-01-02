//! Owns: values styled by a scale on a deck (pptx-agent 0.1's `tools/scales.py`): the values
//! a scale's targets hold ([`scale_values`], the deck format's `scale_values`) and
//! `style_by_value`'s writer ([`style_by_value`]).
//!
//! **Targets**: a shape (`256.5`, its text the value); a table cell (`256.7/cell1,2`); a
//! table's column (`256.7/col1`, from 0: its body cells, the first row left out where the
//! table's Header Row is on, a cell hidden by a merge left out); a chart, point by point
//! (`256.5`), or one series of it (`256.5/series0`, from 0); the values written by
//! reference (`{{d:scores/*/score}}`: each value a text tool wrote from a matching reference
//! and still where it was written, and each label written for one). Where such a value is only
//! part of its shape's or cell's text (a tile's name and its score), its own text is the
//! value; a scale of labels skips it, as its label would replace the whole text, and any scale
//! skips a text its targets name two values of. A slide's footer, date
//! and number, a shape of another kind and a shape or cell without text are values skipped,
//! with why.
//!
//! **The step a value has now**: the step whose fill the shape or cell has (explicit, solid,
//! `RRGGBB`); exact where every run with text has the step's text colour too.
//!
//! **Writing**: a deck has no character styles, so each value's shape or cell gets its step's
//! fill and every run its text colour, set directly; a scale of labels writes the step's label
//! as the text (each surviving character keeping its formatting) and keeps it on the shape (or
//! the table's frame) with the value it stands for and its reference. Each shape and table
//! coloured keeps the scale ([`ooxml_slides::kept_scales`]), by which `check` tells its colours from
//! a fill by hand. A chart's point gets its
//! step's fill alone; a scale of labels skips it.
//!
//! Departure: a cell of a shape that is no table (`256.2/cell0,0`) is skipped as not a table,
//! where 0.1 failed with an internal error.
//!
//! Must not: choose a value's step (the host does, `ooxml_session::scales`).

use crate::call::DeckCall;
use crate::charts::{colour_points, scale_chart};
use crate::check::number_texts::scope_slides;
use crate::edit::{DeckEdit, Working};
use crate::read::sheet::Sheet;
use crate::slide_refs::cell_of;
use crate::text::cells::{cell_step, columns, table_of};
use crate::text::facts::{text_in, Spot};
use crate::text::spec::deck_colour;
use crate::text::steps::{scope, Holder};
use crate::text::{resolve, shape_options, write_cell_text, write_text, Found};
use ooxml_base::pystr::py_space;
use ooxml_base::Cancel;
use ooxml_drawingml::read::colour::colour;
use ooxml_drawingml::shape_props::{set_fill, Fill};
use ooxml_drawingml::text_format::{cell_body, format_run, paragraph_places, run_places, shape_body, RunFormat};
use ooxml_provenance::facts::{facts_found, labels_found};
use ooxml_slides::kept_scales::with_scale;
use ooxml_slides::provenance::tags::{value, FACTS_TAG};
use ooxml_slides::provenance::{facts_record, facts_written, listed, Cell};
use ooxml_slides::Deck;
use ooxml_tools::scales::{
    column_target, reference_matches, reference_target, series_target, ScaleValue, StyleWrite, Styled,
    NOTHING_TO_CHANGE,
};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, WayOut};
use ooxml_tools_chart::{coloured_series, scale_points, Colour};
use ooxml_tools_shared::StyleByValue;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, local, text as text_of};
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// Where internal errors say they came from.
const WHERE: &str = "tools-slides:scales";
/// A slide's furniture: its footers, dates and slide numbers are no values.
const FURNITURE: [&str; 3] = ["ftr", "dt", "sldNum"];
/// What the writer says it made.
const STYLES: &str = "none: a deck has no character styles; fill and text colour set directly";

/// A scale's steps' colours as a read needs them: each `(fill, text)`, `RRGGBB`.
pub type StepColours = [(String, String)];

/// A value read, and the slide it is on (the sheet, for a layout's shape); the reference of
/// one that is only part of its text.
struct Read {
    value: ScaleValue,
    sheet: Option<String>,
    part: Option<String>,
}

fn skipped(target: &str, given: Option<&str>, why: String) -> Read {
    Read {
        value: ScaleValue {
            target: target.to_owned(),
            given: given.map(str::to_owned),
            exact: true,
            skip: Some(why),
            ..ScaleValue::default()
        },
        sheet: None,
        part: None,
    }
}

fn invalid(message: String) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from("describe")))
}

/// The values `targets` hold in `deck`, each with the step of `steps` it is filled as now, on
/// the slides `scope` names (`check`'s `slides`; every slide without).
///
/// # Errors
/// `pages` or `range` (a document's) refused, or a slide the deck does not have.
pub fn scale_values(
    deck: &Deck,
    targets: &[String],
    steps: &StepColours,
    scope: &Map<String, Value>,
    labels: bool,
) -> Result<Vec<ScaleValue>, ToolError> {
    let wanted: Option<BTreeSet<String>> = match scope.get("slides").filter(|v| !v.is_null()) {
        Some(_) => Some(
            scope_slides(deck, scope)?
                .into_iter()
                .filter_map(|n| deck.slides().get(n - 1).map(|s| s.id.to_string()))
                .collect(),
        ),
        None => {
            scope_slides(deck, scope)?;
            None
        }
    };
    let mut out = Vec::new();
    let mut parts: Vec<Part> = Vec::new();
    for target in targets {
        let found = read_target(deck, steps, target, labels)
            .unwrap_or_else(|error| vec![skipped(target, None, error.message().to_owned())]);
        for read in found {
            let elsewhere = wanted
                .as_ref()
                .is_some_and(|w| read.value.skip.is_none() && !read.sheet.as_ref().is_some_and(|s| w.contains(s)));
            if !elsewhere {
                parts.extend(read.part.map(|source| Part { at: out.len(), source }));
                out.push(read.value);
            }
        }
    }
    settle_parts(&mut out, &parts, labels);
    Ok(out)
}

/// A value that is only part of its shape's or cell's text: its place in the values read, and
/// the reference it was written from.
struct Part {
    at: usize,
    source: String,
}

/// Why no `parts` value is styled where that would be wrong: a scale of `labels` would write
/// the label over the text beside it; two values of one text have no one step.
fn settle_parts(values: &mut [ScaleValue], parts: &[Part], labels: bool) {
    let target = |part: &Part| values.get(part.at).map(|v| v.target.clone());
    let targets: Vec<Option<String>> = parts.iter().map(target).collect();
    for (part, own) in parts.iter().zip(&targets) {
        let mut sources: Vec<&str> = Vec::new();
        for (other, _) in parts.iter().zip(&targets).filter(|(_, t)| *t == own) {
            if !sources.contains(&other.source.as_str()) {
                sources.push(&other.source);
            }
        }
        let Some(value) = values.get_mut(part.at) else {
            continue;
        };
        if sources.len() > 1 {
            value.skip = Some(format!(
                "{} holds {} values the targets name ({}): name one of them, as {{{{d:x/*/column}}}}",
                value.target,
                sources.len(),
                sources.join(", ")
            ));
        } else if labels {
            value.skip = Some(format!(
                "{} holds more than its value: a label would replace all of its text; leave show out",
                value.target
            ));
        }
    }
}

fn read_target(deck: &Deck, steps: &StepColours, target: &str, labels: bool) -> Result<Vec<Read>, ToolError> {
    if let Some((chart, series)) = series_target(target) {
        return read_chart(deck, steps, chart, Some((target, series)), labels);
    }
    if let Some((table, column)) = column_target(target) {
        return read_column(deck, steps, target, table, column);
    }
    if let Some(wanted) = reference_target(target) {
        return read_referenced(deck, steps, target, wanted);
    }
    let (head, rest) = target.split_once('/').unwrap_or((target, ""));
    let found = resolve(deck, head, "target")?;
    let element = found
        .element(deck)
        .ok_or_else(|| ToolError::internal("no shape", WHERE))?;
    if let Some(cell) = cell_step(rest) {
        if table_of(&element).is_none() {
            return Err(invalid(format!("{head} is not a table: a cell is <table>/cell1,2")));
        }
        found.cell(deck, target, cell, "target")?;
        return Ok(vec![read_value(deck, steps, &found, &element, Some(cell), None, None)]);
    }
    if !rest.is_empty() {
        if !rest.starts_with("cell") {
            let holder = Holder {
                address: format!("{}.{}", found.sheet, found.local),
                body: child(&element, "txBody"),
                options: shape_options(deck, &found.part, &found.sheet.to_string()),
            };
            scope(&holder, target, rest, "target")?;
        }
        return Err(invalid(format!(
            "{target} is part of a shape's text: a deck's value is a shape (256.5) or a cell (256.7/cell1,2), filled whole"
        )));
    }
    if crate::charts::is_chart(&element) {
        return read_chart(deck, steps, target, None, labels);
    }
    if table_of(&element).is_some() {
        return Err(invalid(format!(
            "{target} is a table: name its column ({target}/col1) or its cells"
        )));
    }
    Ok(vec![read_value(deck, steps, &found, &element, None, None, None)])
}

/// A chart's points, or those of the one series `only` names (the target as given, its place).
fn read_chart(
    deck: &Deck,
    steps: &StepColours,
    chart: &str,
    only: Option<(&str, usize)>,
    labels: bool,
) -> Result<Vec<Read>, ToolError> {
    let (found, root) = scale_chart(deck, chart)?;
    let address = location(&found, None);
    if labels {
        return Err(invalid(format!(
            "{address} is a chart: its points take a step's colour, not its label; leave show out"
        )));
    }
    let points = scale_points(&root, only.map(|(_, series)| series))
        .map_err(|_| invalid(format!("{address}: its values cannot be read")))?;
    if let (true, Some((_, series))) = (points.is_empty(), only) {
        let message = format!("no series{series} with values: {address} counts its series from 0");
        return Err(ToolError::refusal(
            Refusal::NotFound,
            message,
            WayOut::one(Value::from(address)),
        ));
    }
    let mut place = Map::new();
    place.insert("slide".into(), Value::from(format!("s:{}", found.sheet)));
    let read = |value: ooxml_tools_chart::PointValue| Read {
        value: ScaleValue {
            target: address.clone(),
            given: only.map(|(given, _)| given.to_owned()),
            now: value
                .now
                .and_then(|hex| steps.iter().position(|(fill, _)| *fill == hex)),
            exact: true,
            skip: value.skip,
            place: place.clone(),
            point: Some(value.point),
            ..ScaleValue::default()
        },
        sheet: Some(found.sheet.to_string()),
        part: None,
    };
    Ok(points.into_iter().map(read).collect())
}

fn read_column(
    deck: &Deck,
    steps: &StepColours,
    target: &str,
    table_id: &str,
    column: usize,
) -> Result<Vec<Read>, ToolError> {
    let found = resolve(deck, table_id, "target")?;
    let element = found
        .element(deck)
        .ok_or_else(|| ToolError::internal("no shape", WHERE))?;
    let Some(table) = table_of(&element) else {
        return Err(invalid(format!(
            "{table_id} is not a table: /col names a table's column"
        )));
    };
    let count = columns(table);
    if column >= count {
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!(
                "no col{column}: {table_id} has {count} columns, col0-col{}",
                count.saturating_sub(1)
            ),
            WayOut::one(Value::from(format!("{table_id}/col0"))),
        ));
    }
    let rows: Vec<&Element> = table
        .child_elements()
        .filter(|e| local(e) == "tr")
        .map(|e| &**e)
        .collect();
    let header = child(table, "tblPr")
        .and_then(|p| attr(p, "firstRow"))
        .is_some_and(|v| v == "1" || v == "true");
    let first = usize::from(header && rows.len() > 1);
    let mut out = Vec::new();
    for (row, tr) in rows.iter().enumerate().skip(first) {
        let merged = tr
            .child_elements()
            .filter(|e| local(e) == "tc")
            .nth(column)
            .is_some_and(|tc| {
                ["hMerge", "vMerge"]
                    .iter()
                    .any(|a| attr(tc, a).is_some_and(|v| v == "1" || v == "true"))
            });
        if merged {
            continue; // hidden by a merge
        }
        out.push(read_value(
            deck,
            steps,
            &found,
            &element,
            Some((row, column)),
            Some(target),
            None,
        ));
    }
    Ok(out)
}

/// A shape's kept record of its text facts and labels.
fn record_of(deck: &Deck, found: &Found) -> Option<Map<String, Value>> {
    value(deck.package(), &found.part, &found.local, FACTS_TAG)
        .ok()
        .flatten()
        .and_then(|text| ooxml_provenance::record(&text))
}

/// The shape's facts whose text is still where they say (0.1's `facts_found`), by cell in
/// the order first kept.
fn facts_still(element: &Element, record: Option<&Map<String, Value>>) -> Vec<Value> {
    let facts = listed(record, "facts");
    let mut cells: Vec<Option<Cell>> = Vec::new();
    for fact in &facts {
        if !cells.contains(&cell_of(fact)) {
            cells.push(cell_of(fact));
        }
    }
    let mut out = Vec::new();
    for cell in cells {
        let mine: Vec<Value> = facts.iter().filter(|f| cell_of(f) == cell).cloned().collect();
        if let Some(text) = text_in(element, cell) {
            out.extend(facts_found(&mine, &text));
        }
    }
    out
}

/// The values written by reference in the texts of `element`, the shape or table `found` names, that
/// are still there, each with its text and its cell.
pub(crate) fn values_written(deck: &Deck, found: &Found, element: &Element) -> Vec<(Option<Cell>, String)> {
    let facts = facts_still(element, record_of(deck, found).as_ref());
    let written = facts.iter().filter_map(|fact| {
        let text = fact.get("text")?.as_str()?;
        Some((cell_of(fact), text.trim_matches(py_space).to_owned()))
    });
    written.collect()
}

/// The shape's labels, each its shape's or cell's whole text as it reads now (0.1's
/// `labels_found`).
fn labels_still(element: &Element, record: Option<&Map<String, Value>>) -> Vec<Value> {
    let mut out = Vec::new();
    for label in listed(record, "labels") {
        if let Some(text) = text_in(element, cell_of(&label)) {
            out.extend(labels_found(&[label], &text, true));
        }
    }
    out
}

fn read_referenced(deck: &Deck, steps: &StepColours, target: &str, wanted: &str) -> Result<Vec<Read>, ToolError> {
    let mut out = Vec::new();
    let mut seen: BTreeSet<(String, Option<String>)> = BTreeSet::new();
    for entry in deck.slides() {
        let sheet = Sheet::of(deck, &entry.part).map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
        for shape in sheet.shapes() {
            let Some(local_id) = shape.local.clone() else {
                continue;
            };
            let found = Found {
                part: entry.part.clone(),
                sheet: ooxml_slides::Sheet::Slide(entry.id),
                local: local_id,
            };
            let record = record_of(deck, &found);
            let written = facts_still(shape.element, record.as_ref())
                .into_iter()
                .map(|f| (f, true));
            let labelled = labels_still(shape.element, record.as_ref())
                .into_iter()
                .map(|l| (l, false));
            for (fact, is_written) in written.chain(labelled).collect::<Vec<_>>() {
                let Some(source) = fact.get("source").and_then(Value::as_str) else {
                    continue;
                };
                if !reference_matches(wanted, source) {
                    continue;
                }
                let cell = cell_of(&fact);
                let written = is_written.then_some(source);
                let mut read = read_value(deck, steps, &found, shape.element, cell, Some(target), written);
                // a value beside other text: its own text (one that is all the text is the
                // text itself, each shape or cell once)
                let own = fact
                    .get("text")
                    .and_then(Value::as_str)
                    .map(|t| t.trim_matches(py_space));
                if let Some(own) = own.filter(|own| is_written && read.value.skip.is_none() && *own != read.value.text)
                {
                    read.value.text = own.to_owned();
                    read.part = Some(source.to_owned());
                }
                if seen.insert((location(&found, cell), read.part.clone())) {
                    out.push(read);
                }
            }
        }
    }
    if out.is_empty() {
        return Err(ToolError::refusal(
            Refusal::NotFound,
            format!("{target}: no value written by a reference like it is still in the deck's text"),
            WayOut::one(Value::from("describe")),
        ));
    }
    Ok(out)
}

fn location(found: &Found, cell: Option<Cell>) -> String {
    match cell {
        Some((row, column)) => format!("{}.{}/cell{row},{column}", found.sheet, found.local),
        None => format!("{}.{}", found.sheet, found.local),
    }
}

/// The `a:tc` at `cell` of `table`.
fn cell_element(table: &Element, (row, column): Cell) -> Option<&Element> {
    let tr = table.child_elements().filter(|e| local(e) == "tr").nth(row)?;
    tr.child_elements()
        .filter(|e| local(e) == "tc")
        .nth(column)
        .map(|e| &**e)
}

/// A colour element's `RRGGBB` where it is one (0.1's `rgb` kind).
fn hex_of(parent: Option<&Element>) -> Option<String> {
    match colour(parent)? {
        ooxml_colour::SourceColour::Srgb { hex, .. } => Some(hex.to_uppercase()),
        _ => None,
    }
}

/// What differs where `holder`'s runs with text are not all in step `now`'s text colour
/// (`text colour FFFFFF, inherited`); `None` where they are.
fn colours_differ(holder: &Element, steps: &StepColours, now: usize) -> Option<String> {
    let mut colours: Vec<Option<String>> = Vec::new();
    for paragraph in child(holder, "txBody")
        .map(|b| b.child_elements().filter(|p| local(p) == "p").collect::<Vec<_>>())
        .unwrap_or_default()
    {
        for run in paragraph.child_elements().filter(|r| matches!(local(r), "r" | "fld")) {
            let said = child(run, "t").map(text_of).unwrap_or_default();
            if said.trim_matches(py_space).is_empty() {
                continue;
            }
            let run_colour = child(run, "rPr")
                .and_then(|p| child(p, "solidFill"))
                .and_then(|s| hex_of(Some(s)));
            if !colours.contains(&run_colour) {
                colours.push(run_colour);
            }
        }
    }
    let wanted = steps.get(now).map(|(_, text)| text.clone());
    if colours == [wanted] {
        return None;
    }
    let mut shown: Vec<String> = colours
        .into_iter()
        .map(|c| c.unwrap_or_else(|| "inherited".to_owned()))
        .collect();
    shown.sort();
    Some(format!("text colour {}", shown.join(", ")))
}

fn read_value(
    deck: &Deck,
    steps: &StepColours,
    found: &Found,
    element: &Element,
    cell: Option<Cell>,
    given: Option<&str>,
    source: Option<&str>,
) -> Read {
    let address = location(found, cell);
    let holder = match cell {
        None => {
            let placeholder = child(element, "nvSpPr")
                .and_then(|n| child(n, "nvPr"))
                .and_then(|n| child(n, "ph"))
                .and_then(|ph| attr(ph, "type"));
            if let Some(kind) = placeholder.filter(|t| FURNITURE.contains(t)) {
                return skipped(&address, given, format!("{address} is the slide's {kind}"));
            }
            if local(element) != "sp" {
                let kind = crate::read::compact::kind_word(local(element));
                return skipped(
                    &address,
                    given,
                    format!("{address} is a {kind}: it holds no value to fill"),
                );
            }
            Some(element)
        }
        Some(cell) => table_of(element).and_then(|t| cell_element(t, cell)),
    };
    let text = text_in(element, cell).unwrap_or_default();
    let text = text.trim_matches(py_space);
    let Some(holder) = holder.filter(|_| !text.is_empty()) else {
        return skipped(&address, given, format!("{address} holds no text"));
    };
    let properties = child(holder, if cell.is_some() { "tcPr" } else { "spPr" });
    let solid = properties.and_then(|p| child(p, "solidFill"));
    let filled = hex_of(solid);
    let now = filled.and_then(|hex| steps.iter().position(|(fill, _)| *fill == hex));
    let differs = now.and_then(|now| colours_differ(holder, steps, now));
    let exact = differs.is_none();
    let record = record_of(deck, found);
    let kept = labels_still(element, record.as_ref())
        .into_iter()
        .find(|l| cell_of(l) == cell)
        .and_then(|l| l.as_object().cloned());
    let mut place = Map::new();
    place.insert("slide".into(), Value::from(format!("s:{}", found.sheet)));
    Read {
        value: ScaleValue {
            target: address,
            text: text.to_owned(),
            given: given.map(str::to_owned),
            now,
            exact,
            differs,
            skip: None,
            place,
            kept,
            source: source.map(str::to_owned),
            point: None,
        },
        sheet: Some(found.sheet.to_string()),
        part: None,
    }
}

/// `style_by_value`'s writer on a deck: each value of the host's choice filled with its
/// step's colour and its text coloured (a scale of labels: its text the step's label, kept
/// with its value); nothing written for a preview (the reading call).
pub fn style_by_value(_: &StyleByValue, call: &DeckCall<'_>) -> ToolResult {
    let styled = match chosen(call) {
        Ok(styled) => styled,
        Err(error) => return ToolResult::failed(error),
    };
    let unkept = match unkept(call.deck, styled) {
        Ok(unkept) => unkept,
        Err(error) => return ToolResult::failed(error),
    };
    if !styled.runs_writer() && unkept.is_empty() {
        return ToolResult::done(styled.reply(Map::new()));
    }
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    if let Err(error) = editor.run(&StyleEdit {
        writes: &styled.writes,
        unkept: &unkept,
        kept: &styled.kept,
    }) {
        return ToolResult::failed(error);
    }
    let made = if styled.runs_writer() { made() } else { Map::new() };
    let mut done = told(styled, call.deck, made);
    keeps_now(&mut done, styled, &unkept);
    if styled.writes.is_empty() {
        done.changed = unkept;
    }
    ToolResult::done(done)
}

/// The shapes and tables with a value in its step already that do not keep the scale as it is (a deck
/// coloured before shapes kept any), each once, by address.
fn unkept(deck: &Deck, styled: &Styled) -> Result<Vec<String>, ToolError> {
    let mut heads: Vec<&str> = Vec::new();
    for target in &styled.right {
        let head = target.split_once('/').map_or(target.as_str(), |(head, _)| head);
        if !heads.contains(&head) {
            heads.push(head);
        }
    }
    let mut out = Vec::new();
    for head in heads {
        let element = resolve(deck, head, "target")?.element(deck);
        if element.is_some_and(|element| with_scale(&element, &styled.kept).is_some()) {
            out.push(head.to_owned());
        }
    }
    Ok(out)
}

/// What a call that colours nothing says instead of nothing to change, where shapes keep its scale by it.
fn keeps_now(done: &mut Done, styled: &Styled, unkept: &[String]) {
    if unkept.is_empty() {
        return;
    }
    for warning in done.warnings.iter_mut().filter(|said| *said == NOTHING_TO_CHANGE) {
        let keep = if styled.preview { "would keep" } else { "keep" };
        *warning = format!(
            "no colour to change: every value is in its step or skipped; {} {keep} the scale now, so check knows its colours",
            unkept.join(", ")
        );
    }
}

/// `style_by_value` with `preview`: what the writer would do, nothing written.
///
/// # Errors
/// A call the host chose no steps for.
pub fn preview(_: &StyleByValue, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    let styled = chosen(call)?;
    let made = if styled.runs_writer() { made() } else { Map::new() };
    let mut done = told(styled, call.deck, made);
    keeps_now(&mut done, styled, &unkept(call.deck, styled)?);
    Ok(done)
}

/// The reply, with what is said of the charts coloured.
fn told(styled: &Styled, deck: &Deck, made: Map<String, Value>) -> Done {
    let mut done = styled.reply(made);
    for (chart, colours) in charts_of(&styled.writes) {
        let mut series: Vec<usize> = colours.iter().map(|c| c.series).collect();
        series.sort_unstable();
        series.dedup();
        if let Ok((_, root)) = scale_chart(deck, chart) {
            done.warnings.extend(coloured_series(&root, chart, &series));
        }
    }
    done
}

/// The charts among `writes`, each with its points' colours, one entry per series and colour.
fn charts_of(writes: &[StyleWrite]) -> Vec<(&str, Vec<Colour>)> {
    let mut out: Vec<(&str, Vec<Colour>)> = Vec::new();
    for write in writes {
        let Some((series, point)) = write.point else { continue };
        let at = out
            .iter()
            .position(|(chart, _)| *chart == write.target)
            .unwrap_or_else(|| {
                out.push((&write.target, Vec::new()));
                out.len() - 1
            });
        let Some((_, colours)) = out.get_mut(at) else { continue };
        let colour = format!("#{}", write.fill);
        match colours.iter_mut().find(|c| c.series == series && c.colour == colour) {
            Some(same) => same.points.push(point),
            None => colours.push(Colour {
                series,
                points: vec![point],
                colour,
            }),
        }
    }
    out
}

fn chosen<'c>(call: &DeckCall<'c>) -> Result<&'c Styled, ToolError> {
    call.styled
        .ok_or_else(|| ToolError::internal("style_by_value was handed no steps by its host", WHERE))
}

fn made() -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("styles".into(), Value::from(STYLES));
    out
}

/// The writes, in order.
struct StyleEdit<'a> {
    writes: &'a [StyleWrite],
    /// The shapes and tables that have its colours already and only keep it from now on.
    unkept: &'a [String],
    /// The scale, as each shape and table it colours keeps it.
    kept: &'a Map<String, Value>,
}

impl DeckEdit for StyleEdit<'_> {
    /// Fills and the scale kept are each their shape's own; a label's record and a chart are in other
    /// parts.
    fn reads_shapes_only(&self) -> bool {
        self.writes.iter().all(|w| w.label.is_none() && w.point.is_none())
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        for (chart, colours) in charts_of(self.writes) {
            colour_points(working, chart, colours)?;
        }
        // (the shapes and tables coloured, each once)
        let mut coloured_in: Vec<(String, String)> = Vec::new();
        for write in self.writes.iter().filter(|w| w.point.is_none()) {
            let (head, rest) = write.target.split_once('/').unwrap_or((&write.target, ""));
            let cell = cell_step(rest);
            let found = resolve(working.deck(), head, "target")?;
            // (the row, or the shape under this id, as this prepare finds it)
            found.takes_text(working.deck(), &write.target, cell, "target")?;
            if let (Some(label), Some(record)) = (&write.label, &write.record) {
                labelled(working, &found, cell, label, record)?;
            }
            let fill = Fill::Solid(
                deck_colour(&format!("#{}", write.fill)).map_err(|e| ToolError::internal(e.to_string(), WHERE))?,
            );
            let format = RunFormat {
                colour: Some(
                    deck_colour(&format!("#{}", write.text)).map_err(|e| ToolError::internal(e.to_string(), WHERE))?,
                ),
                ..RunFormat::default()
            };
            working.mutating(&found.part, &found.local)?;
            crate::shapes::change_shape(working, &found.part, &found.local, |shape, a| {
                match cell {
                    None => {
                        set_fill(shape.child("spPr")?, a, &fill);
                        coloured(shape_body(shape, false)?, &format);
                    }
                    Some(cell) => {
                        let table = shape.child("graphic")?.child("graphicData")?.child("tbl")?;
                        ooxml_slides::table::format::format_cells(table, &[cell], Some(&fill), &[]);
                        let tr = table.places("tr").get(cell.0).copied()?;
                        let row = table.at(tr)?;
                        let tc = row.places("tc").get(cell.1).copied()?;
                        coloured(cell_body(row.at(tc)?, false)?, &format);
                    }
                }
                Some(())
            })?;
            if !coloured_in
                .iter()
                .any(|(part, local)| *part == found.part && *local == found.local)
            {
                coloured_in.push((found.part, found.local));
            }
        }
        for head in self.unkept {
            let found = resolve(working.deck(), head, "target")?;
            coloured_in.push((found.part, found.local));
        }
        for (part, local) in coloured_in {
            working.change_shape(&part, &local, |shape| Some((with_scale(shape, self.kept)?, ())))?;
        }
        Ok(Value::Null)
    }
}

/// Every run of `body` given `format`'s colour.
fn coloured(body: &mut Owned, format: &RunFormat) {
    for at in paragraph_places(body) {
        let Some(paragraph) = body.at(at) else {
            continue;
        };
        for r in run_places(paragraph) {
            if let Some(run) = paragraph.at(r) {
                format_run(run, format);
            }
        }
    }
}

/// The step's label written in place of the value's text and kept with the value it stands
/// for (0.1's `_write_label`, `keep_label`): the facts there go, a label kept there replaced.
fn labelled(
    working: &mut Working,
    found: &Found,
    cell: Option<Cell>,
    label: &str,
    record: &Map<String, Value>,
) -> Result<(), ToolError> {
    let spot = Spot::of(found, cell);
    let before = spot.text(working)?.unwrap_or_default();
    match cell {
        Some(cell) => write_cell_text(working, found, cell, label)?,
        None => write_text(working, found, label)?,
    }
    let after = spot.text(working)?.unwrap_or_default();
    let kept = spot.record(working, FACTS_TAG)?;
    if let Some(record) = facts_written(kept.as_ref(), cell, &before, &after, &[]) {
        spot.store(working, FACTS_TAG, record.as_ref())?;
        // a record dropped lets its part go now, as 0.1's slide settles after each change
        working.settle()?;
    }
    let kept = spot.record(working, FACTS_TAG)?;
    let facts: Vec<Value> = listed(kept.as_ref(), "facts")
        .into_iter()
        .filter(|f| cell_of(f) != cell)
        .collect();
    let mut labels: Vec<Value> = listed(kept.as_ref(), "labels")
        .into_iter()
        .filter(|l| cell_of(l) != cell)
        .collect();
    let mut entry = record.clone();
    entry.insert("text".into(), Value::from(after));
    entry.insert("p".into(), Value::from(0));
    entry.insert("at".into(), Value::from(0));
    if let Some((row, column)) = cell {
        entry.insert("cell".into(), Value::from(vec![row, column]));
    }
    labels.push(Value::Object(entry));
    spot.store(working, FACTS_TAG, facts_record(facts, labels).as_ref())
}
