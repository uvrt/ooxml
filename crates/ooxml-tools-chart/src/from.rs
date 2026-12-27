//! Owns: `edit_chart`'s values from a source and how blank points draw, as ooxml-edit's
//! `tools/shared.py` takes them for every format (`_chart_rows`, `_from_rows`, `_set_blanks`):
//! `from` (`add`, `set_values`, `add_series`) read through the rows the host resolved
//! ([`GraphicWriter::rows`]: a dataset `d:`, a run of its rows, another open document's
//! table `t:`, its formulas' values as the workbook's own reads give them), its `columns` picked by name and its values made the literal
//! categories, series and values the action takes -- category labels as a cell's text, dates
//! in `date_format` as dates (`DateCategory`), series values numbers (a blank a blank point,
//! text never converted), the rows matched to an existing chart's categories by label
//! ([`matched`]); the reply's `from` (where the values came from, never the values) and the
//! source rows of the series' blank points; and the record of the placement the chart part
//! and its frame keep, merged with the chart's (`_keep`, `_merged`), and `blanks` set on the
//! chart, both in the action's own edit ([`Then`], [`Placing`]).
//!
//! Must not: resolve a source (the host does), or change the document but through the
//! writer.

use crate::edit_chart::{planned, read_call, STYLE_ACTIONS};
use crate::host::GraphicWriter;
use crate::names::Stop;
use crate::read::{blank_runs, categories};
use crate::record::entry_name;
use crate::renames::{relabel, UNMATCHED};
use crate::{ChartAction, ChartType, EditChart, SeriesArg, Warnings};
use ooxml_base::pyfmt::repr_float;
use ooxml_chart::data::ChartData;
use ooxml_chart::edit::create::Labels;
use ooxml_chart::edit::{record_text, with_record, ChartTree, GraphicEdit, GraphicError, GraphicParts};
use ooxml_chart::edit::{PartWrite, RecordChange};
use ooxml_numfmt::Locale;
use ooxml_opc::Package;
use ooxml_provenance::{dumps, placement_record, record};
use ooxml_tools::pyfmt::str_of;
use ooxml_tools::sources::{date_pattern, date_value, label, moment_key, runs, what, Cell, SourceRows};
use ooxml_tools::{ArgEnum, IntOrStr, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_xml::{Element, Tree};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// The actions that take `from` (`FROM_ACTIONS`).
const FROM_ACTIONS: [ChartAction; 3] = [ChartAction::Add, ChartAction::SetValues, ChartAction::AddSeries];
/// The actions that take `blanks`: those that give a chart values (`BLANKS_ACTIONS`).
const BLANKS_ACTIONS: [ChartAction; 5] = [
    ChartAction::Add,
    ChartAction::SetValues,
    ChartAction::SetValue,
    ChartAction::AddSeries,
    ChartAction::AddCategory,
];
/// Where a record's values came from: the record's own, or a series entry's where it differs.
const ORIGIN: [&str; 4] = ["source", "document", "version", "stale"];

/// `edit_chart`'s actions that change the chart, as every format's handler takes them
/// (`_chart_rows`): `blanks` checked, empty `columns` and `date_format` left out with a
/// warning, and the action given its values `from` a source or as the call gives them.
///
/// # Errors
/// The first refusal of the call's arguments, the source's, the writer's or the edit's.
pub(crate) fn edit_chart(args: &EditChart, writer: &impl GraphicWriter) -> Result<ToolResult, ToolError> {
    let read = read_call(args);
    let action = args.action.as_str();
    let blanks = args.blanks.map(|b| b.as_str());
    if blanks.is_some() && !BLANKS_ACTIONS.contains(&args.action) {
        let message = format!(
            "blanks is for {}: how the values' blank points draw; {action} gives no values",
            names(&BLANKS_ACTIONS)
        );
        let options =
            WayOut::names(BLANKS_ACTIONS.iter().map(|a| a.as_str())).unwrap_or_else(|| WayOut::call(read.clone()));
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, options).at("blanks"));
    }
    if args.action != ChartAction::Add && (args.orientation.is_some() || args.connector.is_some()) {
        let field = if args.orientation.is_some() {
            "orientation"
        } else {
            "connector"
        };
        let message = format!("{field} is for add: how a new dot chart runs, and the line to its dots");
        return Err(invalid(message, field, &read));
    }
    // Round 31 (R5e): an empty columns or date_format asks for nothing: left out, with a warning
    let mut warnings = Vec::new();
    let columns = args.columns.as_deref().filter(|c| !c.is_empty());
    let date_format = args.date_format.as_deref().filter(|f| !f.is_empty());
    if args.columns.as_ref().is_some_and(Vec::is_empty) {
        warnings.push("columns ignored: it is empty".to_owned());
    }
    if args.date_format.as_ref().is_some_and(String::is_empty) {
        warnings.push("date_format ignored: it is empty".to_owned());
    }
    let placing = Placing { record: None, blanks };
    let mut result = match args.from.as_deref() {
        None => {
            if columns.is_some() {
                let message = "columns name the columns of from; give from too, or the values in data";
                return Err(invalid(message, "columns", &read));
            }
            if date_format.is_some() {
                let message =
                    "date_format is for the dates of add from; give the categories as text in categories instead";
                return Err(invalid(message, "date_format", &read));
            }
            given(args, writer, &placing, None)?
        }
        Some(source) => from_rows(args, writer, source, (columns, date_format), placing.blanks)?,
    };
    if let (Some(blanks), ooxml_tools::Outcome::Done(done)) = (blanks, &mut result.outcome) {
        if let Some(Value::Object(data)) = done.data.as_mut().map(ooxml_tools::Data::json_mut) {
            data.insert("blanks".into(), Value::from(blanks));
        }
    }
    warnings.append(&mut result.warnings);
    result.warnings = warnings;
    Ok(result)
}

