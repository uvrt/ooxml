//! Owns: what a format says about its charts ([`ChartWords`], ooxml-edit's `GraphicHost`
//! fields beside the frame): the look of the chart text it writes new (the application's
//! measured sizes), the application whose Edit Data a warning names, what the package is
//! called in a reason, the key the reply names the chart by, and its summaries.
//!
//! Must not: hold any format's words (each format's tools crate supplies its own).

use ooxml_chart::edit::create::ChartLook;

/// A format's words for its charts, as its hosts supply them.
#[derive(Debug, Clone, Copy)]
pub struct ChartWords {
    /// The application's look: the sizes of chart text written new, a new chart's area.
    pub look: ChartLook,
    /// The application whose Edit Data a warning names (`Word`, `PowerPoint`).
    pub application: &'static str,
    /// What the package is called in a reason (`document`, `deck`).
    pub document: &'static str,
    /// The key a reply names the chart by (`id`, `address`).
    pub key: &'static str,
    /// Where a new chart goes and how its size is given.
    pub placement: Placement,
    /// How a read gives what the embedded workbook holds.
    pub workbook: WorkbookShape,
    /// The summaries of a reply.
    pub summaries: Summaries,
}

/// Where a format places a new chart, and how a call sizes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// In the text, after the target (a document's): `width` sizes it, `box` is refused.
    Inline,
    /// In a frame on the target (a slide's): `box` places and sizes it and is needed,
    /// `width` is refused.
    Boxed,
}

/// How a read gives what a chart's embedded workbook holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkbookShape {
    /// Each value with the reference of its cells (`{"workbook", "sheet", "categories":
    /// {"ref", "values"}, "series": [{"name": {"ref", "value"}, "values": {"ref", "values"}}]}`;
    /// no workbook: `workbook` null, with why under `missing`): ooxml-edit's reader.
    Referenced,
    /// In the shape of the chart's own data (`{"sheet", "categories", "series": [{"name",
    /// "values"}]}`; no workbook: null): pptx-agent's.
    Values,
}

/// Where a new chart goes, as its call placed it: the frame's top left corner (a boxed
/// chart's) and its size, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// The top left corner, where the call gives one.
    pub origin: Option<(f64, f64)>,
    /// The size.
    pub size: (f64, f64),
}

/// How a format sums up a chart call, `{id}` the chart's address.
#[derive(Debug, Clone, Copy)]
pub struct Summaries {
    /// A read: `read(id, series, categories)`.
    pub read: fn(&str, usize, usize) -> String,
    /// A change: `changed(action, id)`.
    pub changed: fn(&str, &str) -> String,
    /// A new chart: `added(chart type, id, where)`, where the block made to hold it, else
    /// the target.
    pub added: fn(&str, &str, &str) -> String,
}
