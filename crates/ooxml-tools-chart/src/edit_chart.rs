//! Owns: `edit_chart`'s handlers over a format's host (docx-agent's `tools/shared.py`,
//! `edit_chart`): `read` on the version the call pins -- the chart the target names
//! ([`GraphicHost::find`]) and its reply (`read`) -- and the actions that change the chart
//! through the host's writer: `add` (`add`), the style actions (`style`'s) and the data
//! actions (`apply_data_action`: points changed in place, categories and series added and
//! removed, the titles, the legend, value labels and the gap width; their series and
//! category named as `names` resolves them, the edit `data`'s, the chart's record of where
//! its values came from kept true by `record`), each planned where the edit is applied
//! ([`GraphicWriter::write`]), with their reply: the chart as the version made holds it.
//!
//! Must not: find a frame or apply an edit (the host does).

use crate::data::DataAction;
use crate::host::{Found, GraphicHost, GraphicWriter};
use crate::names::{category_names, either_way, position, series_names, Stop};
use crate::read::{chart_json, chart_read_json, style_json};
use crate::style::ChartStyleEdit;
use crate::{style, ChartAction, ChartAxis, ChartPosition, ChartWords, EditChart, Rename, Warnings};
use ooxml_chart::data::{chart_data, ChartData};
use ooxml_chart::edit::{GraphicEdit, GraphicError};
use ooxml_tools::{ArgEnum, Done, Outcome, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// `edit_chart`'s `read`: what the chart holds and how it looks, changing nothing.
///
/// # Errors
/// The host's refusal of the target (`not_found`, `refused`, `timeout`); a chart the model
/// cannot read refused as not supported yet.
pub fn edit_chart_read(args: &EditChart, host: &impl GraphicHost) -> Result<Done, ToolError> {
    let graphic = match host.find(&args.target)? {
        Ok(found) => found,
        Err(why) => return Err(not_supported(args, &why.said("read"))),
    };
    let words = host.words();
    let seen = crate::dots::seen(&graphic.root);
    match chart_read_json(&graphic.frame, &graphic.package, &graphic.chart, &seen, &words) {
        Ok(mut data) => {
            // the record the chart part keeps of where its values came from (`_read_record`)
            if let (Some(found), Value::Object(map)) = (
                ooxml_chart::edit::record_text(&graphic.root).and_then(ooxml_provenance::record),
                &mut data,
            ) {
                if !map.contains_key("from") {
                    map.insert("from".into(), Value::Object(found));
                }
            }
            let count = |key: &str| data.get(key).and_then(Value::as_array).map_or(0, Vec::len);
            let summary = (words.summaries.read)(&graphic.frame, count("series"), count("categories"));
            let mut done = Done::new(summary);
            done.data = Some(data.into());
            Ok(done)
        }
        Err(why) => Err(not_supported(args, why.0)),
    }
}

/// `edit_chart`'s actions that change the chart, through the host's writer: `add`
/// (`add`), the style actions (`style`) and the data actions (`data`), each as one edit,
/// their values as the call gives them or `from` a source (`from`); `read` refused as not
/// supported here.
#[must_use]
pub fn edit_chart(args: &EditChart, writer: &impl GraphicWriter) -> ToolResult {
    let action = args.action.as_str();
    if args.action == ChartAction::Read {
        return ToolResult::failed(not_supported(args, &format!("edit_chart {action}")));
    }
    match crate::from::edit_chart(args, writer) {
        Ok(result) => result,
        Err(error) => ToolResult::failed(error),
    }
}

/// The style actions (ooxml-edit's `STYLE_ACTIONS`): `style` plans them.
pub(crate) const STYLE_ACTIONS: [ChartAction; 7] = [
    ChartAction::SetAxisScale,
    ChartAction::SetGridlines,
    ChartAction::FormatSeries,
    ChartAction::FormatPoint,
    ChartAction::SetSeriesType,
    ChartAction::SetTextStyle,
    ChartAction::SetPointLabels,
];

/// The call that reads the chart: every refusal's way out.
#[must_use]
pub fn read_call(args: &EditChart) -> TryCall {
    let arguments: Map<String, Value> = [
        ("doc".to_owned(), json!(args.doc)),
        ("target".to_owned(), json!(args.target)),
        ("action".to_owned(), json!("read")),
    ]
    .into_iter()
    .collect();
    TryCall {
        tool: "edit_chart".to_owned(),
        arguments,
        fill: Vec::new(),
    }
}

/// A style action (one of [`STYLE_ACTIONS`]): planned by `style` where the edit is applied.
///
/// # Errors
/// As [`changed`].
pub(crate) fn style_action(args: &EditChart, writer: &impl GraphicWriter) -> Result<ToolResult, ToolError> {
    let read = read_call(args);
    let words = writer.words();
    let edit = |data: &ChartData, root: &Element, lang: &str| {
        style::planned(args, data, root, &read, lang.to_owned()).map(|(action, notes)| ChartStyleEdit {
            address: args.target.clone(),
            action,
            words,
            notes,
        })
    };
    changed(args, writer, true, &edit)
}

/// A data or style action (`style`: one of [`STYLE_ACTIONS`]): the chart found and read
/// where the edit is applied, `edit` working it out from its data, its root and the
/// language new text is written in, as one edit; the reply the chart as the version made
/// holds it (with its look, for a style action), named by the frame's address there and
/// summed up in the format's words.
///
/// # Errors
/// The writer's refusal of the target, the plan's or the edit's.
pub(crate) fn changed<E: GraphicEdit<Out = Warnings>>(
    args: &EditChart,
    writer: &impl GraphicWriter,
    style: bool,
    edit: &(dyn Fn(&ChartData, &Element, &str) -> Result<E, Stop> + Sync),
) -> Result<ToolResult, ToolError> {
    let read = read_call(args);
    // the series and categories are named as indices in the edit's transaction, on the
    // version it is applied to: a series added or removed meanwhile is a conflict, and the
    // names are resolved again
    let written = writer.write(&args.target, &read, &planner(args, edit))?;
    let words = writer.words();
    let id = written
        .after
        .as_ref()
        .map_or(args.target.as_str(), |g| g.frame.as_str());
    let data = match chart_data_of(&written.after, args.action.as_str()) {
        Ok((data, root)) => {
            let mut out = chart_json(id, words.key, &root, &data);
            // (the look's point labels unreadable: no data, as for a chart the model cannot read)
            if style && style_json(&root, &data, &mut out).is_err() {
                Value::Null
            } else {
                Value::Object(out)
            }
        }
        Err(_) => Value::Null,
    };
    let action = args.action.as_str();
    if !written.changed {
        // everything the call asked was so already: no version made, and the reply says so,
        // changing nothing (rule 3)
        let said = (words.summaries.changed)(action, id);
        let summary = format!("Nothing to change: {said}");
        let note = format!("{said}: the chart is so already; nothing was changed");
        let mut result = ToolResult::no_op(summary, note);
        if let Outcome::Done(done) = &mut result.outcome {
            done.data = Some(data.into());
        }
        result.warnings.extend(written.warnings);
        return Ok(result);
    }
    let mut out = Done::new((words.summaries.changed)(action, id));
    out.changed.push(id.to_owned());
    out.data = Some(data.into());
    let mut result = ToolResult::done(out);
    result.warnings = written.warnings;
    Ok(result)
}

/// The plan [`GraphicWriter::write`] makes on the version the edit is applied to: the
/// chart found there read, `edit` working the edit out from its data and root in the
/// language given; a chart the model cannot read, and a form `edit` does not support yet,
/// refused as not supported yet.
pub fn planner<'a, E>(
    args: &'a EditChart,
    edit: &'a (dyn Fn(&ChartData, &Element, &str) -> Result<E, Stop> + Sync),
) -> impl Fn(&Found, &str) -> Result<E, ToolError> + Sync + 'a {
    move |found: &Found, lang: &str| {
        let (data, root) = match chart_data_of(found, args.action.as_str()) {
            Ok(data) => data,
            Err(why) => return Err(not_supported(args, &why)),
        };
        if let Some(refusal) = crate::dots::taken_apart(args, &root) {
            return Err(refusal);
        }
        match edit(&data, &root, lang) {
            Ok(edit) => Ok(edit),
            Err(stop) => Err(stop.refusal(args)),
        }
    }
}

