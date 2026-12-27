//! Owns: equal differences told once ([`Comparison::grouped`]; decision
//! equal-differences-once-2026-12-26): a difference -- its property and level, the value here
//! and the value expected, where each comes from -- that two or more matched shapes have is one
//! entry, those of exactly the same shapes together: `shapes` (at most [`LISTED`], `more` the
//! others), `differ` and `fix`, one call a tool that gives every one of the shapes what its own
//! fixes gave it. An entry's fix names at most [`FIX_TARGETS`] targets: more shapes are a second
//! entry with its own, so that no fix leaves a shape out. A difference no tool fixes is never
//! put beside one that has a fix. A shape's name stays its own.
//!
//! Must not: compare values or make a fix ([`super`] does).

use super::{fix_key, fix_tool, Comparison, Difference, Entry};
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};

/// The shapes an entry lists; `more` counts the others.
const LISTED: usize = 12;
/// The targets one entry's fix names.
const FIX_TARGETS: usize = 100;

/// A difference with one value here, and every shape that has it.
struct Alike {
    /// Its one value's shapes are all of them, its fixes theirs.
    difference: Difference,
    /// What makes another equal to it.
    key: String,
    /// The matched shapes (their entries) it is on.
    entries: Vec<usize>,
    shapes: Vec<String>,
    /// How its shapes were matched, where by position.
    by: Option<Value>,
    fixed: bool,
}

impl Comparison {
    /// The comparison with the differences that are equal on several matched shapes told once,
    /// before the others.
    #[must_use]
    pub fn grouped(mut self) -> Comparison {
        let mut told: Vec<Alike> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for (index, entry) in self.entries.iter().enumerate() {
            for alike in entry.differ.iter().flat_map(|d| apart(d, index, entry)) {
                let place = *at.entry(alike.key.clone()).or_insert(told.len());
                match told.get_mut(place) {
                    Some(same) => same.join(alike),
                    None => told.push(alike),
                }
            }
        }
        told.retain(|a| a.entries.len() > 1);
        for alike in &told {
            for index in &alike.entries {
                if let Some(entry) = self.entries.get_mut(*index) {
                    leave_out(entry, alike);
                }
            }
        }
        self.entries.retain(|e| !e.is_empty());
        // those of exactly the same shapes are one entry
        let mut together: Vec<Vec<Alike>> = Vec::new();
        for alike in told {
            let same = |other: &&mut Vec<Alike>| {
                other
                    .first()
                    .is_some_and(|o| o.shapes == alike.shapes && o.fixed == alike.fixed && o.by == alike.by)
            };
            match together.iter_mut().find(same) {
                Some(entry) => entry.push(alike),
                None => together.push(vec![alike]),
            }
        }
        self.alike = together.iter().flat_map(|a| entries(a)).collect();
        self
    }
}

impl Alike {
    fn join(&mut self, other: Alike) {
        self.entries.extend(other.entries);
        self.entries.dedup();
        self.shapes.extend(other.shapes);
        self.difference.fixes.extend(other.difference.fixes);
    }
}

/// `difference` (of `entry`, the comparison's `index`th) apart by the value here.
fn apart(difference: &Difference, index: usize, entry: &Entry) -> Vec<Alike> {
    let by = entry.head.get("by").cloned();
    let mut out = Vec::new();
    for (label, buckets) in [("near", &difference.near), ("other", &difference.other)] {
        for ((value, source), shapes, rows) in buckets {
            let fixes: Vec<_> = difference
                .fixes
                .iter()
                .filter(|(address, _)| shapes.contains(address))
                .cloned()
                .collect();
            let fixed = !fixes.is_empty() && fixes.iter().all(|(_, items)| items.is_some());
            let mut one = Difference {
                near: Vec::new(),
                other: Vec::new(),
                fixes,
                ..difference.clone()
            };
            let bucket = vec![((value.clone(), *source), Vec::new(), rows.clone())];
            if label == "near" {
                one.near = bucket;
            } else {
                one.other = bucket;
            }
            let mut said = one.head();
            one.values(&mut said, false);
            let key = json!([said, one.source, source, one.rows, fixed, by]).to_string();
            out.push(Alike {
                difference: one,
                key,
                entries: vec![index],
                shapes: shapes.clone(),
                by: by.clone(),
                fixed,
            });
        }
    }
    out
}

/// `entry` without the shapes `alike` tells its difference of.
fn leave_out(entry: &mut Entry, alike: &Alike) {
    let of = &alike.difference;
    for difference in &mut entry.differ {
        if (difference.property, difference.level) != (of.property, of.level) {
            continue;
        }
        for buckets in [&mut difference.near, &mut difference.other] {
            for (_, shapes, _) in buckets.iter_mut() {
                shapes.retain(|s| !alike.shapes.contains(s));
            }
            buckets.retain(|(_, shapes, _)| !shapes.is_empty());
        }
        difference.fixes.retain(|(address, _)| !alike.shapes.contains(address));
    }
    entry.differ.retain(|d| !d.near.is_empty() || !d.other.is_empty());
}

