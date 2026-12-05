//! Owns: the structural changes of the cell compare (xlsx-agent 0.1.43's `integrity._names`
//! and `_sheet_structure`), listed apart from the cells: defined names added, removed or
//! changed (by name and scope, case aside; their formulas normalised, or their hidden flag);
//! on each sheet compared, merged areas added or removed, data validations (standard and
//! `x14` as one) and conditional formats added, removed or changed, each by the cells it
//! covers ([`StructureChange`]). With `formula_text`, each side's formulas, unless a
//! redaction matches one or it reaches a hidden cell (`withheld`).
//!
//! Must not: give a formula's text but on a change, when asked.

use super::super::read_error;
use crate::call::BookCall;
use ooxml_base::pystr::casefold;
use ooxml_sheets::address::quote_sheet;
use ooxml_sheets::cells::{area_of, ConditionalFormat, RuleNode, SheetStructure, Validation};
use ooxml_sheets::column_letters;
use ooxml_sheets::formula::normalise;
use ooxml_sheets::source::SourceError;
use ooxml_sheets::{Area, Cell};
use ooxml_tools::ToolError;
use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashMap};

/// Every kind of structural change, in the order they are counted.
pub(super) const STRUCTURE_KINDS: [&str; 11] = [
    "name_added",
    "name_removed",
    "name_changed",
    "validation_added",
    "validation_removed",
    "validation_changed",
    "merge_added",
    "merge_removed",
    "conditional_format_added",
    "conditional_format_removed",
    "conditional_format_changed",
];
/// The most characters of a range list a change gives; longer ones are cut with `…`.
const SQREF_CHARS: usize = 120;
/// The validation types whose operator counts (`between` when the file gives none).
const COMPARING: [&str; 5] = ["whole", "decimal", "date", "time", "textLength"];

/// One structural change: its kind, its sheet as an address writes it (`b`'s; `None` for a
/// workbook-wide name), what changed (a name, or the cells a rule or merge covers) and, when
/// asked, each side's formulas.
#[derive(Debug)]
pub(super) struct StructureChange {
    pub(super) kind: String,
    pub(super) sheet: Option<String>,
    pub(super) at: String,
    pub(super) a: Vec<String>,
    pub(super) b: Vec<String>,
    pub(super) withheld: bool,
}

impl StructureChange {
    fn new(kind: String, sheet: Option<String>, at: String) -> StructureChange {
        StructureChange {
            kind,
            sheet,
            at,
            a: Vec::new(),
            b: Vec::new(),
            withheld: false,
        }
    }

    pub(super) fn address(&self) -> String {
        match &self.sheet {
            Some(sheet) => format!("{sheet}!{}", self.at),
            None => self.at.clone(),
        }
    }

    /// Its kind and place, without its formulas.
    pub(super) fn json(&self) -> Value {
        let mut out = Map::new();
        out.insert("kind".into(), Value::from(self.kind.as_str()));
        out.insert("at".into(), Value::from(self.address()));
        Value::Object(out)
    }
}

/// The changes counted by kind, in [`STRUCTURE_KINDS`] order.
pub(super) fn structure_counts(changes: &[StructureChange]) -> Vec<(&'static str, usize)> {
    STRUCTURE_KINDS
        .iter()
        .map(|k| (*k, changes.iter().filter(|c| c.kind == *k).count()))
        .filter(|(_, n)| *n > 0)
        .collect()
}

/// Whether a formula's `text` is withheld: a redaction matches it, or it reaches a cell hidden
/// from the model, read at `cell` of `sheet`.
pub(super) fn withheld(call: &BookCall<'_>, sheet: &str, text: &str, cell: Cell) -> bool {
    call.book.redaction().is_some_and(|r| r.holds(text))
        || call
            .regions
            .formula_withheld(call.book, call.sources, text, sheet, cell, None)
}

