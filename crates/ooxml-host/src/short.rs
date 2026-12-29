//! Owns: a batch's short reply (decision short-batch-replies-2026-12-29): what each applied op
//! says that its call does not ([`ooxml_tools::news::News`]), taken as the attempt runs
//! ([`Told`]), and the reply made of it ([`Short`]) where one op's tool or more has such a short
//! form. An op with nothing to say has no entry; one that changed nothing is counted in
//! `data.unchanged`; what holds for several is told once. An op that failed, was refused or not
//! run keeps its entry, and so does one whose tool has no short form, with what it changed,
//! created and removed in the reply's lists.
//!
//! Its checks are [`crate::batch_checks`]'s.
//!
//! Must not: read a key of a tool's data, or leave out a failure or a warning.

use ooxml_tools::news::News;
use ooxml_tools::{Done, Outcome, ToolResult, Whole};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::mem::{replace, take};

/// What a short reply's summary says in place of what its ops did.
pub(crate) const REST: &str = "; an op not in data.ops did as asked";

/// What the applied ops of one attempt say for its short reply, by index.
#[derive(Default)]
pub(crate) struct Told(BTreeMap<usize, Op>);

/// What one applied op says.
struct Op {
    /// What its call does not say; of a tool without a short form, all it changed, created and
    /// removed.
    news: News,
    /// Whether its tool has a short form.
    short: bool,
    /// Whether it changed nothing, where it was to change its document.
    nothing: bool,
}

impl Told {
    /// Op `index` answered `done`; `nothing`: it was to change its document and did not.
    pub(crate) fn op(&mut self, index: usize, done: &mut Done, nothing: bool) {
        let (news, short) = match done.news.take() {
            Some(news) => (*news, true),
            None => {
                let news = News {
                    changed: done.changed.clone(),
                    removed: done.removed.clone(),
                    ..News::made(&done.created)
                };
                (news, false)
            }
        };
        self.0.insert(index, Op { news, short, nothing });
    }

    /// The short reply of ops whose whole outcomes are `outcomes`; `None` where no applied op's
    /// tool has a short form (the batch answers whole).
    pub(crate) fn short(&self, outcomes: &BTreeMap<usize, Map<String, Value>>) -> Option<Short> {
        self.0.values().any(|op| op.short).then(|| {
            let mut short = Short::default();
            for (index, outcome) in outcomes {
                match self.0.get(index) {
                    Some(op) => short.applied(*index, op, outcome),
                    None => short.ops.push(Value::Object(outcome.clone())),
                }
            }
            short
        })
    }
}

/// A batch's short reply, as its parts.
#[derive(Default)]
pub(crate) struct Short {
    /// The ops with something to say.
    ops: Vec<Value>,
    /// The ops that changed nothing.
    unchanged: Vec<usize>,
    /// What holds for several ops, by its field.
    shared: Map<String, Value>,
    changed: Vec<String>,
    created: Vec<String>,
    removed: Vec<String>,
}

impl Short {
    /// The applied op `index`, whose whole outcome is `outcome`.
    fn applied(&mut self, index: usize, op: &Op, outcome: &Map<String, Value>) {
        let news = &op.news;
        for id in &news.changed {
            if !self.changed.contains(id) {
                self.changed.push(id.clone());
            }
        }
        self.created.extend(news.created.iter().cloned());
        self.removed.extend(news.removed.iter().cloned());
        if !op.short {
            self.ops.push(Value::Object(outcome.clone()));
            return;
        }
        let mut entry = Map::new();
        entry.insert("op".into(), Value::from(index));
        match outcome.get("unchanged") {
            _ if op.nothing => self.unchanged.push(index),
            Some(kept) => {
                entry.insert("unchanged".into(), kept.clone());
            }
            None => {}
        }
        let mut data = news.data.clone();
        for (field, name, facts) in &news.shared {
            if !self.shares(field, name, facts) {
                data.insert((*field).to_owned(), Value::from_iter([(name.clone(), facts.clone())]));
            }
        }
        if !data.is_empty() {
            entry.insert("data".into(), Value::Object(data));
        }
        if entry.len() > 1 {
            self.ops.push(Value::Object(entry));
        }
    }

    /// Whether `field` tells `facts` of `name` for every op: told now, or by an op before. One
    /// that found other facts (its layout changed by an op between) tells its own.
    fn shares(&mut self, field: &str, name: &str, facts: &Value) -> bool {
        let told = self.shared.entry(field).or_insert_with(|| Value::Object(Map::new()));
        let Value::Object(told) = told else { return false };
        told.entry(name).or_insert_with(|| facts.clone()) == facts
    }

    /// The ops, in the reply's `data`.
    pub(crate) fn list(&mut self, data: &mut Map<String, Value>) {
        if !self.unchanged.is_empty() {
            data.insert("unchanged".into(), Value::from(take(&mut self.unchanged)));
        }
        data.insert("ops".into(), Value::from(take(&mut self.ops)));
        data.append(&mut self.shared);
    }

    /// `result`, whose lists, refs and checks are the whole reply's, naming only the ids its ops'
    /// calls do not: an id a ref names stands there. What the whole reply says, its `summary` among
    /// it, is the application's.
    pub(crate) fn names(self, result: &mut ToolResult, summary: String) {
        let Outcome::Done(done) = &mut result.outcome else {
            return;
        };
        let named: BTreeSet<&String> = done.refs.iter().map(|(_, id)| id).collect();
        let created: Vec<String> = self.created.into_iter().filter(|id| !named.contains(id)).collect();
        result.app.whole = Some(Box::new(Whole {
            summary,
            changed: replace(&mut done.changed, self.changed),
            created: replace(&mut done.created, created),
            removed: replace(&mut done.removed, self.removed),
            checks: done.checks.clone(),
        }));
        result.app.lean = true;
    }
}
