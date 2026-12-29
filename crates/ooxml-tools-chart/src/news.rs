//! Owns: what `edit_chart` answers that its call does not say (`ooxml_tools::news`), for a deck's
//! batch, which hands the chart as the edit found it and as it left it ([`Seen`]): the values a
//! source gave ([`placed`]); what the chart calls a series or a category the call named by number or
//! in other letters ([`matched`]); what the library made of the call where it had a choice ([`made`]);
//! and what else changed: labels, or a place on the second value axis, that a series took or lost
//! ([`beside`]).
//!
//! Must not: change a chart, or tell what the call states: a text, a value, a position.

use crate::edit_chart::{read_call, takes_category};
use crate::names::{category_names, position, series_names};
use crate::{ChartAction as Action, EditChart};
use ooxml_base::pystr::py_flat;
use ooxml_chart::data::{chart_data, labelled, point_labels, second_axis, series_elements, ChartData};
use ooxml_tools::news::News;
use ooxml_tools::pyfmt::str_of;
use ooxml_tools::{ArgEnum, Data, Done};
use ooxml_xml::Element;
use serde_json::{Map, Value};
use std::sync::Arc;

/// The chart part an edit changed.
#[derive(Debug, Clone)]
pub struct Seen {
    /// As the edit found it.
    pub before: Arc<Element>,
    /// As it left it.
    pub after: Arc<Element>,
}

/// Fields of a call's arguments or its data, by name.
type Fields = Map<String, Value>;

/// The news of a call in its answer `done`: `args`, its arguments, are `given` so; `seen` is the chart
/// it changed, `None` for a new one.
#[must_use]
pub fn news(args: &EditChart, given: &Fields, seen: Option<&Seen>, done: &Done) -> News {
    let news = News::made(&done.created);
    let answer = done.data.as_ref().map(Data::to_value).unwrap_or_default();
    if args.action == Action::Add && args.from.is_some() {
        return news.of(&answer, &["categories", "series", "blank_points"]);
    }
    let was = seen.and_then(|seen| chart_data(&seen.before).ok());
    let (Some(seen), Some(was)) = (seen, was) else {
        return news;
    };
    let told = [
        matched(args, &was),
        placed(args, &was, &answer),
        made(args, given, &was, &answer),
        beside(args, seen),
    ];
    let told = told.into_iter().flatten();
    told.fold(news, |news, (field, value)| news.with(&field, value))
}

/// `field` with what is `within` it, unless that is nothing.
fn only(field: &str, within: Fields) -> Fields {
    let told = (!within.is_empty()).then(|| (field.to_owned(), Value::Object(within)));
    told.into_iter().collect()
}

/// The series the call names, by its place and its name in the chart as it was.
fn series_of(args: &EditChart, was: &ChartData) -> Option<(usize, String)> {
    let names = series_names(was);
    let at = place(args, "series", &names, &args.series_named()?)?;
    Some((at, names.get(at)?.clone()))
}

fn place(args: &EditChart, what: &str, names: &[String], given: &String) -> Option<usize> {
    position(names, Some(given), (what, args.action.as_str(), ""), &read_call(args)).ok()
}

/// The categories the call names, each as it does.
fn categories(args: &EditChart) -> Vec<String> {
    let points = args.action == Action::FormatPoint;
    let one = args.category_named().filter(|_| points || takes_category(args.action));
    let several = args.categories_named().filter(|_| points).unwrap_or_default();
    let renames = args.renames.iter().flatten().map(|rename| rename.category.clone());
    let renames = renames.filter(|_| args.action == Action::RenameCategory);
    one.into_iter().chain(several).chain(renames).collect()
}

/// `matched`: what the chart calls the series and the categories the call names otherwise
/// (`{"category 3": "August"}`).
fn matched(args: &EditChart, was: &ChartData) -> Fields {
    let (series, names) = (series_names(was), category_names(was));
    let given = args.series_named().map(|given| ("series", &series, given));
    let given = given
        .into_iter()
        .chain(categories(args).into_iter().map(|given| ("category", &names, given)));
    let otherwise = |(what, names, given): (&str, &Vec<String>, String)| {
        let name = names.get(place(args, what, names, &given)?)?;
        let other = !name.is_empty() && py_flat(&given) != py_flat(name);
        other.then(|| (format!("{what} {given}"), Value::from(name.as_str())))
    };
    only("matched", given.filter_map(otherwise).collect())
}