/// The action with the values the call gives (or a source gave as `add`'s literal ones:
/// `dates` its categories' dates), `placing` following it in its edit.
fn given(
    args: &EditChart,
    writer: &impl GraphicWriter,
    placing: &Placing,
    dates: Option<&Labels>,
) -> Result<ToolResult, ToolError> {
    if args.renames.is_some() && !matches!(args.action, ChartAction::Add | ChartAction::RenameCategory) {
        let message = "renames is for add and rename_category: categories shown by other labels";
        return Err(invalid(message, "renames", &read_call(args)));
    }
    if args.action == ChartAction::Add {
        let mut args = args.clone();
        let mut notes = Vec::new();
        if let Some(renames) = args.renames.take().filter(|r| !r.is_empty()) {
            let read = read_call(&args);
            let labels = args.categories_named().filter(|_| dates.is_none());
            let Some(mut labels) = labels else {
                let message =
                    "renames is for categories that are labels: dates are shown by date_format, and x values \
                               are numbers";
                return Err(invalid(message, "renames", &read));
            };
            notes = relabel(&mut labels, &renames, &read).map_err(|stop| stop.refusal(&args))?;
            args.categories = Some(labels.into_iter().map(IntOrStr::Str).collect());
        }
        let mut result = crate::add::add(&args, writer, dates, placing)?;
        notes.append(&mut result.warnings);
        result.warnings = notes;
        return Ok(result);
    }
    if STYLE_ACTIONS.contains(&args.action) {
        return crate::edit_chart::style_action(args, writer);
    }
    let read = read_call(args);
    let words = writer.words();
    let edit = |data: &ChartData, _: &Element, lang: &str| {
        planned(args, data, &read, lang, &words).map(|(action, notes)| Then {
            edit: crate::data::ChartDataEdit {
                address: args.target.clone(),
                action,
                words,
                notes,
            },
            placing: placing.clone(),
        })
    };
    crate::edit_chart::changed(args, writer, false, &edit)
}

/// The action's values from the source `given` (`_from_rows`): its `columns` picked (else
/// every one), made the action's literal values, the action applied with the record of
/// the placement and `blanks` in its edit; the reply's `from` and the series' blank points
/// by the source's rows.
fn from_rows(
    args: &EditChart,
    writer: &impl GraphicWriter,
    given_source: &str,
    (columns, date_format): (Option<&[String]>, Option<&str>),
    blanks: Option<&'static str>,
) -> Result<ToolResult, ToolError> {
    let read = read_call(args);
    let locale = writer.locale();
    let pattern = from_checks(args, date_format, &locale, &read)?;
    let rows = writer.rows(given_source, &read)?;
    let (at, fields) = picked(args, rows, columns, &read)?;
    let source = Source {
        rows,
        locale,
        read: &read,
    };
    if args.action == ChartAction::Add {
        return add_from(args, writer, &source, (&at, &fields), pattern.as_ref(), blanks);
    }
    let (&[category, value], [category_field, value_field]) = (at.as_slice(), fields.as_slice()) else {
        let message = format!(
            "{} from rows takes two columns: the category column, then the values'",
            args.action.as_str()
        );
        return Err(invalid(message, "columns", &read));
    };
    data_from(
        args,
        writer,
        &source,
        [(category, category_field), (value, value_field)],
        blanks,
    )
}

