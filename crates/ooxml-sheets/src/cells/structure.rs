//! Owns: what a sheet's structure is, as two workbooks are compared by it (xlsx-agent 0.1.43's
//! scan of `mergeCells`, `dataValidations` and `conditionalFormatting`, standard and `x14`):
//! its merged areas, its data validation rules ([`Validation`]) and its conditional formats
//! ([`ConditionalFormat`]), each rule as compared ([`RuleNode`]: less its priority, the format
//! it applies and the ids linking it to its `x14` part).
//!
//! Must not: give a rule's formulas in a message.

use super::{area_of, validations_in, Validation};
use crate::items::{is_main, leading_text, local};
use crate::Area;
use ooxml_base::pystr::{py_int, py_space};
use ooxml_xml::Element;

/// The `x14` namespace of [MS-XLSX].
const NS_X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
/// A rule's attributes compared without: its place among the sheet's rules, the format it
/// applies, the id linking it to its `x14` part.
const LEFT_OUT: [&str; 3] = ["priority", "dxfId", "id"];
/// A rule's children compared without: its extension and an `x14` rule's own format.
const CHILDREN_LEFT_OUT: [&str; 2] = ["extLst", "dxf"];

/// A sheet's structure, in the order of the file.
#[derive(Debug, Clone, Default)]
pub struct SheetStructure {
    /// The merged areas.
    pub merges: Vec<Area>,
    /// The data validation rules, standard and `x14`.
    pub validations: Vec<Validation>,
    /// The conditional formats, standard and `x14`.
    pub formats: Vec<ConditionalFormat>,
}

/// One conditional format: the cells as written (spaces made single) and its rules in priority
/// order, each as compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionalFormat {
    /// The cells as written.
    pub sqref: String,
    /// Whether it is an `x14` one.
    pub x14: bool,
    /// Its rules.
    pub rules: Vec<RuleNode>,
}

/// An element as compared: its local name, its attributes by local name sorted (less those
/// left out), its text stripped, its children (less those left out).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleNode {
    /// Its local name.
    pub name: String,
    /// Its attributes.
    pub attributes: Vec<(String, String)>,
    /// Its text before its first child, stripped.
    pub text: String,
    /// Its children.
    pub children: Vec<RuleNode>,
}

impl RuleNode {
    fn of(element: &Element) -> RuleNode {
        let mut attributes: Vec<(String, String)> = element
            .attributes()
            .iter()
            .filter(|a| !LEFT_OUT.contains(&a.name.local()))
            .map(|a| (a.name.local().to_owned(), a.value.to_string()))
            .collect();
        attributes.sort();
        RuleNode {
            name: local(element).to_owned(),
            attributes,
            text: leading_text(element)
                .unwrap_or_default()
                .trim_matches(py_space)
                .to_owned(),
            children: element
                .child_elements()
                .filter(|c| !CHILDREN_LEFT_OUT.contains(&local(c)))
                .map(|c| RuleNode::of(c))
                .collect(),
        }
    }

    /// Whether it holds a formula's text (`formula`, `xm:f`).
    #[must_use]
    pub fn is_formula(&self) -> bool {
        matches!(self.name.as_str(), "formula" | "f") && !self.text.is_empty()
    }
}

impl SheetStructure {
    /// A child of the sheet's root other than `sheetData`, noted.
    pub(crate) fn note(&mut self, element: &Element) {
        match local(element) {
            "mergeCells" => {
                for merge in element.child_elements().filter(|c| is_main(c, "mergeCell")) {
                    if let Some(area) = merge.attribute(None, "ref").and_then(area_of) {
                        self.merges.push(area);
                    }
                }
            }
            "dataValidations" => validations_in(element, &mut self.validations),
            "extLst" => {
                validations_in(element, &mut self.validations);
                self.formats_in(element);
            }
            _ if is_main(element, "conditionalFormatting") => self.formats.push(format(element, false)),
            _ => {}
        }
    }

    /// The `x14` conditional formats in `element` and below, in document order.
    fn formats_in(&mut self, element: &Element) {
        if element.name().is(Some(NS_X14), "conditionalFormatting") {
            self.formats.push(format(element, true));
            return;
        }
        for child in element.child_elements() {
            self.formats_in(child);
        }
    }
}

/// A conditional format, its rules in priority order (a rule without one last).
fn format(element: &Element, x14: bool) -> ConditionalFormat {
    let mut sqref = element.attribute(None, "sqref").map(str::to_owned);
    let mut rules: Vec<(Option<i64>, RuleNode)> = Vec::new();
    for child in element.child_elements() {
        match local(child) {
            "sqref" => sqref = leading_text(child),
            "cfRule" => rules.push((child.attribute(None, "priority").and_then(py_int), RuleNode::of(child))),
            _ => {}
        }
    }
    rules.sort_by_key(|(priority, _)| (priority.is_none(), priority.unwrap_or(0)));
    ConditionalFormat {
        sqref: sqref
            .unwrap_or_default()
            .split(py_space)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
        x14,
        rules: rules.into_iter().map(|(_, rule)| rule).collect(),
    }
}
