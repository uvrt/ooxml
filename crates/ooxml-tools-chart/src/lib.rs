//! The chart tools (docs/architecture/README.md, section 3 `ooxml-tools-*`; layer 4.2, under
//! each format's tools).
//!
//! Owns: `edit_chart`'s definition ([`EditChart`], its description as a Markdown file
//! beside it) and its handlers over the format whose document holds the chart: a read over
//! a [`GraphicHost`] (the version the call pins), a change over a [`GraphicWriter`] (the
//! call's editor), each a function of the typed arguments and the host; what a chart
//! holds and how it looks as the reply gives it; the data and style actions planned on a
//! chart's data and applied to its parts, its embedded workbook kept in step and its record
//! of where its values came from kept true; a new chart made and finished; and what of an answer
//! its call does not say ([`news()`]).
//!
//! Must not: know a format's model, frames or store (each format's tools crate implements
//! the hosts and registers the tool), hold sessions, or keep state between calls.
#![forbid(unsafe_code)]

mod add;
mod add_plan;
mod args;
mod block;
mod data;
mod dots;
mod edit_chart;
mod from;
mod host;
mod keeper;
mod names;
mod news;
mod read;
mod record;
mod renames;
mod scale;
mod style;
mod words;
mod workbook;

pub use add::ChartEdit;
pub use from::Placing;

pub use args::{
    Blanks, ChartAction, ChartAxis, ChartBox, ChartPosition, ChartType, ConnectorArg, Dash, EditChart, Gridlines,
    Marker, Orientation, Rename, ScaleArg, ScaleKey, SeriesArg, SeriesType, StyleArg, TextPart,
};
pub use data::{ChartDataEdit, DataAction};
pub use edit_chart::{edit_chart, edit_chart_read, graphic_refusal, planned, planner, read_call};
pub use host::{FinishGraphic, Found, Graphic, GraphicHost, GraphicWriter, Inserted, NewGraphic, NoChart, Written};
pub use names::{category_names, series_names, Stop};
pub use news::{news, Seen};
pub use scale::{coloured, coloured_series, scale_points, Colour, PointValue};
pub use style::ChartStyleEdit;
pub use words::{ChartWords, Placed, Placement, Summaries, WorkbookShape};

/// What a chart edit says beside its result, one line each.
pub type Warnings = Vec<String>;
