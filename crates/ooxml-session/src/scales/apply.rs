//! Owns: `style_by_value`'s choice for every format (ooxml-edit's `scales.apply` and
//! `label_record`, ported exactly): each value read again -- its step from its text, or for a
//! scale of labels from the label it shows and the record kept with it -- the values not in
//! their step to be styled (with the record a label keeps), the others listed as unchanged or
//! skipped with why; the reply's steps, entries, warnings and summary ([`styled`]).
//!
//! Must not: read or write a document (its format reads the values and writes the steps).

use super::report::{label_right, read, Held, Reading, ScaleEnv};
use super::{Scale, Step};
use ooxml_tools::scales::{ScaleValue, StyleWrite, Styled, NOTHING_TO_CHANGE};
use serde_json::{Map, Value};

/// Entries a reply lists.
pub const LISTED: usize = 40;

/// What a document keeps with a step's label written in place of a value (`label_record`; the
/// format adds where): the label, the value it stands for, the reference it came from, the
/// scale's name and the step's number.
fn label_record(scale: &Scale, step: &Step, value: Option<&Held>, source: Option<&str>) -> Map<String, Value> {
    let plain = match value {
        Some(Held::Number(n)) if n.fract() == 0.0 && n.abs() < 9.007_199_254_740_992e15 =>
        {
            #[allow(clippy::cast_possible_truncation)]
            Value::from(*n as i64)
        }
        Some(Held::Number(n)) => Value::from(*n),
        Some(Held::Text(text)) => Value::from(text.as_str()),
        None => Value::Null,
    };
    let mut out = Map::new();
    out.insert("label".into(), step.label.clone().map_or(Value::Null, Value::from));
    out.insert("value".into(), plain);
    if let Some(source) = source.filter(|s| !s.is_empty()) {
        out.insert("source".into(), Value::from(source));
    }
    out.insert("scale".into(), Value::from(scale.name.as_str()));
    out.insert("step".into(), Value::from(step.n()));
    out
}

/// A step as a reply lists it (`Step.brief`).
fn brief(step: &Step) -> Value {
    let mut out = Map::new();
    out.insert("step".into(), Value::from(step.n()));
    if let Some(label) = step.label.as_deref().filter(|l| !l.is_empty()) {
        out.insert("label".into(), Value::from(label));
    }
    out.insert("fill".into(), Value::from(step.fill.as_str()));
    out.insert("text".into(), Value::from(step.text.as_str()));
    out.insert("contrast".into(), Value::from(step.contrast));
    Value::Object(out)
}

/// A value's entry: its target, and the scale's target it came from (`_entry`).
fn entry_of(value: &ScaleValue) -> Map<String, Value> {
    let mut out = Map::new();
    out.insert("target".into(), Value::from(value.target.as_str()));
    if let Some(given) = value.given.as_deref().filter(|g| !g.is_empty() && *g != value.target) {
        out.insert("from".into(), Value::from(given));
    }
    if let Some(point) = &value.point {
        point.name_in(&mut out);
    }
    out
}

fn with(mut entry: Map<String, Value>, key: &str, value: Value) -> Value {
    entry.insert(key.into(), value);
    Value::Object(entry)
}

/// The charts' points not coloured, chart by chart, each with why: said whole beside the
/// entries, which a long chart's cap cuts.
#[derive(Default)]
struct Uncoloured(Vec<(String, Vec<String>)>);

impl Uncoloured {
    fn add(&mut self, value: &ScaleValue, why: &str) {
        let Some(point) = &value.point else { return };
        let said = match &point.category {
            Some(category) => format!("{}, {category} ({why})", point.name),
            None => format!("all of {} ({why})", point.name),
        };
        match self.0.iter_mut().find(|(chart, _)| *chart == value.target) {
            Some((_, points)) => points.push(said),
            None => self.0.push((value.target.clone(), vec![said])),
        }
    }

    fn said(&self) -> impl Iterator<Item = String> + '_ {
        self.0.iter().map(|(chart, points)| {
            let listed = points.iter().take(LISTED).cloned().collect::<Vec<_>>().join("; ");
            let more = match points.len().saturating_sub(LISTED) {
                0 => String::new(),
                more => format!("; and {more} more"),
            };
            format!("{chart}: not coloured: {listed}{more}")
        })
    }
}