/// The chart found with its data read; why the call is not supported yet (for `action`)
/// where the model cannot read it.
fn chart_data_of(found: &Found, action: &str) -> Result<(ChartData, Arc<Element>), String> {
    match found {
        Ok(graphic) => chart_data(&graphic.root)
            .map(|data| (data, crate::dots::seen(&graphic.root)))
            .map_err(|_| "edit_chart: a chart whose data the model cannot read".to_owned()),
        Err(why) => Err(why.said(action)),
    }
}

/// `what` refused as not supported yet, reading the chart as the way out.
#[must_use]
pub(crate) fn not_supported(args: &EditChart, what: &str) -> ToolError {
    ToolError::not_supported(what, WayOut::call(read_call(args)))
}

impl Stop {
    /// The refusal of the call `args`, a form not supported yet as one too.
    pub(crate) fn refusal(self, args: &EditChart) -> ToolError {
        match self {
            Stop::Refused(error) => error,
            Stop::NotSupported(why) => not_supported(args, why),
        }
    }
}

/// The action with its series and category resolved (`apply_data_action`, in its order:
/// the series, the category, then what the action needs); new text at the sizes of the
/// format's look (`words`); with what is said of how the call was read.
pub fn planned(
    args: &EditChart,
    data: &ChartData,
    read: &TryCall,
    lang: &str,
    words: &ChartWords,
) -> Result<(DataAction, Warnings), Stop> {
    let action = args.action.as_str();
    let named = |names: Vec<String>, which: Option<&String>, what: &str, hint: &str| {
        position(&names, which, (what, action, hint), read)
    };
    let hint = if data.category_dates.is_some() {
        "; its categories are dates, named as YYYY-MM-DD"
    } else {
        ""
    };
    let (series_given, category_given) = (args.series_named(), args.category_named());
    let series = || named(series_names(data), series_given.as_ref(), "series", "");
    let category = || named(category_names(data), category_given.as_ref(), "category", hint);
    let want = |name: &str, given: bool, expected: &str| {
        if given {
            return Ok(());
        }
        let message = format!("{action} needs {name}: {expected}");
        let refusal = ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(read.clone()));
        Err(Stop::Refused(refusal.at(name)))
    };
    let text = || args.text.clone().unwrap_or_default();
    if let (ChartAction::RenameCategory, Some(renames)) = (args.action, args.renames.as_ref()) {
        if !renames.is_empty() {
            let mut renames = renames.clone();
            if let (Some(category), Some(text)) = (category_given.clone(), args.text.clone()) {
                renames.push(Rename { category, text });
            }
            return crate::renames::planned(args, data, &renames, hint, read);
        }
    }
    let planned = match args.action {
        ChartAction::SetValues => {
            let series = series()?;
            let expected = format!("one number per category ({})", data.categories.len());
            want("values", args.values.is_some(), &expected)?;
            let values = args.values.clone().unwrap_or_default();
            DataAction::SetValues { series, values }
        }
        ChartAction::SetValue => {
            let (series, category) = (series()?, category()?);
            want("value", args.value.is_some(), "the number")?;
            let value = args.value.unwrap_or_default();
            DataAction::SetValue {
                series,
                category,
                value,
            }
        }
        ChartAction::RenameSeries => {
            let series = series()?;
            want("text", args.text.is_some(), "the new name")?;
            DataAction::RenameSeries { series, text: text() }
        }
        ChartAction::RenameCategory => {
            let category = category()?;
            want("text", args.text.is_some(), "the new label")?;
            DataAction::RenameCategories {
                renames: vec![(category, text())],
            }
        }
        _ => shape_action(args, data, read, (lang, words), &series, &category, &want)?,
    };
    let mut notes = Vec::new();
    if let (Some(which), true) = (&category_given, takes_category(args.action)) {
        notes.extend(either_way(&category_names(data), which, category()?));
    }
    Ok((planned, notes))
}

