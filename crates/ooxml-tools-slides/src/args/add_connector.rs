//! Owns: `ppt_add_connector`'s definition (pptx-agent 0.1.27's, byte-equal).
//!
//! Must not: hold a handler.

use super::common::{End, Line};
use ooxml_tools::{ArgEnum, ToolArgs};

#[allow(missing_docs)]
#[derive(ArgEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddConnectorKind {
    Straight,
    Elbow,
    Curved,
}

/// Part of `ppt_add_connector`'s arguments.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct AddConnectorItem {
    pub kind: AddConnectorKind,
    /// A shape (and side) or a point.
    #[arg(rename = "from")]
    pub from_: End,
    /// A shape (and side) or a point.
    pub to: End,
    /// end=triangle draws an arrow.
    pub line: Option<Line>,
    pub name: Option<String>,
    /// Ref name (a-z, 0-9, _): later arguments write $name.
    #[arg(rename = "ref")]
    pub ref_: Option<String>,
}

/// `ppt_add_connector`'s arguments.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "ppt_add_connector",
    description = include_str!("add_connector.md"),
    group = "ppt_graphics",
    mutates,
    paths_first("slide")
)]
pub struct AddConnector {
    /// Document id.
    pub doc: String,
    /// The connectors.
    pub items: Vec<AddConnectorItem>,
    /// Slide, s:256 or $ref; needed when an end is a point.
    #[arg(refs)]
    pub slide: Option<String>,
    /// Retry key: a repeat with the same key makes nothing new.
    pub key: Option<String>,
}