/// The refusals of a call with `from` before its rows are read (`_from_rows`'): an action
/// that takes none, `date_format` beside anything but a new chart's categories, and the
/// literal values `from` replaces; the date pattern given, read.
fn from_checks(
    args: &EditChart,
    date_format: Option<&str>,
    locale: &Locale,
    read: &TryCall,
) -> Result<Option<ooxml_tools::sources::DatePattern>, ToolError> {
    let action = args.action.as_str();
    if !FROM_ACTIONS.contains(&args.action) {
        let message = format!("{action} takes no from; from is for {}", names(&FROM_ACTIONS));
        let options =
            WayOut::names(FROM_ACTIONS.iter().map(|a| a.as_str())).unwrap_or_else(|| WayOut::call(read.clone()));
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, options).at("from"));
    }
    let pattern = match date_format {
        Some(pattern) => {
            if args.action != ChartAction::Add {
                let message = "date_format is for add: it sets how a new chart's category dates are shown; \
                               set_values and add_series match the chart's categories as they are";
                return Err(invalid(message, "date_format", read));
            }
            if let Some(kind @ (ChartType::Scatter | ChartType::Bubble)) = args.chart_type {
                let message = format!(
                    "date_format is for category dates; a {} chart's x values are numbers",
                    kind.as_str()
                );
                return Err(invalid(message, "date_format", read));
            }
            Some(date_pattern(pattern, locale, "date_format")?)
        }
        None => None,
    };
    for (name, given) in [
        ("categories", args.categories.is_some()),
        ("data", args.data.is_some()),
        ("values", args.values.is_some()),
    ] {
        if given {
            let message = format!("from replaces {name}: name the columns in columns instead");
            return Err(invalid(message, name, read));
        }
    }
    Ok(pattern)
}

/// The columns `columns` picks of `rows` (else every one), with the argument each was
/// named at; refused where one is unknown or named twice, or where an action on an
/// existing chart is left to take every column of rows with more than two.
fn picked(
    args: &EditChart,
    rows: &SourceRows,
    columns: Option<&[String]>,
    read: &TryCall,
) -> Result<(Vec<usize>, Vec<String>), ToolError> {
    let names = &rows.columns;
    let (at, fields): (Vec<usize>, Vec<String>) = if let Some(columns) = columns {
        let mut at = Vec::new();
        for (i, name) in columns.iter().enumerate() {
            at.push(rows.column(name, &format!("columns[{i}]"), read)?);
        }
        let mut seen = at.clone();
        seen.sort_unstable();
        seen.dedup();
        if seen.len() != at.len() {
            return Err(invalid("a column is named twice", "columns", read));
        }
        (at, (0..columns.len()).map(|i| format!("columns[{i}]")).collect())
    } else {
        // every column, the first the categories, as the table tools place every column when
        // from_columns is left out; set_values and add_series only when there are just two
        if args.action != ChartAction::Add && names.len() != 2 {
            let message = format!(
                "{} has {} columns: name the category column and the values' in columns",
                rows.address,
                names.len()
            );
            return Err(invalid(message, "columns", read));
        }
        ((0..names.len()).collect(), vec!["from".to_owned(); names.len()])
    };
    Ok((at, fields))
}

/// What a data action from rows placed, on the version it was applied to: the record of the
/// placement and the source's rows in the chart's category order.
type Matched = (Map<String, Value>, Vec<usize>);

/// `set_values` or `add_series` from the source's `category` and `value` columns (each with
/// the argument it was named at): the rows matched to the chart's categories as a read
/// gives them on the version the edit is applied to (0.1 reads the chart first, in the same
/// step), the series' values from them.
fn data_from(
    args: &EditChart,
    writer: &impl GraphicWriter,
    source: &Source<'_>,
    [(category, category_field), (value, value_field)]: [(usize, &String); 2],
    blanks: Option<&'static str>,
) -> Result<ToolResult, ToolError> {
    let (rows, read) = (source.rows, source.read);
    let text = match args.action {
        ChartAction::AddSeries => Some(
            args.text
                .clone()
                .unwrap_or_else(|| rows.columns.get(value).cloned().unwrap_or_default()),
        ),
        _ => args.text.clone(),
    };
    let series_name = if args.action == ChartAction::AddSeries {
        text.clone().map_or(Value::Null, Value::from)
    } else {
        args.series_named().map_or(Value::Null, Value::from)
    };
    let series = [(series_name, value)];
    let merge = writer.merge();
    let words = writer.words();
    // what the edit matched, on the version it was applied to, for the reply
    let made: Mutex<Option<Matched>> = Mutex::new(None);
    let edit = |data: &ChartData, _: &Element, lang: &str| {
        let wanted = categories(data);
        let wanted = wanted.as_array().cloned().unwrap_or_default();
        let found = matched(source, category, &wanted, category_field).map_err(Stop::Refused)?;
        let mut literal = args.clone();
        literal.values = Some(numbers(source, value, &found, value_field, true).map_err(Stop::Refused)?);
        literal.text.clone_from(&text);
        let placed = placed(source, &found, &series, category, merge);
        let placing = Placing {
            record: Some((placement_record(&placed, rows.name.as_deref()), args.action)),
            blanks,
        };
        *made.lock().unwrap_or_else(PoisonError::into_inner) = Some((placed, found));
        planned(&literal, data, read, lang, &words).map(|(action, notes)| Then {
            edit: crate::data::ChartDataEdit {
                address: args.target.clone(),
                action,
                words,
                notes,
            },
            placing,
        })
    };
    let mut result = crate::edit_chart::changed(args, writer, false, &edit)?;
    if let Some((placed, found)) = made.into_inner().unwrap_or_else(PoisonError::into_inner) {
        said(&mut result, placed, source, (&found, &series));
    }
    Ok(result)
}

