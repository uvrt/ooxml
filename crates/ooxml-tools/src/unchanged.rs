//! What a call found already so (tool design rule 3), property by property: [`Judged`] is told,
//! as a tool writes, whether each property it was given changed its target, and says which
//! targets changed and which properties of which targets did not ([`Unchanged`], equal ones
//! together: `[{"set": ["fill"], "targets": ["256.3", "256.9"]}]`).
//!
//! Owns: the grouping, and its limit ([`MAX_UNCHANGED`] targets; the rest counted in
//! `left_out`, rule 4).
//!
//! Must not: decide whether a property changed (the tool compares what is written before and
//! after), or know a format's addresses.

use serde_json::{Map, Value};
use std::collections::HashMap;

/// How many targets a reply's `unchanged` names; the rest are counted.
pub const MAX_UNCHANGED: usize = 200;

/// Properties that targets already had.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Unchanged {
    /// The properties, in the order the call's first such target was given them.
    pub set: Vec<String>,
    /// The targets, in the call's order.
    pub targets: Vec<String>,
    /// How many more targets there are than are named.
    pub left_out: usize,
}

impl Unchanged {
    /// As the envelope says it.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("set".into(), Value::from(self.set.clone()));
        out.insert("targets".into(), Value::from(self.targets.clone()));
        if self.left_out > 0 {
            out.insert("left_out".into(), Value::from(self.left_out));
        }
        Value::Object(out)
    }
}

/// Each target of a call with the properties it was given, and whether each changed it.
#[derive(Debug, Clone, Default)]
pub struct Judged {
    targets: Vec<(String, Vec<(&'static str, bool)>)>,
    places: HashMap<String, usize>,
    /// Each time the call named a target, by its place, and whether that changed it.
    named: Vec<(usize, bool)>,
}

impl Judged {
    /// The call names `target` (again): what is noted of it next is of this naming.
    pub fn target(&mut self, target: &str) {
        let place = self.place(target);
        self.named.push((place, false));
    }

    /// `property` was written on `target`, and changed it or did not. A property a call gives a
    /// target twice changed it where either did.
    pub fn note(&mut self, target: &str, property: &'static str, changed: bool) {
        let place = self.place(target);
        match self.named.iter_mut().rev().find(|(named, _)| *named == place) {
            Some((_, before)) => *before |= changed,
            None => self.named.push((place, changed)),
        }
        let Some((_, properties)) = self.targets.get_mut(place) else {
            return;
        };
        match properties.iter_mut().find(|(name, _)| *name == property) {
            Some((_, before)) => *before |= changed,
            None => properties.push((property, changed)),
        }
    }

    /// The place of `target`, given one where it is new.
    fn place(&mut self, target: &str) -> usize {
        if let Some(place) = self.places.get(target) {
            return *place;
        }
        self.places.insert(target.to_owned(), self.targets.len());
        self.targets.push((target.to_owned(), Vec::new()));
        self.targets.len() - 1
    }

    /// The targets changed (as often as the call named them and changed them, as 0.1 lists
    /// them), and those left as they were, each in the call's order.
    #[must_use]
    pub fn split(&self) -> (Vec<String>, Vec<String>) {
        let name = |place: usize| self.targets.get(place).map(|(target, _)| target.clone());
        let changed: Vec<usize> = self.named.iter().filter(|(_, c)| *c).map(|(place, _)| *place).collect();
        let kept = (0..self.targets.len()).filter(|place| !changed.contains(place));
        (
            changed.iter().filter_map(|place| name(*place)).collect(),
            kept.filter_map(name).collect(),
        )
    }

    /// The properties that changed nothing, the targets with the same ones together.
    #[must_use]
    pub fn unchanged(&self) -> Vec<Unchanged> {
        let mut out: Vec<Unchanged> = Vec::new();
        let mut named = 0;
        for (target, properties) in &self.targets {
            let set: Vec<String> = properties
                .iter()
                .filter(|(_, changed)| !changed)
                .map(|(name, _)| (*name).to_owned())
                .collect();
            if set.is_empty() {
                continue;
            }
            let at = out.iter().position(|group| group.set == set).unwrap_or_else(|| {
                out.push(Unchanged {
                    set,
                    ..Unchanged::default()
                });
                out.len() - 1
            });
            let Some(group) = out.get_mut(at) else { continue };
            if named < MAX_UNCHANGED {
                group.targets.push(target.clone());
                named += 1;
            } else {
                group.left_out += 1;
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn equal_properties_are_said_together_and_a_change_wins() {
        let mut judged = Judged::default();
        for (target, fill, line) in [("a", false, false), ("b", true, false), ("c", false, false)] {
            judged.note(target, "fill", fill);
            judged.note(target, "line", line);
        }
        // given twice: changed the second time
        judged.note("c", "line", true);
        judged.target("d");
        let said: Vec<Value> = judged.unchanged().iter().map(Unchanged::to_json).collect();
        assert_eq!(
            Value::from(said),
            json!([{"set": ["fill", "line"], "targets": ["a"]}, {"set": ["line"], "targets": ["b"]},
                {"set": ["fill"], "targets": ["c"]}])
        );
        let names = |of: &[&str]| of.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        assert_eq!(judged.split(), (names(&["b", "c"]), names(&["a", "d"])));
        // named again and changed again: listed again, as 0.1 lists it
        judged.target("b");
        judged.note("b", "fill", true);
        assert_eq!(judged.split().0, names(&["b", "c", "b"]));
    }

    #[test]
    fn past_the_limit_targets_are_counted() {
        let mut judged = Judged::default();
        for n in 0..MAX_UNCHANGED + 7 {
            judged.note(&n.to_string(), "fill", false);
        }
        let said = judged.unchanged();
        assert_eq!(said.len(), 1);
        assert_eq!((said[0].targets.len(), said[0].left_out), (MAX_UNCHANGED, 7));
        assert_eq!(said[0].to_json()["left_out"], json!(7));
    }
}
