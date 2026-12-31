//! Owns: `set_properties`' definition (one schema for every kind, as the shared tool has).
//!
//! Must not: hold a handler.

use ooxml_tools::ToolArgs;

/// One custom property (round 61, #10: workbooks): its name and exactly one typed value;
/// none removes it.
#[allow(missing_docs)]
#[derive(ToolArgs, Debug, Clone, PartialEq)]
pub struct SetPropertiesCustom {
    pub name: String,
    pub text: Option<String>,
    pub number: Option<f64>,
    pub bool: Option<bool>,
    /// YYYY-MM-DD or YYYY-MM-DDThh:mm:ssZ.
    pub date: Option<String>,
}

/// `set_properties`'s arguments, shared by every format.
#[derive(ToolArgs, Debug, Clone, PartialEq)]
#[tool(
    name = "set_properties",
    description = include_str!("set_properties.md"),
    group = "shared_misc",
    mutates
)]
pub struct SetProperties {
    /// Document id.
    pub doc: String,
    /// Title.
    #[arg(facts)]
    pub title: Option<String>,
    /// Author.
    pub author: Option<String>,
    /// Editing language, e.g. en-US.
    pub language: Option<String>,
    /// Subject.
    #[arg(facts)]
    pub subject: Option<String>,
    /// Decks: first remove every property naming people or origin (core, company, manager, custom, thumbnail).
    #[arg(kinds("pptx"))]
    pub clear: Option<bool>,
    /// Workbooks: custom properties set; one with no value removed.
    #[arg(kinds("xlsx"))]
    pub custom: Option<Vec<SetPropertiesCustom>>,
    /// Workbooks: PivotTables refreshed when Excel opens the file (Excel for Windows; Mac keeps the flag); false: not.
    #[arg(kinds("xlsx"))]
    pub refresh_pivots: Option<bool>,
    /// With refresh_pivots: these PivotTables only, by name.
    #[arg(kinds("xlsx"))]
    pub pivots: Option<Vec<String>>,
}

impl SetProperties {
    /// The first argument given that only a workbook takes (`custom`, `refresh_pivots`,
    /// `pivots`): a document's or deck's handler refuses it, with the call without it.
    #[must_use]
    pub fn workbook_only(&self) -> Option<&'static str> {
        [
            ("custom", self.custom.is_some()),
            ("refresh_pivots", self.refresh_pivots.is_some()),
            ("pivots", self.pivots.is_some()),
        ]
        .into_iter()
        .find_map(|(name, given)| given.then_some(name))
    }
}