/// `add` from a source: the categories (a scatter's x values) from the first column picked,
/// a series from each other, then the chart added with the record of the placement.
fn add_from(
    args: &EditChart,
    writer: &impl GraphicWriter,
    source: &Source<'_>,
    (at, fields): (&[usize], &[String]),
    pattern: Option<&ooxml_tools::sources::DatePattern>,
    blanks: Option<&'static str>,
) -> Result<ToolResult, ToolError> {
    let (rows, read) = (source.rows, source.read);
    let names = &rows.columns;
    let (Some((&first, rest)), Some((first_field, rest_fields))) = (at.split_first(), fields.split_first()) else {
        return Err(invalid("columns names no column", "columns", read));
    };
    if rest.is_empty() {
        let mut message = format!(
            "add from rows needs the category column and at least one series column, in columns; {} has {}",
            rows.address,
            names.iter().take(12).cloned().collect::<Vec<_>>().join(", ")
        );
        if names.len() > 12 {
            message.push_str(&format!(" and {} more", names.len() - 12));
        }
        let options = WayOut::names(names.iter().take(50).cloned()).unwrap_or_else(|| WayOut::call(read.clone()));
        return Err(ToolError::refusal(Refusal::InvalidArguments, message, options).at("columns"));
    }
    if args.chart_type == Some(ChartType::Bubble) {
        let message = "a bubble chart's sizes are not taken from a source: give categories and data";
        return Err(invalid(message, "from", read));
    }
    if rows.rows.is_empty() {
        let message = format!("{} has no rows", rows.address);
        return Err(ToolError::refusal(Refusal::Refused, message, WayOut::call(read.clone())).at("from"));
    }
    let order: Vec<usize> = (0..rows.rows.len()).collect();
    let mut literal = args.clone();
    literal.from = None;
    literal.columns = None;
    literal.date_format = None;
    let mut dates = None;
    if args.chart_type == Some(ChartType::Scatter) {
        literal.values = Some(numbers(source, first, &order, first_field, false)?);
    } else if let Some(pattern) = pattern {
        let (labels, serials) = day_categories(source, first, first_field, pattern)?;
        literal.categories = Some(labels.into_iter().map(IntOrStr::Str).collect());
        dates = Some(Labels::Dates {
            serials,
            code: pattern.code(&source.locale.language),
        });
    } else {
        let labels = labels(source, first, &order, first_field)?;
        literal.categories = Some(labels.into_iter().map(IntOrStr::Str).collect());
    }
    let mut data = Vec::new();
    for (column, field) in rest.iter().zip(rest_fields) {
        data.push(SeriesArg {
            name: names.get(*column).cloned().unwrap_or_default(),
            values: numbers(source, *column, &order, field, true)?,
            kind: None,
            size: None,
        });
    }
    literal.data = Some(data);
    let series: Vec<(Value, usize)> = rest
        .iter()
        .map(|c| (Value::from(names.get(*c).map_or("", String::as_str)), *c))
        .collect();
    let placed = placed(source, &order, &series, first, writer.merge());
    let mut kept = placement_record(&placed, rows.name.as_deref());
    let relabelled = args.renames.as_ref().is_some_and(|r| !r.is_empty());
    if relabelled {
        // the labels shown are no longer the source's
        kept.shift_remove("categories");
    }
    let placing = Placing {
        record: Some((kept, ChartAction::Add)),
        blanks,
    };
    let mut result = given(&literal, writer, &placing, dates.as_ref())?;
    if relabelled {
        result.warnings.push(UNMATCHED.to_owned());
    }
    said(&mut result, placed, source, (&order, &series));
    Ok(result)
}

/// A source's rows, with the locale its values are written in and the call that reads the
/// chart (every refusal's way out where it offers none).
struct Source<'a> {
    rows: &'a SourceRows,
    locale: Locale,
    read: &'a TryCall,
}