/// The defined names added, removed, or whose formula (normalised) or hidden flag changed, by
/// name and scope, case aside.
pub(super) fn names(a: &BookCall<'_>, b: &BookCall<'_>, formula_text: bool) -> Result<Vec<StructureChange>, ToolError> {
    let by_key = |call: &BookCall<'_>| {
        let names = call
            .regions
            .names(call.book)
            .map_err(|e| read_error(call, SourceError::from(e)))?;
        let (mut order, mut found) = (Vec::new(), HashMap::new());
        for name in names.into_iter().filter(|n| n.bad_scope.is_none()) {
            let key = (casefold(&name.name), name.scope.as_deref().map(casefold));
            if let std::collections::hash_map::Entry::Vacant(slot) = found.entry(key.clone()) {
                order.push(key);
                slot.insert(name);
            }
        }
        Ok::<_, ToolError>((order, found))
    };
    let ((old_order, old), (new_order, new)) = (by_key(a)?, by_key(b)?);
    let keys = new_order
        .iter()
        .chain(old_order.iter().filter(|k| !new.contains_key(*k)));
    let mut out = Vec::new();
    for key in keys {
        let (one, two) = (old.get(key), new.get(key));
        let kind = match (one, two) {
            (Some(one), Some(two)) => {
                if normalise(&one.formula) == normalise(&two.formula) && one.hidden == two.hidden {
                    continue;
                }
                "name_changed"
            }
            (None, _) => "name_added",
            (_, None) => "name_removed",
        };
        let Some(shown) = two.or(one) else { continue };
        let sheet = shown.scope.as_deref().and_then(|s| quote_sheet(s).ok());
        let mut change = StructureChange::new(kind.into(), sheet, shown.name.clone());
        if formula_text {
            for (call, found, side) in [(a, one, &mut change.a), (b, two, &mut change.b)] {
                let Some(found) = found.filter(|f| !f.formula.is_empty()) else {
                    continue;
                };
                let scope = found.scope.as_deref().unwrap_or_default();
                if withheld(call, scope, &found.formula, Cell { row: 1, column: 1 }) {
                    change.withheld = true;
                } else {
                    *side = vec![found.formula.clone()];
                }
            }
        }
        out.push(change);
    }
    Ok(out)
}

/// A sheet and its workbook, its name and structure.
pub(super) type Held<'s, 'c> = (&'s BookCall<'c>, &'s str, &'s SheetStructure);

/// One sheet's merges, data validations and conditional formats compared, each by the cells it
/// covers; `name` the sheet as `b` names it.
pub(super) fn sheet_structure(
    old: Held<'_, '_>,
    new: Held<'_, '_>,
    name: &str,
    formula_text: bool,
) -> Vec<StructureChange> {
    let mut out = Vec::new();
    let merges = |held: &SheetStructure| -> BTreeSet<(u32, u32, u32, u32)> { held.merges.iter().map(order).collect() };
    let (merges_a, merges_b) = (merges(old.2), merges(new.2));
    for (kind, from, other) in [
        ("merge_added", &merges_b, &merges_a),
        ("merge_removed", &merges_a, &merges_b),
    ] {
        for area in from.difference(other) {
            out.push(StructureChange::new(
                kind.into(),
                Some(name.to_owned()),
                reference(*area),
            ));
        }
    }
    changed("validation", (old, new), validations, (name, formula_text), &mut out);
    changed(
        "conditional_format",
        (old, new),
        formats,
        (name, formula_text),
        &mut out,
    );
    out
}

fn validations(held: &SheetStructure) -> Grouped<'_> {
    grouped(held.validations.iter().map(|v| (v.sqref.as_str(), Rule::Validation(v))))
}

fn formats(held: &SheetStructure) -> Grouped<'_> {
    grouped(held.formats.iter().map(|f| (f.sqref.as_str(), Rule::Format(f))))
}

/// A rule of either kind.
#[derive(Clone, Copy)]
enum Rule<'r> {
    Validation(&'r Validation),
    Format(&'r ConditionalFormat),
}

/// A rule as compared: its formulas normalised; a validation's messages and form left out.
#[derive(PartialEq)]
enum Compared {
    Validation(String, Option<String>, bool, Option<String>, Option<String>),
    Format(Vec<RuleNode>),
}

impl Rule<'_> {
    fn compared(self) -> Compared {
        let formula = |f: &Option<String>| f.as_deref().filter(|t| !t.is_empty()).map(normalise);
        match self {
            Rule::Validation(v) => {
                let operator = COMPARING
                    .contains(&v.kind.as_str())
                    .then(|| v.operator.clone().unwrap_or_else(|| "between".into()));
                Compared::Validation(
                    v.kind.clone(),
                    operator,
                    v.allow_blank,
                    formula(&v.formula1),
                    formula(&v.formula2),
                )
            }
            Rule::Format(f) => Compared::Format(f.rules.iter().map(normalised).collect()),
        }
    }

    fn texts(self) -> Vec<String> {
        match self {
            Rule::Validation(v) => [&v.formula1, &v.formula2]
                .into_iter()
                .flatten()
                .filter(|t| !t.is_empty())
                .cloned()
                .collect(),
            Rule::Format(f) => {
                let mut out = Vec::new();
                f.rules.iter().for_each(|r| formulas(r, &mut out));
                out
            }
        }
    }
}

