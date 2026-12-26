//! Owns: what `edit_chart`'s `series` and `category` name (ooxml-edit's `resolve_series`,
//! `resolve_category`, `charts/actions.py`): a name first -- whitespace collapsed, then
//! full-width forms and case ignored too -- and a position from 0 only when nothing has that
//! name; a name two share, a name nothing has and a position past the end refused, with the
//! names there are.
//!
//! The loose comparison folds as Python 3.12 does (`fold`: NFKC, then `casefold`,
//! Unicode 15.0); a text holding a character newer than that is left to the host
//! ([`Named::NotSupported`]), as is a name of digits outside ASCII (Python's `isdigit` and
//! `int` disagree on some).
//!
//! Several categories in one call ([`several`]): those found taken, the others told. A number
//! that names a category is that one, said where a position would be another ([`either_way`]).
//!
//! Must not: change the chart.

use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::py_flat;
use ooxml_chart::data::{ChartData, Point};
use ooxml_tools::fold::loose;
use ooxml_tools::{Failure, Refusal, ToolError, TryCall, WayOut};

/// What a `series` or `category` names.
#[derive(Debug)]
pub(crate) enum Named {
    /// Its position.
    At(usize),
    /// Refused, as ooxml-edit refuses it.
    Refused(ToolError),
    /// Left to the host (a character newer than Python's Unicode data).
    NotSupported(&'static str),
}

/// Why an action is not planned: refused, or left to the host.
pub enum Stop {
    /// The call's refusal.
    Refused(ToolError),
    /// A form not supported yet.
    NotSupported(&'static str),
}

impl Stop {
    /// The refusal of the call `args`, a form not supported yet as one too.
    pub(crate) fn refusal(self, args: &crate::EditChart) -> ToolError {
        match self {
            Stop::Refused(error) => error,
            Stop::NotSupported(why) => crate::edit_chart::not_supported(args, why),
        }
    }
}

/// What `which` names among `names` ([`resolve`]), as a position or why not.
pub(crate) fn position(
    names: &[String],
    which: Option<&String>,
    said: (&str, &str, &str),
    read: &TryCall,
) -> Result<usize, Stop> {
    match resolve(names, which.map(String::as_str), said, read) {
        Named::At(at) => Ok(at),
        Named::Refused(error) => Err(Stop::Refused(error)),
        Named::NotSupported(why) => Err(Stop::NotSupported(why)),
    }
}

/// Positions found, each with its place among those given, and what is said.
type FoundSeveral = (Vec<(usize, usize)>, Vec<String>);

/// The positions `given` name among `names`, each with its place in `given`, and what is said
/// of those that name none.
///
/// # Errors
/// The first's refusal where none of them names one.
pub(crate) fn several(
    names: &[String],
    given: &[String],
    said: (&str, &str, &str),
    read: &TryCall,
) -> Result<FoundSeveral, Stop> {
    let (mut found, mut notes, mut first) = (Vec::new(), Vec::new(), None);
    for (k, which) in given.iter().enumerate() {
        match position(names, Some(which), said, read) {
            Ok(at) => {
                notes.extend(either_way(names, which, at));
                found.push((at, k));
            }
            Err(Stop::Refused(error)) => {
                notes.push(format!("{} left out: {}", repr_str(which), error.message()));
                first = first.or(Some(error));
            }
            Err(other) => return Err(other),
        }
    }
    match first {
        Some(error) if found.is_empty() => Err(Stop::Refused(error)),
        _ => Ok((found, notes)),
    }
}

/// What is said where `which`, a number, names the category at `at` by its label and would
/// be another by position.
pub(crate) fn either_way(names: &[String], which: &str, at: usize) -> Option<String> {
    if which.is_empty() || !which.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let position = which.parse::<usize>().ok().filter(|p| *p != at)?;
    let other = names.get(position)?;
    Some(format!(
        "category {which} read as the category labelled {}, at position {at}; position {position} is {}",
        names.get(at).map_or_else(|| repr_str(which), |n| repr_str(n)),
        repr_str(other)
    ))
}

/// The series names a call is matched against: each one's name as Python's `str`, `""` for
/// none.
pub fn series_names(data: &ChartData) -> Vec<String> {
    data.series
        .iter()
        .map(|s| s.name.as_ref().map(Point::text).unwrap_or_default())
        .collect()
}

/// The category labels a call is matched against (`category_labels`): ISO dates for dates
/// kept as serials, else each label as Python's `str` (a blank `"None"`).
pub fn category_names(data: &ChartData) -> Vec<String> {
    let text = |c: &Option<Point>| c.as_ref().map_or_else(|| "None".to_owned(), Point::text);
    match &data.category_dates {
        None => data.categories.iter().map(text).collect(),
        Some(dates) => dates
            .iter()
            .zip(&data.categories)
            .map(|(day, c)| day.clone().unwrap_or_else(|| text(c)))
            .collect(),
    }
}

/// How ooxml-edit refuses a name: a refusal, or `label_not_found` (a failure).
#[derive(Debug, Clone, Copy)]
enum Code {
    Refusal(Refusal),
    Label,
}

/// What `which` names among `names` (`_resolve`): `what` is `series` or `category`,
/// `action` the call's, `hint` what a refusal adds (a date's spelling); a refusal offers the
/// names (its first 50), else `read` (the chart read).
pub(crate) fn resolve(
    names: &[String],
    which: Option<&str>,
    (what, action, hint): (&str, &str, &str),
    read: &TryCall,
) -> Named {
    let refuse = |code: Code, message: String| {
        let way_out = WayOut::names(names.iter().take(50).map(String::as_str))
            .map_or_else(|| WayOut::call(read.clone()), |w| w.and_call(read.clone()));
        let error = match code {
            Code::Refusal(refusal) => ToolError::refusal(refusal, message, way_out),
            Code::Label => ToolError::failure(Failure::LabelNotFound, message).with_way_out(way_out),
        };
        Named::Refused(error.at(what))
    };
    let Some(which) = which else {
        return refuse(
            Code::Refusal(Refusal::InvalidArguments),
            format!("{action} needs {what}: {}", choices(names)),
        );
    };
    let exact = py_flat(which);
    let hits: Vec<usize> = names
        .iter()
        .enumerate()
        .filter(|(_, name)| !name.is_empty() && py_flat(name) == exact)
        .map(|(k, _)| k)
        .collect();
    if let Some(named) = decided(&hits, which, what, &refuse) {
        return named;
    }
    // the loose pass: NFKC and case folded, as Python 3.12 folds
    let not_supported =
        || Named::NotSupported("edit_chart: a series or category named with characters newer than Unicode 15.0");
    let Some(wanted) = loose(&exact) else {
        return not_supported();
    };
    let mut hits = Vec::new();
    for (k, name) in names.iter().enumerate().filter(|(_, name)| !name.is_empty()) {
        match loose(&py_flat(name)) {
            Some(folded) if folded == wanted => hits.push(k),
            Some(_) => {}
            None => return not_supported(),
        }
    }
    if let Some(named) = decided(&hits, which, what, &refuse) {
        return named;
    }
    if !which.is_ascii() && which.chars().all(char::is_numeric) {
        return Named::NotSupported("edit_chart: a series or category named with digits outside ASCII");
    }
    if !which.is_empty() && which.bytes().all(|b| b.is_ascii_digit()) {
        return match which.parse::<usize>() {
            Ok(position) if position < names.len() => Named::At(position),
            _ => refuse(
                Code::Refusal(Refusal::NotFound),
                format!("no {what} {which}; there are {}{hint}", names.len()),
            ),
        };
    }
    refuse(
        Code::Label,
        format!("no {what} {}{hint}; give {}", repr_str(which), choices(names)),
    )
}

/// One hit is the answer; several are refused; none goes on.
fn decided(hits: &[usize], which: &str, what: &str, refuse: &dyn Fn(Code, String) -> Named) -> Option<Named> {
    match hits {
        [] => None,
        [one] => Some(Named::At(*one)),
        _ => {
            let plural = if what == "series" { "series" } else { "categories" };
            let listed: Vec<String> = hits.iter().map(ToString::to_string).collect();
            Some(refuse(
                Code::Label,
                format!(
                    "{} names {} {plural} ({}); give the position instead",
                    repr_str(which),
                    hits.len(),
                    listed.join(", ")
                ),
            ))
        }
    }
}

/// What a refusal offers (`choices`): the names, a long list's first 12 and how many more,
/// and the positions.
pub(crate) fn choices(names: &[String]) -> String {
    if names.is_empty() {
        return "the chart has none".to_owned();
    }
    let shown: Vec<String> = names.iter().take(12).map(|n| repr_str(n)).collect();
    let listed = if names.len() > 12 {
        format!("{} and {} more", shown.join(", "), names.len() - 12)
    } else {
        match shown.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            Some((last, _)) => last.clone(),
            None => String::new(),
        }
    };
    if names.len() == 1 {
        format!("{listed} (or 0)")
    } else {
        format!("{listed} (or a number from 0 to {})", names.len() - 1)
    }
}