/// Where a placement's values came from (`rows.describe()`, then per category and series
/// column the rows placed and their sources): the reply's `from`.
fn placed(
    source: &Source<'_>,
    order: &[usize],
    series: &[(Value, usize)],
    category: usize,
    merge: &dyn ooxml_tools::sources::SourceMerge,
) -> Map<String, Value> {
    let rows = source.rows;
    let mut out = rows.describe();
    out.insert(
        "categories".into(),
        Value::Object(rows.provenance(category, order, merge)),
    );
    let entries = series
        .iter()
        .map(|(name, column)| {
            let mut entry = Map::new();
            entry.insert("name".into(), name.clone());
            entry.extend(rows.provenance(*column, order, merge));
            Value::Object(entry)
        })
        .collect();
    out.insert("series".into(), Value::Array(entries));
    out
}

/// The reply of a placement: its `from` (`placed`), and the source rows of the placed
/// series' blank points (`series`: each by its name and column) in place of their category
/// positions (`_blank_rows`).
fn said(
    result: &mut ToolResult,
    placed: Map<String, Value>,
    source: &Source<'_>,
    (order, series): (&[usize], &[(Value, usize)]),
) {
    let ooxml_tools::Outcome::Done(done) = &mut result.outcome else {
        return;
    };
    let mut data = match done.data.take().map(ooxml_tools::Data::into_value) {
        Some(Value::Object(data)) => data,
        other => {
            let mut wrapped = Map::new();
            wrapped.insert("chart".into(), other.unwrap_or(Value::Null));
            wrapped
        }
    };
    data.insert("from".into(), Value::Object(placed));
    blank_rows(&mut data, source, order, series);
    done.data = Some(Value::Object(data).into());
}

/// The reply's `blank_points` for the series placed from rows (`_blank_rows`): by the
/// source's rows from 1, in place of the chart's category positions; the chart's other
/// series keep theirs.
fn blank_rows(data: &mut Map<String, Value>, source: &Source<'_>, order: &[usize], series: &[(Value, usize)]) {
    let names: Vec<String> = data
        .get("series")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_object).map(entry_name).collect())
        .unwrap_or_default();
    let mut found = Map::new();
    for (name, column) in series {
        let mut gaps: Vec<usize> = order
            .iter()
            .copied()
            .filter(|row| blank(source.rows.value(*row, *column)))
            .collect();
        if gaps.is_empty() {
            continue;
        }
        gaps.sort_unstable();
        let mut key = str_of(name);
        if !names.contains(&key) && !key.is_empty() && key.bytes().all(|c| c.is_ascii_digit()) {
            if let Some(named) = key.parse::<usize>().ok().and_then(|k| names.get(k)) {
                key = named.clone();
            }
        }
        found.insert(key, Value::from(blank_runs(&gaps, ("row", "rows"), 1)));
    }
    if found.is_empty() {
        return;
    }
    let mut points = match data.get("blank_points") {
        Some(Value::Object(points)) => points.clone(),
        _ => Map::new(),
    };
    points.extend(found);
    data.insert("blank_points".into(), Value::Object(points));
}

/// Whether a source value is blank: nothing, or text of only spaces (`_blank`).
fn blank(value: &Cell) -> bool {
    match value {
        Cell::Blank => true,
        Cell::Text(text) => text.trim().is_empty(),
        _ => false,
    }
}

/// A series' values from a column, in `order` (`_numbers`): numbers, `None` for a blank
/// (with `blanks`: a scatter's x values have none), else a refusal naming the cell.
fn numbers(
    source: &Source<'_>,
    column: usize,
    order: &[usize],
    field: &str,
    blanks: bool,
) -> Result<Vec<Option<f64>>, ToolError> {
    let rows = source.rows;
    let mut out = Vec::with_capacity(order.len());
    for &row in order {
        let value = rows.value(row, column);
        if blanks && blank(value) {
            out.push(None);
            continue;
        }
        let number = match value {
            Cell::Int(digits) => digits.parse::<f64>().ok(),
            Cell::Float(number) => Some(*number),
            _ => None,
        };
        let Some(number) = number.filter(|n| n.is_finite()) else {
            let choose = if field == "from" {
                "name the category and series columns in columns, as without columns every column after the first \
                 is a series"
            } else {
                "choose another column"
            };
            let message = format!(
                "{} is {}, not a number: a series takes numbers and text is never converted; fix the source or {choose}",
                rows.where_is(row, column),
                what(value)
            );
            return Err(invalid(message, field, source.read));
        };
        out.push(Some(number));
    }
    Ok(out)
}