/// The data actions that name one category.
pub(crate) fn takes_category(action: ChartAction) -> bool {
    matches!(
        action,
        ChartAction::SetValue | ChartAction::RenameCategory | ChartAction::RemoveCategory
    )
}

/// The actions that change the data's shape or how it shows, planned.
#[allow(clippy::too_many_arguments)]
fn shape_action(
    args: &EditChart,
    data: &ChartData,
    read: &TryCall,
    (lang, words): (&str, &ChartWords),
    series: &dyn Fn() -> Result<usize, Stop>,
    category: &dyn Fn() -> Result<usize, Stop>,
    want: &dyn Fn(&str, bool, &str) -> Result<(), Stop>,
) -> Result<DataAction, Stop> {
    let text = || args.text.clone().unwrap_or_default();
    Ok(match args.action {
        ChartAction::AddCategory => {
            want("text", args.text.is_some(), "the new category's label")?;
            DataAction::AddCategory {
                text: text(),
                values: args.values.clone(),
            }
        }
        ChartAction::RemoveCategory => DataAction::RemoveCategory { category: category()? },
        ChartAction::AddSeries => {
            want("text", args.text.is_some(), "the new series' name")?;
            DataAction::AddSeries {
                text: text(),
                values: args.values.clone(),
            }
        }
        ChartAction::RemoveSeries => DataAction::RemoveSeries { series: series()? },
        ChartAction::SetLegend => DataAction::SetLegend {
            position: legend_position(args.position, read)?,
        },
        ChartAction::ShowDataLabels | ChartAction::HideDataLabels => {
            let show = args.action == ChartAction::ShowDataLabels;
            let series = args.series.as_ref().map(|_| series()).transpose()?;
            DataAction::DataLabels {
                show,
                series,
                number_format: args.number_format.clone(),
                size: Some(words.look.data_labels),
                lang: lang.to_owned(),
            }
        }
        ChartAction::SetTitle => DataAction::Title {
            axis: None,
            text: args.text.clone(),
            sizes: (words.look.title, words.look.axis_title),
            lang: lang.to_owned(),
        },
        ChartAction::SetAxisTitle => DataAction::Title {
            axis: Some(axis_of(args, data, read, want)?),
            text: args.text.clone(),
            sizes: (words.look.title, words.look.axis_title),
            lang: lang.to_owned(),
        },
        _ => {
            want(
                "value",
                args.value.is_some(),
                "the gap as a whole % of a bar's width, 0-500",
            )?;
            let given = args.value.unwrap_or_default();
            if given.fract() != 0.0 || !given.is_finite() {
                let message = "a gap width is a whole percentage, 0-500";
                let refusal = ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(read.clone()));
                return Err(Stop::Refused(refusal.at("value")));
            }
            #[allow(clippy::cast_possible_truncation)] // whole, and checked 0-500 after
            DataAction::GapWidth { percent: given as i64 }
        }
    })
}

