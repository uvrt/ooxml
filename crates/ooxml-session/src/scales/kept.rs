//! Owns: a scale as a document keeps it with what it coloured ([`record`]): its name, where it was
//! given one, and its steps, each with its fill and what it takes, in the words the scale is given
//! in; and that record read again ([`read_kept`]), by the same reading as a scale given, to tell
//! whether a value has its step's fill.
//!
//! Must not: read or write a document (its format keeps the record).

use super::{parse, Scale, Step, DEFAULT_NAME};
use ooxml_numfmt::Locale;
use ooxml_tools::scales::KeptScale;
use ooxml_tools::{TryCall, WayOut};
use serde_json::{json, Map, Value};

/// A whole number as one.
fn number(value: f64) -> Value {
    #[allow(clippy::cast_possible_truncation, reason = "whole, and far below 2^53")]
    match value.fract() == 0.0 && value.abs() < 1e15 {
        true => Value::from(value as i64),
        false => Value::from(value),
    }
}

/// What a document keeps of `scale`.
pub(super) fn record(scale: &Scale) -> Map<String, Value> {
    let step = |step: &Step| {
        let mut out = Map::new();
        out.insert("fill".into(), json!(step.fill));
        for (name, bound) in [("min", step.min), ("max", step.max)] {
            out.extend(bound.map(|bound| (name.to_owned(), number(bound))));
        }
        out.extend(step.value.as_ref().map(|value| ("value".to_owned(), json!(value))));
        // (else a label says nothing of a value)
        let label = step.label.as_ref().filter(|_| scale.labels);
        out.extend(label.map(|label| ("label".to_owned(), json!(label))));
        Value::Object(out)
    };
    let mut out = Map::new();
    if scale.name != DEFAULT_NAME {
        out.insert("name".into(), json!(scale.name));
    }
    out.insert("steps".into(), scale.steps.iter().map(step).collect());
    if scale.labels {
        out.insert("show".into(), json!("label"));
    }
    out
}

impl KeptScale for Scale {
    fn name(&self) -> &str {
        &self.name
    }

    fn gives(&self, fill: &str) -> bool {
        self.steps.iter().any(|step| step.fill == fill)
    }

    fn fits(&self, text: &str, fill: &str, locale: &Locale) -> bool {
        let labelled = self.labels.then(|| self.step_of_label(text)).flatten();
        let step = labelled.or_else(|| self.due(text, locale).ok());
        step.is_some_and(|step| step.fill == fill)
    }
}

/// The scale `record` keeps; `None` where it is none that can be read.
#[must_use]
pub fn read_kept(record: &Map<String, Value>) -> Option<Box<dyn KeptScale>> {
    let mut given = record.clone();
    // (a scale is read with its targets; what it coloured is where the record is)
    given.insert("targets".into(), json!(["kept"]));
    let nowhere = WayOut::call(TryCall {
        tool: super::TOOL.to_owned(),
        arguments: Map::new(),
        fill: Vec::new(),
    });
    let scale = parse(&Value::Object(given), &nowhere).ok()?;
    Some(Box::new(scale))
}