/// Category labels from a column, in `order` (`_labels`): each value as a cell's text in
/// the locale; a blank refused, naming its cell.
fn labels(source: &Source<'_>, column: usize, order: &[usize], field: &str) -> Result<Vec<String>, ToolError> {
    let rows = source.rows;
    order
        .iter()
        .map(|&row| {
            label(rows.value(row, column), &source.locale, rows.type_of(column), None).ok_or_else(|| {
                let message = format!("{} is blank: a category needs a label", rows.where_is(row, column));
                invalid(message, field, source.read)
            })
        })
        .collect()
}

/// A date column's values as a new chart's date categories, in the source's order
/// (`_dates`): each as its label in `pattern` and its serial; a value that is no date
/// refused, naming its cell.
fn day_categories(
    source: &Source<'_>,
    column: usize,
    field: &str,
    pattern: &ooxml_tools::sources::DatePattern,
) -> Result<(Vec<String>, Vec<f64>), ToolError> {
    let rows = source.rows;
    let mut labels = Vec::new();
    let mut serials = Vec::new();
    for row in 0..rows.rows.len() {
        let value = rows.value(row, column);
        let Some(day) = date_value(value, rows.type_of(column)) else {
            let shown = if matches!(value, Cell::Blank) || *value == Cell::Text(String::new()) {
                "blank".to_owned()
            } else {
                what(value)
            };
            let message = format!(
                "{} is {shown}, not a date: date_format shows the category column's dates; choose a date column, or \
                 leave date_format out",
                rows.where_is(row, column)
            );
            return Err(invalid(message, field, source.read));
        };
        let Some(serial) = day.serial() else {
            let message = format!(
                "{:04}-{:02}-{:02} is before 1 March 1900, which a chart's dates do not reach",
                day.year, day.month, day.day
            );
            return Err(invalid(message, field, source.read));
        };
        labels.push(pattern.format(day));
        #[allow(clippy::cast_precision_loss)] // a serial is at most 2,958,465
        serials.push(serial as f64);
    }
    Ok((labels, serials))
}

/// What a category is matched by (`_key`): with `moments` (the rows are a date column's) a
/// date or time first, as its label writes it; else its number when it is or reads as one
/// (the locale's decimal separator too), else its text.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Key {
    Number(u64),
    Text(String),
}

fn key(value: &Cell, locale: &Locale, moments: bool) -> Key {
    if moments {
        if let Some(text) = moment_key(value, locale) {
            return Key::Text(text);
        }
    }
    let number = |n: f64| Key::Number(if n == 0.0 { 0.0f64.to_bits() } else { n.to_bits() });
    match value {
        Cell::Int(digits) => {
            if let Ok(n) = digits.parse::<f64>() {
                return number(n);
            }
        }
        Cell::Float(n) if n.is_finite() => return number(*n),
        Cell::Date(_) | Cell::DateTime(..) | Cell::Time(_) => {
            return Key::Text(label(value, locale, None, None).unwrap_or_default());
        }
        _ => {}
    }
    let text = match value {
        Cell::Text(text) => text.clone(),
        Cell::Bool(b) => if *b { "True" } else { "False" }.to_owned(),
        Cell::Blank => "None".to_owned(),
        Cell::Float(n) => repr_float(*n),
        Cell::Int(digits) => digits.clone(),
        Cell::Other(kind) => kind.clone(),
        Cell::Date(_) | Cell::DateTime(..) | Cell::Time(_) => String::new(),
    };
    let trimmed = text.trim();
    let separator = locale.decimal_separator;
    let swapped = (separator != '.').then(|| trimmed.replace(separator, "."));
    for candidate in std::iter::once(trimmed.to_owned()).chain(swapped) {
        if candidate.is_empty() || candidate.contains(['i', 'I', 'n', 'N']) {
            continue;
        }
        if let Ok(n) = candidate.parse::<f64>() {
            if n.is_finite() {
                return number(n);
            }
        }
    }
    Key::Text(text)
}

/// A chart's category, as its read gives it, as a source value is.
fn category_cell(value: &Value) -> Cell {
    Cell::from_json(value).unwrap_or_else(|| Cell::Text(value.to_string()))
}

