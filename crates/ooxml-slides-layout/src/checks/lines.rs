//! Owns: a laid-out body's lines as measuring before building states them (pptx-agent 0.1's
//! `_lay_out`: `lines`, `widest` and `insets`, which `ppt_add_shape`'s measure form
//! returns): each line's text, the widest line and the text area's insets, EMU.
//!
//! Must not: measure (the fitting's), or round to points (the tool layer's).

use super::{fit_facts, FitFacts};
use crate::fit::{fit_slide_bodies, Fitting, TextFit};
use crate::resolve::{Layer, ResolvedSlide};
use ooxml_drawingml::layout::{dims, LineContent};
use ooxml_drawingml::units::px_to_emu;

/// A body's lines, laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidLines {
    /// Each line's text, paragraph by paragraph (an empty paragraph's line is `""`).
    pub lines: Vec<String>,
    /// The widest line's advance, EMU, without its bullet or indent.
    pub widest: i64,
    /// The text area's insets, EMU: left, top, right, bottom.
    pub insets: [i64; 4],
}

/// `fit`'s lines (0.1's `_lay_out`): the text each line draws, the widest line and the
/// insets it is laid out within.
#[must_use]
pub fn laid_lines(fit: &TextFit) -> LaidLines {
    let emu = |px: f64| px_to_emu(px).round_ties_even() as i64;
    let mut lines = Vec::new();
    let mut widest = 0.0_f64;
    for column in &fit.layout.columns {
        for line in &column.lines {
            widest = widest.max(line.width);
            lines.push(match &line.content {
                LineContent::Blank => String::new(),
                LineContent::Text { segments, .. } => segments.iter().map(|s| s.text.as_str()).collect(),
            });
        }
    }
    let (width, height) = fit.layout.frame;
    let d = fit
        .layout
        .columns
        .first()
        .map_or_else(|| dims(&fit.layout.body.properties, width, height), |c| c.dims);
    LaidLines {
        lines,
        widest: emu(widest),
        insets: [emu(d.left), emu(d.top), emu(d.right), emu(d.bottom)],
    }
}

/// The fit and lines of the body of the shape at `path` on the slide (resolved as `slide`,
/// fitted with `fitting`); `None` where it has no body laid out.
#[must_use]
pub fn shape_lines(fitting: &Fitting<'_>, slide: &ResolvedSlide, path: &[usize]) -> Option<(FitFacts, LaidLines)> {
    fit_slide_bodies(fitting, slide)
        .iter()
        .find(|t| t.layer == Layer::Slide && t.path == path)
        .map(|fit| (fit_facts(fit, fitting.measure), laid_lines(fit)))
}
