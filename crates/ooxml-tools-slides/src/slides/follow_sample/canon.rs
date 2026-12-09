//! Owns: XML compared across slides as pptx-agent 0.1.27's follow compares it (`_canon`):
//! tags, attributes and the text before the first child, a relationship id read as what it
//! points at (so the same picture on two slides is the same), comments and processing
//! instructions passed over.
//!
//! Must not: change XML.

use ooxml_opc::Relationships;
use ooxml_xml::{Element, Node};

/// The relationships' namespace.
pub(super) const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// What a relationship id points at, by id: an external target as written, an internal one
/// as its part.
#[derive(Debug, Clone, Default)]
pub(super) struct Targets(Vec<(String, String)>);

impl Targets {
    /// The targets of `relationships`.
    pub(super) fn of(relationships: &Relationships) -> Targets {
        Targets(
            relationships
                .iter()
                .map(|r| {
                    let target = match (&r.target_part, r.external) {
                        (Some(part), false) => part.clone(),
                        _ => r.target.clone(),
                    };
                    (r.id.clone(), target)
                })
                .collect(),
        )
    }

    fn get(&self, id: &str) -> Option<&str> {
        self.0.iter().find(|(i, _)| i == id).map(|(_, t)| t.as_str())
    }
}

/// An attribute's value as compared: as written, or a relationship's target.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Value {
    Plain(String),
    Rel(String),
}

/// An element as compared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Canon {
    namespace: Option<String>,
    local: String,
    attributes: Vec<((Option<String>, String), Value)>,
    text: String,
    pub(super) children: Vec<Canon>,
}

impl Canon {
    /// Whether this is an element `local`.
    pub(super) fn is(&self, local: &str) -> bool {
        self.local == local
    }
}

/// `element` as compared, its relationship ids read through `targets`.
pub(super) fn canon(element: &Element, targets: &Targets) -> Canon {
    let mut attributes: Vec<((Option<String>, String), Value)> = element
        .attributes()
        .iter()
        .map(|a| {
            let namespace = a.name.namespace().map(str::to_owned);
            let value = if namespace.as_deref() == Some(R) {
                Value::Rel(targets.get(&a.value).unwrap_or(&a.value).to_owned())
            } else {
                Value::Plain(a.value.to_string())
            };
            ((namespace, a.name.local().to_owned()), value)
        })
        .collect();
    attributes.sort();
    let mut text = String::new();
    for node in element.children() {
        match node {
            Node::Text(t) => text.push_str(t),
            _ => break,
        }
    }
    Canon {
        namespace: element.name().namespace().map(str::to_owned),
        local: element.name().local().to_owned(),
        attributes,
        text: text.trim().to_owned(),
        children: element.child_elements().map(|c| canon(c, targets)).collect(),
    }
}

/// Whether `a` (read through `a_targets`) and `b` (through `b_targets`) are alike; two
/// missing elements are.
pub(super) fn same(a: Option<&Element>, a_targets: &Targets, b: Option<&Element>, b_targets: &Targets) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => canon(a, a_targets) == canon(b, b_targets),
        _ => false,
    }
}

/// Whether `element` or anything in it refers to a relationship.
pub(super) fn refers(element: &Element) -> bool {
    element.attributes().iter().any(|a| a.name.namespace() == Some(R)) || element.child_elements().any(|c| refers(c))
}