/// The row for each of the chart's categories `wanted`, matched by label (`_matched`): a
/// number by value, a date column's by the date written ISO or in the locale; every
/// category needs exactly one row, and every row a category.
fn matched(source: &Source<'_>, column: usize, wanted: &[Value], field: &str) -> Result<Vec<usize>, ToolError> {
    let (rows, locale, read) = (source.rows, &source.locale, source.read);
    let moments = rows
        .type_of(column)
        .is_some_and(|t| matches!(t, "date" | "datetime" | "time"))
        || rows
            .rows
            .iter()
            .any(|r| matches!(r.get(column), Some(Cell::Date(_) | Cell::DateTime(..) | Cell::Time(_))));
    let keys: Vec<Key> = wanted.iter().map(|c| key(&category_cell(c), locale, moments)).collect();
    let mut distinct = keys.clone();
    distinct.sort_by(|a, b| format!("{a:?}").cmp(&format!("{b:?}")));
    distinct.dedup();
    if distinct.len() != keys.len() {
        let message = "the chart has two categories alike, so rows cannot be matched to them by label; set values by \
                       position instead";
        return Err(ToolError::refusal(Refusal::Ambiguous, message, WayOut::call(read.clone())).at("from"));
    }
    let mut found: HashMap<Key, usize> = HashMap::new();
    for row in 0..rows.rows.len() {
        let value = rows.value(row, column);
        if label(value, locale, None, None).is_none() {
            let message = format!(
                "{} is blank: a row is matched to a category by its label",
                rows.where_is(row, column)
            );
            return Err(invalid(message, field, read));
        }
        let k = key(value, locale, moments);
        if let Some(first) = found.get(&k) {
            let message = format!(
                "rows {} and {} of {} have the same category",
                first + 1,
                row + 1,
                rows.address
            );
            return Err(ToolError::refusal(Refusal::Ambiguous, message, WayOut::call(read.clone())).at(field));
        }
        found.insert(k, row);
    }
    let shown = str_of;
    let missing: Vec<String> = wanted
        .iter()
        .zip(&keys)
        .filter(|(_, k)| !found.contains_key(k))
        .map(|(c, _)| shown(c))
        .collect();
    if !missing.is_empty() {
        let message = format!(
            "no row of {} for the chart's categor{} {}{}",
            rows.address,
            if missing.len() == 1 { "y" } else { "ies" },
            missing.iter().take(5).cloned().collect::<Vec<_>>().join(", "),
            if missing.len() > 5 { " and more" } else { "" }
        );
        let options = WayOut::names(wanted.iter().take(50).map(shown)).unwrap_or_else(|| WayOut::call(read.clone()));
        return Err(ToolError::refusal(Refusal::NotFound, message, options).at(field));
    }
    let order: Vec<usize> = keys.iter().filter_map(|k| found.get(k).copied()).collect();
    let mut extra: Vec<usize> = (0..rows.rows.len()).filter(|r| !order.contains(r)).collect();
    extra.sort_unstable();
    if !extra.is_empty() {
        let message = format!(
            "row{} {} of {} match no category of the chart: add_category first, or leave them out of the source",
            if extra.len() > 1 { "s" } else { "" },
            runs(&extra),
            rows.address
        );
        return Err(ToolError::refusal(Refusal::Refused, message, WayOut::call(read.clone())).at("from"));
    }
    Ok(order)
}

/// `invalid_arguments` at `field`, reading the chart as the way out.
fn invalid(message: impl Into<String>, field: &str, read: &TryCall) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(read.clone())).at(field)
}

/// Actions' names, joined as a message lists them.
fn names(actions: &[ChartAction]) -> String {
    actions.iter().map(|a| a.as_str()).collect::<Vec<_>>().join(", ")
}

/// What follows a chart action in its own edit: the record of a placement from a source
/// (`_keep`) -- `add`'s replacing the chart's, another's merged into it (`_merged`) -- and
/// how its blank points draw (`_set_blanks`).
#[derive(Debug, Clone, Default)]
pub struct Placing {
    /// The record of the placement, and the action that made it.
    pub(crate) record: Option<(Map<String, Value>, ChartAction)>,
    /// How blank points draw.
    pub(crate) blanks: Option<&'static str>,
}

impl Placing {
    /// Whether anything follows the action.
    pub(crate) fn any(&self) -> bool {
        self.record.is_some() || self.blanks.is_some()
    }

    /// The chart part's root `root` with the record and `blanks` (`None`: as it is), `before`
    /// the record the chart kept before the action, and what becomes of the document's entry.
    fn apply(&self, before: Option<Map<String, Value>>, root: &Arc<Element>) -> (Option<Element>, RecordChange) {
        let mut chart = ChartTree::new(Arc::clone(root));
        let mut changed = self.blanks.is_some_and(|how| chart.set_blanks(how));
        let mut change = RecordChange::Kept;
        if let Some((found, action)) = &self.record {
            let text = dumps(&Value::Object(merged(before, found, *action)));
            if let Some(recorded) = with_record(chart.root(), Some(&text)) {
                chart = ChartTree::new(Arc::new(recorded));
                changed = true;
            }
            change = RecordChange::Stored(text);
        }
        (changed.then(|| chart.root().as_ref().clone()), change)
    }
}

impl GraphicEdit for Placing {
    type Out = Warnings;

