//! Owns: what a scale's values are between a host and a format (ooxml-edit's `scales`): the
//! forms of targets that name many values ([`column_target`], [`reference_target`],
//! [`reference_matches`], a chart's series [`series_target`]); one value a format reads at a target ([`ScaleValue`]); and what a
//! host hands a format's `style_by_value` ([`Styled`]: each value's step, chosen by the
//! session's scales before the call, as [`StyleWrite`]s), with the reply around what the
//! format made of them ([`Styled::reply`]: `apply`'s); and a scale a document keeps with what it
//! coloured, read again by what the session hands over ([`KeptScale`], [`ReadsScale`]).
//!
//! Must not: read a scale, choose a value's step (the session does), or read or write a
//! document (each format does).

mod targets;

pub use targets::{column_target, reference_matches, reference_target, series_target};

use crate::Done;
use ooxml_numfmt::Locale;
use serde_json::{Map, Value};

/// One value a format reads at a target (`ScaleValue`): where it is, as written; the target
/// as the scale names it where that named many values (a column, a reference); the step it
/// is styled with now and whether exactly so (else what differs); why it cannot be styled;
/// what a reader is told of its place; the label record kept where it is; the reference it
/// was written from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScaleValue {
    /// Where it is, as the format's tools take it.
    pub target: String,
    /// The value as written.
    pub text: String,
    /// The target as the scale names it, where that named many values.
    pub given: Option<String>,
    /// The step it is styled with now (`None`: none of this scale's).
    pub now: Option<usize>,
    /// Whether it is styled as that step says.
    pub exact: bool,
    /// What is not (`fill FFC000`).
    pub differs: Option<String>,
    /// Why it cannot be styled.
    pub skip: Option<String>,
    /// What a reader is told of its place (`{"page": 3}`).
    pub place: Map<String, Value>,
    /// The label record kept where it is.
    pub kept: Option<Map<String, Value>>,
    /// The reference it was written from.
    pub source: Option<String>,
    /// The chart's point it is, where its target is a chart: a number, not a text.
    pub point: Option<ChartPoint>,
}

/// A chart's value at a target: one point of a series, or a whole series none of whose
/// points can be coloured (no `category`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartPoint {
    /// The series' position, from 0.
    pub series: usize,
    /// The point's position, from 0.
    pub point: usize,
    /// The series' name.
    pub name: String,
    /// The point's category, as the chart's read gives it.
    pub category: Option<String>,
    /// Its number, as a reader sees it (0.85 shown as a percentage is 85).
    pub value: f64,
    /// Whether it is shown as a percentage.
    pub percent: bool,
}

impl ChartPoint {
    /// Its series and category as a reply names them.
    pub fn name_in(&self, entry: &mut Map<String, Value>) {
        entry.insert("series".into(), Value::from(self.name.as_str()));
        if let Some(category) = &self.category {
            entry.insert("category".into(), Value::from(category.as_str()));
        }
    }
}

/// One value to style: its target (a [`ScaleValue::target`]), its step's colours
/// (`RRGGBB`), and for a scale of labels the step's label and the record to keep with it.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleWrite {
    /// Where the value is.
    pub target: String,
    /// The step's fill.
    pub fill: String,
    /// The step's text colour.
    pub text: String,
    /// The label to write in place of the value's text.
    pub label: Option<String>,
    /// The record kept with the label (`label_record`).
    pub record: Option<Map<String, Value>>,
    /// The point of a chart, as `(series, point)`: the target is the chart.
    pub point: Option<(usize, usize)>,
}

/// The warning of a call that has no value to style, though its targets hold some.
pub const NOTHING_TO_CHANGE: &str = "nothing to change: every value is in its step or skipped";

/// What a host hands a format's `style_by_value`: the values to style and whether only to
/// preview them, and the reply's parts the session made (its steps, each target's entry,
/// what was left out of the list, the warnings, the summary).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Styled {
    /// The values to style, in the targets' order.
    pub writes: Vec<StyleWrite>,
    /// The targets, none of them a chart, whose value is in its step already.
    pub right: Vec<String>,
    /// What the document keeps of the scale with what it colours, where its format keeps any
    /// ([`KeptScale`]).
    pub kept: Map<String, Value>,
    /// Whether nothing is written.
    pub preview: bool,
    /// The scale's steps, as a reply lists them.
    pub steps: Vec<Value>,
    /// Each target's entry, as many as a reply lists.
    pub targets: Vec<Value>,
    /// The entries left out of `targets`.
    pub left_out: usize,
    /// The warnings.
    pub warnings: Vec<String>,
    /// The summary.
    pub summary: String,
}

/// A scale a document keeps with what it coloured, read again.
pub trait KeptScale {
    /// Its name, or the one a scale given none goes by.
    fn name(&self) -> &str;
    /// Whether `fill` (`RRGGBB`) is one of its steps'.
    fn gives(&self, fill: &str) -> bool;
    /// Whether `fill` is the one of the step `text`, a value or a step's label, is in.
    fn fits(&self, text: &str, fill: &str, locale: &Locale) -> bool;
}

/// Reads the scale a document keeps ([`Styled::kept`]) by the session's reading of a scale given;
/// `None` where it is none.
pub type ReadsScale = fn(&Map<String, Value>) -> Option<Box<dyn KeptScale>>;

impl Styled {
    /// The reply of a format that wrote [`Styled::writes`] (`made`: what it says it made,
    /// `styles`; nothing where it was not run, nothing to write and no preview): the
    /// targets written as changed.
    #[must_use]
    pub fn reply(&self, made: Map<String, Value>) -> Done {
        let mut data = Map::new();
        data.insert("steps".into(), Value::from(self.steps.clone()));
        data.extend(made);
        data.insert("targets".into(), Value::from(self.targets.clone()));
        if self.left_out > 0 {
            data.insert("left_out".into(), Value::from(self.left_out));
        }
        let mut done = Done::new(self.summary.clone());
        if !self.preview {
            for write in &self.writes {
                if !done.changed.contains(&write.target) {
                    done.changed.push(write.target.clone());
                }
            }
        }
        done.data = Some(Value::Object(data).into());
        done.warnings.clone_from(&self.warnings);
        done
    }

    /// Whether the format writes (or previews) anything: 0.1 runs no writer otherwise.
    #[must_use]
    pub fn runs_writer(&self) -> bool {
        self.preview || !self.writes.is_empty()
    }
}