/// The reply's warnings (the scale's notes once each, then why nothing is written) and its
/// summary, of `written` values to write, `unchanged` and `skipped` ones.
fn closing(
    scale: &Scale,
    no_values: bool,
    written: usize,
    (unchanged, skipped): (usize, usize),
    preview: bool,
) -> (Vec<String>, String) {
    let mut warnings: Vec<String> = Vec::new();
    for note in &scale.notes {
        if !warnings.contains(note) {
            warnings.push(note.clone());
        }
    }
    if written == 0 {
        warnings.push(if no_values {
            "the targets hold no values".to_owned()
        } else {
            NOTHING_TO_CHANGE.to_owned()
        });
    }
    let verb = match (scale.labels, preview) {
        (true, true) => "would label",
        (true, false) => "labelled",
        (false, true) => "would style",
        (false, false) => "styled",
    };
    let summary = format!(
        "{}: {verb} {written} value(s), {unchanged} already in their step, {skipped} skipped",
        scale.name
    );
    (warnings, summary)
}

fn recorded(reading: &Reading<'_>) -> Value {
    Value::from(format!(
        "{} not read now ({}): the value recorded",
        reading.source.as_deref().unwrap_or("None"),
        reading.unread.as_deref().unwrap_or("None")
    ))
}

/// `style_by_value`'s choice for `scale` of the values its format read (`apply`, all but the
/// writing): what to write, and the reply's parts; `preview` writes nothing.
#[must_use]
pub fn styled(env: &dyn ScaleEnv, scale: &Scale, values: &[ScaleValue], preview: bool) -> Styled {
    let mut writes = Vec::new();
    let mut right = Vec::new();
    let mut entries: Vec<Value> = Vec::new();
    let mut uncoloured = Uncoloured::default();
    let (mut unchanged, mut skipped) = (0, 0);
    for value in values {
        let mut entry = entry_of(value);
        if let Some(skip) = &value.skip {
            uncoloured.add(value, skip);
            entries.push(with(entry, "skipped", Value::from(skip.as_str())));
            skipped += 1;
            continue;
        }
        let reading: Reading<'_> = read(env, scale, value);
        entry.insert("value".into(), Value::from(reading.said.as_str()));
        if scale.labels && reading.label {
            entry.insert("shows".into(), Value::from(value.text.as_str()));
        }
        if reading.recorded {
            entry.insert("recorded".into(), recorded(&reading));
        }
        let Some(step) = reading.step else {
            uncoloured.add(value, reading.why.as_deref().unwrap_or_default());
            let why = reading.why.clone().map_or(Value::Null, Value::from);
            entries.push(with(entry, "skipped", why));
            skipped += 1;
            continue;
        };
        entry.insert("step".into(), Value::from(step.n()));
        if scale.labels {
            entry.insert("label".into(), step.label.clone().map_or(Value::Null, Value::from));
        }
        let text_right = !scale.labels || label_right(value, &reading, step);
        if value.now == Some(step.index) && value.exact && text_right {
            entries.push(with(entry, "unchanged", Value::Bool(true)));
            unchanged += 1;
            right.extend(value.point.is_none().then(|| value.target.clone()));
            continue;
        }
        match (value.now, &value.differs) {
            (Some(now), _) if now != step.index => {
                entry.insert("was".into(), Value::from(now + 1));
            }
            (_, Some(differs)) => {
                entry.insert("was".into(), Value::from(differs.as_str()));
            }
            _ => {}
        }
        if let Some(changed) = &reading.changed {
            entry.insert("changed".into(), Value::from(changed.as_str()));
        }
        let record = scale
            .labels
            .then(|| label_record(scale, step, reading.value.as_ref(), reading.source.as_deref()));
        entries.push(Value::Object(entry));
        writes.push(StyleWrite {
            target: value.target.clone(),
            fill: step.fill.clone(),
            text: step.text.clone(),
            label: if scale.labels { step.label.clone() } else { None },
            record,
            point: value.point.as_ref().map(|p| (p.series, p.point)),
        });
    }
    let (mut warnings, summary) = closing(scale, values.is_empty(), writes.len(), (unchanged, skipped), preview);
    warnings.extend(uncoloured.said());
    let left_out = entries.len().saturating_sub(LISTED);
    entries.truncate(LISTED);
    Styled {
        writes,
        right,
        kept: super::kept::record(scale),
        preview,
        steps: scale.steps.iter().map(brief).collect(),
        targets: entries,
        left_out,
        warnings,
        summary,
    }
}