/// What a source gave: the series' values in the chart's order, its name where the call gave none,
/// and which of the source's rows are blank.
fn placed(args: &EditChart, was: &ChartData, answer: &Value) -> Fields {
    let new = args.action == Action::AddSeries;
    let at = if new {
        Some(was.series.len())
    } else {
        series_of(args, was).map(|(at, _)| at)
    };
    let series = at.and_then(|at| answer.get("series")?.get(at));
    let Some(series) = series.filter(|_| args.from.is_some()) else {
        return Fields::new();
    };
    let told: &[&str] = if new && args.text.is_none() {
        &["name", "values"]
    } else {
        &["values"]
    };
    let told = told
        .iter()
        .filter_map(|field| Some(((*field).to_owned(), series.get(*field)?.clone())));
    let mut out: Fields = told.collect();
    let name = series.get("name").map(str_of).unwrap_or_default();
    let blank = answer.get("blank_points").and_then(|all| all.get(&name)).cloned();
    out.append(&mut only(
        "blank_points",
        blank.map(|rows| (name, rows)).into_iter().collect(),
    ));
    out
}

/// What the library made of what the call asks, where it had a choice: the end of an axis left out,
/// the format of labels given none, the look of a series drawn as another kind, a colour the chart
/// writes otherwise, the points that kept their own.
fn made(args: &EditChart, given: &Fields, was: &ChartData, answer: &Value) -> Fields {
    let part = |of: &str| given.get(of).and_then(Value::as_object).cloned().unwrap_or_default();
    let format = |of: &str| {
        let format = answer.get("number_formats").and_then(|formats| formats.get(of));
        let format = format.map(|format| (of.to_owned(), format.clone()));
        only("number_formats", format.into_iter().collect())
    };
    match args.action {
        Action::SetAxisScale => {
            let (scale, axis) = (part("scale"), args.axis.map_or("value", ArgEnum::as_str));
            let now = answer.get("scales").and_then(|scales| scales.get(axis));
            let mut out = only(
                "scales",
                only(axis, now.map(|now| left_out(&scale, now)).unwrap_or_default()),
            );
            if auto(&scale, "number_format") && matches!(axis, "value" | "y") {
                out.append(&mut format("value_axis"));
            }
            out
        }
        Action::ShowDataLabels if args.number_format.is_none() => format("data_labels"),
        Action::FormatSeries | Action::FormatPoint | Action::SetSeriesType => {
            let mut style = part("style");
            // (the line of dots is the one to them, no part of their look)
            style.retain(|field, _| {
                answer.get("connector").is_none() || !["line", "line_width", "dash"].contains(&&**field)
            });
            let name = series_of(args, was).map(|(_, name)| name).unwrap_or_default();
            let now = answer
                .get("series_format")
                .and_then(|looks| looks.get(&name)?.as_object());
            let look = now.map(|now| look(args, &style, was, now)).unwrap_or_default();
            only("series_format", only(&name, look))
        }
        _ => Fields::new(),
    }
}

/// Whether the call makes the `key` of its `scale` automatic.
fn auto(scale: &Fields, key: &str) -> bool {
    let keys = scale.get("auto").and_then(Value::as_array);
    keys.is_some_and(|keys| keys.iter().any(|named| named == key))
}

/// Of a `scale` that gives an end of an axis: the other end where it leaves that out (null: automatic),
/// and the units it leaves as they were fixed before; `now`: the axis as it is.
fn left_out(scale: &Fields, now: &Value) -> Fields {
    let given = |key: &str| scale.get(key).is_some_and(|value| !value.is_null()) || auto(scale, key);
    let fields = [
        ("min", "minimum"),
        ("max", "maximum"),
        ("major_unit", "major_unit"),
        ("minor_unit", "minor_unit"),
    ];
    let left = fields
        .iter()
        .filter(|(key, _)| !given(key) && (given("min") || given("max")));
    let left = left.map(|(_, field)| ((*field).to_owned(), now.get(field).cloned().unwrap_or_default()));
    left.filter(|(field, value)| !field.ends_with("unit") || !value.is_null())
        .collect()
}

