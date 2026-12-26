//! Owns: `style_by_value`'s definition (ooxml-edit's shared `style_by_value`, byte-equal:
//! its scale's fields described, where `check`'s `scale` describes them once) and which of
//! its calls only read (`preview`).
//!
//! Must not: hold a handler.

use crate::check::{ScaleShow, StepText};
use ooxml_tools::{IntOrStr, ReadsWhen, ToolArgs};

/// One step of a scale.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct StyleStep {
    /// RRGGBB.
    pub fill: String,
    /// Lowest value; the step runs to the next min.
    pub min: Option<f64>,
    /// Highest value; above it, to the next min, no step.
    pub max: Option<f64>,
    /// Or the one value or text it takes.
    pub value: Option<IntOrStr<0>>,
    /// Text colour; auto: white or black, more contrast.
    pub text: Option<StepText>,
    /// Named in its style.
    pub label: Option<String>,
}

/// A scale given once, and the values it styles.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct StyleScale {
    /// Lowest first: each a min, or each a value.
    #[arg(min_items = 1)]
    pub steps: Vec<StyleStep>,
    /// Paragraphs, ranges, shapes, cells; a table's column (/col1); decks: a chart's points, or one series' (/series0); {{d:x/*/y}} written values.
    #[arg(min_items = 1, refs)]
    pub targets: Vec<String>,
    /// Names the styles: Score -> Score 1 Low. Default Step.
    pub name: Option<String>,
    /// label: the text becomes its step's label, the value kept; check flags labels not their value's.
    pub show: Option<ScaleShow>,
}

/// `style_by_value`'s arguments, shared by every format.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "style_by_value",
    description = include_str!("style_by_value.md"),
    group = "shared_misc",
    mutates
)]
pub struct StyleByValue {
    /// Document id.
    pub doc: String,
    /// Steps given once, and the values they style.
    pub scale: StyleScale,
    /// Report each value's step, change nothing.
    pub preview: Option<bool>,
}

impl ReadsWhen for StyleByValue {
    fn reads(&self) -> bool {
        self.preview == Some(true)
    }
}
