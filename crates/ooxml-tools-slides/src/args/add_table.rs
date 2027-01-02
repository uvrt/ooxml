//! Owns: `ppt_add_table`'s definition (pptx-agent 0.1.27's; its box optional: decision svg-places-shapes-2026-12-31).
//!
//! Must not: hold a handler.

use super::common::Bounds;
use ooxml_tools::{ReadsWhen, ToolArgs};

/// `ppt_add_table`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_add_table",
    description = include_str!("add_table.md"),
    group = "ppt_objects",
    mutates
)]
pub struct AddTable {
    /// Document id.
    pub doc: String,
    /// Slide, s:256 or $ref.
    #[arg(refs)]
    pub slide: String,
    /// Position and size. Default the content area, for ppt_add_svg to place.
    #[arg(rename = "box")]
    pub box_: Option<Bounds>,
    /// 1-200. Default fits data or from.
    #[arg(minimum = 1, maximum = 200)]
    pub rows: Option<i64>,
    /// 1-50. Default fits data or from.
    #[arg(minimum = 1, maximum = 50, names_as = "from_columns")]
    pub columns: Option<i64>,
    /// Cell texts, row by row; may be shorter than the table.
    #[arg(facts)]
    pub data: Option<Vec<Vec<String>>>,
    /// Or rows of d:<id> or t:<table>.
    #[arg(rename = "from", sources)]
    pub from_: Option<String>,
    /// from's columns, in order. Default all.
    pub from_columns: Option<Vec<String>>,
    /// from's header texts; [] none. Default column names.
    #[arg(facts)]
    pub header: Option<Vec<String>>,
    /// Dates of from as e.g. d mmmm yyyy or dd/mm/yyyy.
    pub date_format: Option<String>,
    /// Table style name or id; describe lists the deck's own.
    pub style: Option<String>,
    /// Text size, points. Default the theme's default_text.
    #[arg(minimum = 1, maximum = 400)]
    pub size: Option<f64>,
    /// Column widths, points.
    #[arg(minimum = 0, maximum = 10000)]
    pub widths: Option<Vec<f64>>,
    /// Ref name for the table.
    #[arg(rename = "ref")]
    pub ref_: Option<String>,
    /// Shape name.
    pub name: Option<String>,
    /// Alt text.
    #[arg(facts)]
    pub alt_text: Option<String>,
    /// Add nothing: row heights, pages of h (0: content area), header repeated.
    pub measure: Option<bool>,
    /// Rows past the page go on new slides after it, same box.
    #[arg(rename = "continue")]
    pub continue_: Option<bool>,
    /// Body rows share box h; else rows hug their text.
    pub fill_box: Option<bool>,
    /// Retry key: a repeat with the same key makes nothing new.
    pub key: Option<String>,
}

/// Its calls that measure (`measure: true`) add nothing.
impl ReadsWhen for AddTable {
    fn reads(&self) -> bool {
        self.measure == Some(true)
    }
}