/// Of the look `now` of the series the call names: all of it where the series is drawn as another
/// kind; else what the chart has otherwise than the call's `style` gives it, of the series or of the
/// points it names, and of a series' own points what they kept.
fn look(args: &EditChart, style: &Fields, was: &ChartData, now: &Fields) -> Fields {
    if args.action == Action::SetSeriesType {
        let own = now.iter().filter(|(field, _)| *field != "points");
        return own.map(|(field, value)| (field.clone(), value.clone())).collect();
    }
    let unlike = |look: &Fields| -> Fields {
        let is = look
            .iter()
            .filter(|(field, is)| style.get(*field).is_some_and(|given| !as_given(given, is)));
        is.map(|(field, value)| (field.clone(), value.clone())).collect()
    };
    let names = category_names(was);
    let named: Vec<usize> = categories(args)
        .iter()
        .filter_map(|given| place(args, "category", &names, given))
        .collect();
    let series = args.action == Action::FormatSeries;
    let points = now.get("points").and_then(Value::as_object).into_iter().flatten();
    let points = points.filter(|(at, _)| series || at.parse().is_ok_and(|at| named.contains(&at)));
    let points = points.filter_map(|(at, look)| only(at, unlike(look.as_object()?)).into_iter().next());
    let mut out = if series { unlike(now) } else { Fields::new() };
    out.append(&mut only("points", points.collect()));
    out
}

/// Whether the chart has `is` where the call gave `given`: a colour written with or without its `#`
/// and in any letters is the same, `none` is no colour, a width is rounded; null gives nothing.
fn as_given(given: &Value, is: &Value) -> bool {
    let plain = |text: &str| py_flat(text.trim().trim_start_matches('#')).to_lowercase();
    match (given, is) {
        (Value::Null, _) => true,
        (Value::String(given), Value::String(is)) => plain(given) == plain(is),
        (Value::String(given), _) => plain(given) == "none" && is.is_null(),
        _ => given
            .as_f64()
            .zip(is.as_f64())
            .is_some_and(|(given, is)| (given - is).abs() < 0.01),
    }
}

/// What the series of the chart `root` have that an edit may take or give them, by their names: a
/// place on the second value axis, labels, and texts of their points' own.
fn held(root: &Arc<Element>) -> [(&'static str, Vec<String>); 3] {
    let root = crate::dots::seen(root);
    let names = chart_data(&root).map(|data| series_names(&data)).unwrap_or_default();
    let those = |so: Vec<bool>| -> Vec<String> {
        names
            .iter()
            .zip(so)
            .filter(|(_, so)| *so)
            .map(|(name, _)| name.clone())
            .collect()
    };
    let texts = |ser: &Element| point_labels(ser).is_ok_and(|texts| texts.iter().any(Option::is_some));
    let texts = series_elements(&root).into_iter().map(texts).collect();
    [
        ("second_axis", those(second_axis(&root))),
        ("data_labels", those(labelled(&root))),
        ("point_labels", those(texts)),
    ]
}

/// What series took beside what the call asks (`{"second_axis": ["East"]}`), and what they lost with
/// it (`gone`).
fn beside(args: &EditChart, seen: &Seen) -> Fields {
    let asked = |field: &str| match args.action {
        // (the same series by another name, or gone itself)
        Action::RenameSeries | Action::RemoveSeries | Action::SetPointLabels => true,
        Action::ShowDataLabels | Action::HideDataLabels => field == "data_labels",
        Action::SetSeriesType => field == "second_axis" && args.secondary == Some(true),
        _ => false,
    };
    let (mut out, mut gone) = (Fields::new(), Fields::new());
    for ((field, was), (_, is)) in held(&seen.before).into_iter().zip(held(&seen.after)) {
        let only = |these: &[String], those: &[String]| -> Vec<String> {
            these.iter().filter(|name| !those.contains(name)).cloned().collect()
        };
        for (side, names) in [(&mut out, only(&is, &was)), (&mut gone, only(&was, &is))] {
            if !names.is_empty() && !asked(field) {
                side.insert(field.to_owned(), Value::from(names));
            }
        }
    }
    out.append(&mut only("gone", gone));
    out
}

#[cfg(test)]
#[path = "news_tests.rs"]
mod tests;
