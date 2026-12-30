//! Owns: a chart laid out in its frame and lowered to drawable elements (`chart/layout.py`):
//! the measured constants ([`consts`]), chart text measurement ([`text`]), number writing
//! ([`numbers`]), value axis scales ([`scale`]), the 3-D scene ([`three_d`]), path data
//! ([`paths`]), what the layout reads off the chart's text and axes ([`sources`]), the data
//! it reports ([`data`]), and the builder that does the laying out (its entry point, [`lay_out`]).
//!
//! What Word and PowerPoint both read off a chart part before laying it out is in [`office`].
//!
//! Must not: write SVG (a scene renderer draws the elements), or resolve a theme.

mod builder;
#[cfg(test)]
mod combined_tests;
pub mod consts;
pub mod data;
#[cfg(test)]
mod dot_chart_tests;
#[cfg(test)]
mod far_axis_tests;
pub mod lines;
#[cfg(test)]
mod name_spaces_tests;
#[cfg(test)]
mod names_tests;
#[cfg(test)]
mod negative_tests;
#[cfg(test)]
mod numbers_tests;
pub mod office;
pub mod parts;
pub mod paths;
#[cfg(test)]
mod point_look_tests;
#[cfg(test)]
mod powerpoint_tests;
pub mod scale;
pub mod sources;
pub mod text;
pub mod three_d;
#[cfg(test)]
mod ticks_tests;
mod title_lines;

pub use builder::{chart_text_body, ChartInput, ChartStyle, Crowded, Laid, Resolve};
pub use data::{AxisScale, ChartData, ChartSeries};
pub use office::{has_chart_style, office_2007, stated_text_size, style_number, title_defaults};

use crate::model::{flat_chart_kind, Chart, Plot};
use consts::{ACCENT_KEYS, DRAWABLE_CHART_KINDS};
use ooxml_drawingml::drawable::Colour;

/// The plots the layout can draw, in document order.
pub fn drawable_plots(chart: &Chart) -> Vec<&Plot> {
    chart
        .plots
        .iter()
        .filter(|p| DRAWABLE_CHART_KINDS.contains(&flat_chart_kind(&p.kind)))
        .collect()
}

/// The accents a theme resolves, in order (those that resolve).
pub fn accent_colours(resolve: impl Fn(&str) -> Option<Colour>) -> Vec<Colour> {
    ACCENT_KEYS.iter().filter_map(|key| resolve(key)).collect()
}

/// The names Office 2007 and older gave themselves (`Application`), as Office knows them: "Microsoft
/// Word" and "Microsoft Office Excel" are not among them.
const OFFICE_2007_NAMES: [&str; 7] = [
    "Microsoft Office PowerPoint",
    "Microsoft Macintosh PowerPoint",
    "Microsoft PowerPoint",
    "Microsoft Office Word",
    "Microsoft Macintosh Word",
    "Microsoft Excel",
    "Microsoft Macintosh Excel",
];

/// Whether a file was written by Office 2007 or older, whose charts leave out what later ones
/// state: its `Application` is an Office program and its `AppVersion` at most 12. A file that says
/// neither, or was written by another program, is read as a later one's (chart-negative-2026-12-28).
pub fn written_by_office_2007(application: Option<&str>, app_version: Option<&str>) -> bool {
    let major = app_version.and_then(|v| ooxml_base::pystr::py_strip(v).split('.').next()?.parse::<u32>().ok());
    application.is_some_and(|name| OFFICE_2007_NAMES.contains(&name)) && major.is_some_and(|major| major <= 12)
}

/// One chart laid out.
pub fn lay_out(input: &ChartInput<'_>) -> Laid {
    builder::Builder::new(input).build()
}