/// `set_axis_title`'s axis: given (`need`: the chart's axes said), `category` or `value`
/// (`_axis_of`), and one the chart has (`axis_title`).
fn axis_of(
    args: &EditChart,
    data: &ChartData,
    read: &TryCall,
    want: &dyn Fn(&str, bool, &str) -> Result<(), Stop>,
) -> Result<&'static str, Stop> {
    let axes: Vec<&str> = data.axis_titles.iter().map(|(name, _)| *name).collect();
    let expected = if axes.is_empty() {
        "the chart has no axes".to_owned()
    } else {
        axes.join(" or ")
    };
    want("axis", args.axis.is_some(), &expected)?;
    let axis = match args.axis {
        Some(ChartAxis::Category) => "category",
        Some(ChartAxis::Value) => "value",
        _ => {
            let message = "axis is 'category' or 'value'";
            let refusal = ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(read.clone()));
            return Err(Stop::Refused(refusal));
        }
    };
    if !axes.contains(&axis) {
        let message = format!("{}: the chart has no {axis} axis", args.target);
        let refusal = ToolError::refusal(Refusal::NotFound, message, WayOut::call(read.clone()));
        return Err(Stop::Refused(refusal));
    }
    Ok(axis)
}

/// `legend_position`: the legend's position as the chart names it (`None`: no legend; the
/// right where none is given); a label position refused.
fn legend_position(given: Option<ChartPosition>, read: &TryCall) -> Result<Option<&'static str>, Stop> {
    Ok(match given.unwrap_or(ChartPosition::Right) {
        ChartPosition::Right => Some("r"),
        ChartPosition::Left => Some("l"),
        ChartPosition::Top => Some("t"),
        ChartPosition::Bottom => Some("b"),
        ChartPosition::None => None,
        other => {
            let message = format!(
                "{} is a label position; a legend is right, left, top, bottom or none",
                other.as_str()
            );
            let refusal = ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(read.clone()));
            return Err(Stop::Refused(refusal.at("position")));
        }
    })
}

/// A chart edit's refusal (`ooxml_chart::edit`'s) as the chart tools word it, for a host
/// whose own edits have no refusal of their own to word it as: an argument the edit cannot
/// take `invalid_arguments` at no field, a form not ported `not_supported`, each reading the
/// chart as the way out; a part missing or unreadable internal.
#[must_use]
pub fn graphic_refusal(error: GraphicError, read: &TryCall) -> ToolError {
    match error {
        GraphicError::Argument(message) => {
            ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(read.clone()))
        }
        GraphicError::Unsupported(what) => ToolError::not_supported(&what, WayOut::call(read.clone())),
        GraphicError::NoPart(_) | GraphicError::Package(_) => {
            ToolError::internal(error.to_string(), "tools-chart:edit_chart")
        }
    }
}