fn normalised(node: &RuleNode) -> RuleNode {
    RuleNode {
        name: node.name.clone(),
        attributes: node.attributes.clone(),
        text: if node.is_formula() {
            normalise(&node.text)
        } else {
            node.text.clone()
        },
        children: node.children.iter().map(normalised).collect(),
    }
}

fn formulas(node: &RuleNode, out: &mut Vec<String>) {
    if node.is_formula() {
        out.push(node.text.clone());
    }
    node.children.iter().for_each(|c| formulas(c, out));
}

/// Rules by the cells they cover, in the order first met.
type Grouped<'r> = (Vec<String>, HashMap<String, Vec<Rule<'r>>>);

fn grouped<'r>(rules: impl Iterator<Item = (&'r str, Rule<'r>)>) -> Grouped<'r> {
    let (mut order, mut by): (Vec<String>, HashMap<String, Vec<Rule<'r>>>) = (Vec::new(), HashMap::new());
    for (written, rule) in rules {
        let key = sqref(written);
        if !by.contains_key(&key) {
            order.push(key.clone());
        }
        by.entry(key).or_default().push(rule);
    }
    (order, by)
}

/// One kind of rule compared by the cells they cover (`kind` `validation` or
/// `conditional_format`), each change added to `out`.
fn changed<'s>(
    kind: &str,
    (old, new): (Held<'s, '_>, Held<'s, '_>),
    group: impl Fn(&'s SheetStructure) -> Grouped<'s>,
    (name, formula_text): (&str, bool),
    out: &mut Vec<StructureChange>,
) {
    let ((old_order, old_rules), (new_order, new_rules)) = (group(old.2), group(new.2));
    let keys = new_order
        .iter()
        .chain(old_order.iter().filter(|k| !new_rules.contains_key(*k)));
    for key in keys {
        let (one, two) = (old_rules.get(key), new_rules.get(key));
        let change = match (one, two) {
            (Some(one), Some(two)) => {
                let same =
                    one.len() == two.len() && one.iter().zip(two.iter()).all(|(x, y)| x.compared() == y.compared());
                if same {
                    continue;
                }
                format!("{kind}_changed")
            }
            (None, _) => format!("{kind}_added"),
            (_, None) => format!("{kind}_removed"),
        };
        let shown = if key.chars().count() <= SQREF_CHARS {
            key.clone()
        } else {
            key.chars().take(SQREF_CHARS - 1).collect::<String>() + "…"
        };
        let mut found = StructureChange::new(change, Some(name.to_owned()), shown);
        if formula_text {
            let anchor = key
                .split_whitespace()
                .next()
                .and_then(area_of)
                .map_or(Cell { row: 1, column: 1 }, |a| a.first);
            for ((call, sheet, _), rules, side) in [(old, one, &mut found.a), (new, two, &mut found.b)] {
                let texts: Vec<String> = rules.into_iter().flatten().flat_map(|r| r.texts()).collect();
                if texts.iter().any(|t| withheld(call, sheet, t, anchor)) {
                    found.withheld = true;
                } else {
                    *side = texts;
                }
            }
        }
        out.push(found);
    }
}

/// The cells a rule covers as compared: its ranges in capitals, sorted, each once; as written
/// (in capitals, spaces made single) when one is not a range.
fn sqref(text: &str) -> String {
    let upper = text.to_uppercase();
    let parts: Vec<&str> = upper.split_whitespace().collect();
    let areas: Option<BTreeSet<(u32, u32, u32, u32)>> = parts.iter().map(|p| area_of(p).map(|a| order(&a))).collect();
    match areas {
        Some(areas) => areas.into_iter().map(reference).collect::<Vec<_>>().join(" "),
        None => parts.join(" "),
    }
}

fn order(area: &Area) -> (u32, u32, u32, u32) {
    (area.first.row, area.first.column, area.last.row, area.last.column)
}

fn reference((top, left, bottom, right): (u32, u32, u32, u32)) -> String {
    let cell = |row: u32, column: u32| format!("{}{row}", column_letters(column).unwrap_or_default());
    if (top, left) == (bottom, right) {
        cell(top, left)
    } else {
        format!("{}:{}", cell(top, left), cell(bottom, right))
    }
}

#[cfg(test)]
mod tests {
    use super::sqref;

    #[test]
    fn a_rule_is_grouped_by_its_ranges_sorted_once_in_capitals() {
        assert_eq!(sqref("c1 a1:a5  A1:A5"), "A1:A5 C1");
        assert_eq!(sqref("B2:A1"), "A1:B2");
        assert_eq!(sqref("a1 nope"), "A1 NOPE");
    }
}