/// The entries that tell `alike`, all of the same shapes: one, or as many as their fix has
/// [`FIX_TARGETS`] of.
fn entries(alike: &[Alike]) -> Vec<Value> {
    let Some(first) = alike.first() else {
        return Vec::new();
    };
    let differ: Vec<Value> = alike
        .iter()
        .map(|a| {
            let mut said = a.difference.head();
            if !a.difference.rows.is_empty() {
                said.insert("rows".into(), json!(a.difference.rows));
            }
            a.difference.values(&mut said, false);
            Value::Object(said)
        })
        .collect();
    let mut parts: Vec<(Vec<&String>, Vec<Item>)> = Vec::new();
    let mut named = 0;
    for shape in &first.shapes {
        let its: Vec<Item> = alike.iter().flat_map(|a| items_of(&a.difference, shape)).collect();
        let targets = targets(&its);
        match parts.last_mut() {
            Some((shapes, items)) if named + targets <= FIX_TARGETS => {
                shapes.push(shape);
                items.extend(its);
                named += targets;
            }
            _ => {
                parts.push((vec![shape], its));
                named = targets;
            }
        }
    }
    let said = parts.into_iter().map(|(shapes, items)| {
        let mut out = Map::new();
        out.insert(
            "shapes".into(),
            shapes.iter().take(LISTED).map(|s| Value::from(s.as_str())).collect(),
        );
        if shapes.len() > LISTED {
            out.insert("more".into(), Value::from(shapes.len() - LISTED));
        }
        if let Some(by) = &first.by {
            out.insert("by".into(), by.clone());
        }
        out.insert("differ".into(), Value::Array(differ.clone()));
        let fix = calls(items);
        if !fix.is_empty() {
            out.insert("fix".into(), Value::Array(fix));
        }
        Value::Object(out)
    });
    said.collect()
}

/// A fix's item, with the tool that takes it.
type Item = (&'static str, Value);

/// The items that fix `shape` in `difference`.
fn items_of(difference: &Difference, shape: &str) -> Vec<Item> {
    let tool = fix_tool(difference.property);
    let its = difference.fixes.iter().filter(|(address, _)| address == shape);
    its.filter_map(|(_, items)| items.as_ref())
        .flatten()
        .map(|item| (tool, item.clone()))
        .collect()
}

/// How many targets `items` name: a table's calls, one target each, all counted.
fn targets(items: &[Item]) -> usize {
    let (calls, named): (Vec<&Item>, Vec<&Item>) = items.iter().partition(|(tool, _)| *tool == "ppt_edit_table");
    let named: HashSet<String> = named.iter().filter_map(|(_, item)| target_of(item)).collect();
    calls.len() + named.len()
}

/// The one shape or paragraph a shape's own fix names.
fn target_of(item: &Value) -> Option<String> {
    let target = item.get("target").or_else(|| item.get("targets")?.get(0));
    target.and_then(Value::as_str).map(str::to_owned)
}

/// `items` as the fewest calls, one a tool: what one target is given together, and the targets
/// given the same in one item. A table's stay one call each.
fn calls(items: Vec<Item>) -> Vec<Value> {
    let mut tools: Vec<(&'static str, Vec<Value>)> = Vec::new();
    for (tool, item) in items {
        match tools.iter_mut().find(|(t, _)| *t == tool) {
            Some((_, its)) => its.push(item),
            None => tools.push((tool, vec![item])),
        }
    }
    let said = tools.into_iter().map(|(tool, items)| {
        let items = if tool == "ppt_edit_table" { items } else { joined(items) };
        json!({"tool": tool, fix_key(tool): items})
    });
    said.collect()
}

/// `items`, one change for each target, then one item for the targets of each change.
fn joined(items: Vec<Value>) -> Vec<Value> {
    let mut changes: Vec<(String, Map<String, Value>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for item in items {
        let (Some(target), Value::Object(mut change)) = (target_of(&item), item) else {
            continue;
        };
        change.remove("target");
        change.remove("targets");
        let place = *at.entry(target.clone()).or_insert(changes.len());
        match changes.get_mut(place) {
            Some((_, all)) => together(all, change),
            None => changes.push((target, change)),
        }
    }
    let mut out: Vec<(Vec<String>, Map<String, Value>)> = Vec::new();
    for (target, change) in changes {
        match out.iter_mut().find(|(_, c)| *c == change) {
            Some((targets, _)) => targets.push(target),
            None => out.push((vec![target], change)),
        }
    }
    let said = out.into_iter().map(|(targets, change)| {
        let mut item = Map::new();
        item.insert("targets".into(), Value::from(targets));
        item.extend(change);
        Value::Object(item)
    });
    said.collect()
}

/// `more` into `change`: what both give a part of (a line's colour and width) from both.
fn together(change: &mut Map<String, Value>, more: Map<String, Value>) {
    for (key, value) in more {
        match (change.get_mut(&key), value) {
            (Some(Value::Object(has)), Value::Object(also)) => has.extend(also),
            (_, value) => {
                change.insert(key, value);
            }
        }
    }
}