    /// Applied on its own, to the chart as it stands (a new chart's last finishing step).
    fn edit(&self, package: &Package, part: &str) -> Result<GraphicParts<Warnings>, GraphicError> {
        let tree = package.tree(part)?.ok_or_else(|| GraphicError::no_part(part))?;
        let before = record_text(tree.root()).and_then(record);
        let (root, change) = self.apply(before, tree.root());
        Ok(GraphicParts {
            read: Vec::new(),
            writes: root
                .map(|root| PartWrite::Tree(part.to_owned(), tree.with_root(Arc::new(root))))
                .into_iter()
                .collect(),
            record: change,
            out: Vec::new(),
        })
    }
}

/// A chart action's edit, then what follows it ([`Placing`]) in the same edit, the record
/// merged with the one the chart kept before the action.
#[derive(Debug, Clone)]
pub(crate) struct Then<E> {
    /// The action's edit.
    pub(crate) edit: E,
    /// What follows it.
    pub(crate) placing: Placing,
}

impl<E: GraphicEdit<Out = Warnings>> GraphicEdit for Then<E> {
    type Out = Warnings;

    fn edit(&self, package: &Package, part: &str) -> Result<GraphicParts<Warnings>, GraphicError> {
        let mut made = self.edit.edit(package, part)?;
        if !self.placing.any() {
            return Ok(made);
        }
        let tree = package.tree(part)?.ok_or_else(|| GraphicError::no_part(part))?;
        let before = record_text(tree.root()).and_then(record);
        let at = made
            .writes
            .iter()
            .position(|w| matches!(w, PartWrite::Tree(name, _) if name == part));
        let now: Tree = match at.and_then(|k| made.writes.get(k)) {
            Some(PartWrite::Tree(_, now)) => now.clone(),
            _ => tree.clone(),
        };
        let (root, change) = self.placing.apply(before, now.root());
        if let Some(root) = root {
            let write = PartWrite::Tree(part.to_owned(), now.with_root(Arc::new(root)));
            match at.and_then(|k| made.writes.get_mut(k)) {
                Some(slot) => *slot = write,
                None => made.writes.insert(0, write),
            }
        }
        if change != RecordChange::Kept {
            made.record = change;
        }
        Ok(made)
    }
}

/// The chart's record after a placement (`_merged`): `add` replaces it; `set_values`
/// takes the new categories and the series' new entry, `add_series` the series' new entry,
/// keeping the other series' entries; an entry whose origin is not the record's names its
/// own (`source`, `document`, `version`, `stale`).
fn merged(before: Option<Map<String, Value>>, found: &Map<String, Value>, action: ChartAction) -> Map<String, Value> {
    let Some(before) = before.filter(|_| action != ChartAction::Add) else {
        return found.clone();
    };
    let objects = |record: &Map<String, Value>| -> Vec<Map<String, Value>> {
        record
            .get("series")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_object).cloned().collect())
            .unwrap_or_default()
    };
    let new = objects(found);
    let name = new.first().map(entry_name);
    let without_series = |record: &Map<String, Value>| -> Map<String, Value> {
        record
            .iter()
            .filter(|(k, _)| k.as_str() != "series")
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    };
    let (top, mut out) = if action == ChartAction::SetValues {
        (origin(found), without_series(found))
    } else {
        (origin(&before), without_series(&before))
    };
    let mut fresh: Vec<Map<String, Value>> = new.iter().map(|e| with_origin(e, &origin(found), &top)).collect();
    let mut entries = Vec::new();
    for entry in objects(&before) {
        if Some(entry_name(&entry)) == name {
            entries.append(&mut fresh);
            continue;
        }
        let own = origin(&entry);
        let own = if own.is_empty() { origin(&before) } else { own };
        entries.push(with_origin(&entry, &own, &top));
    }
    entries.append(&mut fresh);
    out.insert(
        "series".into(),
        Value::Array(entries.into_iter().map(Value::Object).collect()),
    );
    out
}

/// Where a record's (or entry's) values came from.
fn origin(found: &Map<String, Value>) -> Map<String, Value> {
    ORIGIN
        .iter()
        .filter_map(|key| found.get(*key).map(|v| ((*key).to_owned(), v.clone())))
        .collect()
}

/// `entry` naming `origin` itself where it is not the record's (`top`; `_with_origin`).
fn with_origin(
    entry: &Map<String, Value>,
    origin: &Map<String, Value>,
    top: &Map<String, Value>,
) -> Map<String, Value> {
    let rest: Map<String, Value> = entry
        .iter()
        .filter(|(k, _)| !ORIGIN.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if origin == top {
        return rest;
    }
    let mut out = Map::new();
    if let Some(name) = rest.get("name") {
        out.insert("name".into(), name.clone());
    }
    out.extend(origin.clone());
    out.extend(rest.into_iter().filter(|(k, _)| k != "name"));
    out
}

#[cfg(test)]
#[path = "from_tests.rs"]
mod tests;
