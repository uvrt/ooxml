//! Owns: a layout node's constraints (`dgm:constrLst`) and rules (`dgm:ruleLst`) read as data:
//! what each sets (`type`), on which nodes (`for`, `forName`, `ptType`), from what (`refType`
//! of `refFor`, `refForName`, `refPtType`, times `fact`, or `val`), and how (`op`); and how a
//! rule relaxes a value when the content does not fit (towards `val`, by `fact`, up to `max`).
//!
//! Must not: evaluate a constraint or apply a rule ([`super::geometry`]).

use super::definition::{point_filter, PointFilter};
use ooxml_xml::view::{attr, elements, local};
use ooxml_xml::Element;

/// Which nodes a constraint or rule sets, or a reference reads, from the node that states it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    /// `self`.
    Itself,
    /// `ch`: its child layout nodes.
    Children,
    /// `des`: every layout node below it.
    Descendants,
}

/// The nodes a constraint, rule or reference names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// Where they are.
    pub relation: Relation,
    /// Their layout node's name (`forName`, `refForName`; `None`: any).
    pub name: Option<String>,
    /// The kind of data point they present (`ptType`, `refPtType`).
    pub point_type: PointFilter,
}

/// How a constraint combines with what the nodes already hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// `none`: it sets the value.
    Set,
    /// `equ`: it sets the value, and every node it names ends with the same one.
    Equal,
    /// `gte`: the value is at least this.
    AtLeast,
    /// `lte`: the value is at most this.
    AtMost,
}

/// One `dgm:constr`.
#[derive(Debug, Clone, PartialEq)]
pub struct Constraint {
    /// What it sets (`type`: `w`, `h`, `primFontSz`, `tMarg` ...).
    pub kind: String,
    /// The nodes it sets.
    pub target: Target,
    /// What it reads: `(refType, its nodes)`; `None`: `val`.
    pub reference: Option<(String, Target)>,
    /// How it sets.
    pub op: Op,
    /// `val` (`INF`: infinity).
    pub value: f64,
    /// `fact`.
    pub factor: f64,
    /// It states neither `val` nor `refType`.
    pub bare: bool,
}

/// One `dgm:rule`.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// What it relaxes (`type`).
    pub kind: String,
    /// The nodes it relaxes.
    pub target: Target,
    /// How far (`val`; `INF`: without end; NaN: none stated).
    pub value: f64,
    /// By what factor (`fact`; NaN: none stated).
    pub factor: f64,
    /// Its bound (`max`; NaN: none stated).
    pub max: f64,
}

/// A number as a constraint writes it: `INF`, `NaN` or a decimal.
fn number(element: &Element, name: &str, default: f64) -> f64 {
    match attr(element, name).map(str::trim) {
        None | Some("") => default,
        Some("INF") => f64::INFINITY,
        Some("-INF") => f64::NEG_INFINITY,
        Some("NaN") => f64::NAN,
        Some(v) => v.parse().unwrap_or(default),
    }
}

fn relation(value: Option<&str>) -> Relation {
    match value {
        Some("ch") => Relation::Children,
        Some("des") => Relation::Descendants,
        _ => Relation::Itself,
    }
}

fn target(element: &Element, relation_name: &str, name: &str, point_type: &str) -> Target {
    Target {
        relation: relation(attr(element, relation_name)),
        name: attr(element, name).filter(|n| !n.is_empty()).map(str::to_owned),
        point_type: attr(element, point_type).map_or(PointFilter::All, point_filter),
    }
}

/// The constraints of a `dgm:constrLst`, in order.
#[must_use]
pub fn constraints(list: &Element) -> Vec<Constraint> {
    elements(list)
        .filter(|e| local(e) == "constr")
        .map(|e| Constraint {
            kind: attr(e, "type").unwrap_or_default().to_owned(),
            target: target(e, "for", "forName", "ptType"),
            reference: attr(e, "refType")
                .filter(|r| !r.is_empty() && *r != "none")
                .map(|r| (r.to_owned(), target(e, "refFor", "refForName", "refPtType"))),
            op: match attr(e, "op") {
                Some("equ") => Op::Equal,
                Some("gte") => Op::AtLeast,
                Some("lte") => Op::AtMost,
                _ => Op::Set,
            },
            value: number(e, "val", 0.0),
            factor: number(e, "fact", 1.0),
            bare: attr(e, "val").is_none() && attr(e, "refType").is_none_or(|r| r.is_empty() || r == "none"),
        })
        .collect()
}

/// The rules of a `dgm:ruleLst`, in order.
#[must_use]
pub fn rules(list: &Element) -> Vec<Rule> {
    elements(list)
        .filter(|e| local(e) == "rule")
        .map(|e| Rule {
            kind: attr(e, "type").unwrap_or_default().to_owned(),
            target: target(e, "for", "forName", "ptType"),
            value: number(e, "val", f64::NAN),
            factor: number(e, "fact", f64::NAN),
            max: number(e, "max", f64::NAN),
        })
        .collect()
}
