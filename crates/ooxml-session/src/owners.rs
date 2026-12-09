//! Owns: who made each step of a document ([`Owners`], as docx-agent's session keeps a
//! document's owners): the tool and the caller's context -- its keys in the order the host
//! gave them, as a reply names the caller (`agent=b`) -- by the state number the step made
//! ([`crate::Opened::number`]), noted as a call, a bridged step or a step group's close is
//! numbered; and each caller's own undos, newest last, which its own redo brings back
//! ([`crate::history`]). Both are noted after the store published them, each by its thread,
//! so they are kept in the store's commit order (its sequence numbers), not the order they
//! were noted in: a plain own undo published before a new step goes with it, however late
//! either was noted.
//!
//! Must not: number a step (the store does), word a reply (`undo` does), or keep a plain own
//! undo across a new step: a new step drops plain redo, so it drops them too. An own undo
//! taken out from under later steps stays (ooxml-edit's session.py:960 drops plain ones
//! only): its redo is the store's [`ooxml_store::Store::redo_step`], refused where what came
//! since is in the way.

use crate::CallContext;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Who made a step: the tool, and the caller (`None`: the session's own, no caller).
#[derive(Debug, Clone, PartialEq)]
pub struct StepOwner {
    /// The tool that made it (`library` for a host's step of no tool of its own).
    pub(crate) tool: Arc<str>,
    /// The caller's key, as the store keeps it with the step (`None`: no caller).
    pub(crate) caller: Option<Arc<str>>,
    /// The caller's context, its keys in the order given (empty: no caller).
    pub(crate) context: Arc<Map<String, Value>>,
}

impl StepOwner {
    /// `tool` made by `context`'s caller.
    pub fn of(tool: &str, context: &CallContext) -> Self {
        let caller = context.caller.name().map(Arc::from);
        let context = context.caller_context.clone().unwrap_or_else(|| {
            // no context given: the caller key's own fields (sorted), or the key as its name
            let fields = caller.as_deref().map(|key| match serde_json::from_str::<Value>(key) {
                Ok(Value::Object(fields)) => fields,
                _ => Map::from_iter([("caller".to_owned(), Value::from(key))]),
            });
            Arc::new(fields.unwrap_or_default())
        });
        Self {
            tool: Arc::from(tool),
            caller,
            context,
        }
    }

    /// Whether `caller` (a caller's key) made it.
    pub(crate) fn is(&self, caller: Option<&str>) -> bool {
        self.caller.as_deref() == caller
    }

    /// Who made it, in words: `word_insert_text by agent=b`.
    pub(crate) fn describe(&self) -> String {
        if self.context.is_empty() {
            return format!("{} (a call with no caller context)", self.tool);
        }
        let fields: Vec<String> = self
            .context
            .iter()
            .map(|(key, value)| format!("{key}={}", ooxml_tools::pyfmt::str_of(value)))
            .collect();
        format!("{} by {}", self.tool, fields.join(", "))
    }

    /// Who made it, as a reply's details say it: `{"tool": ..., "context": {...}}`.
    pub(crate) fn to_json(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("tool".into(), Value::from(&*self.tool));
        out.insert("context".into(), Value::Object((*self.context).clone()));
        out
    }
}

/// A caller's own plain undo, for its redo: the caller and the step it took back (the state
/// number the step made, and the store's version of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OwnUndo {
    pub(crate) caller: Arc<str>,
    pub(crate) number: u64,
    pub(crate) seq: u64,
    /// The version the undo published (the store's sequence number): a step published after
    /// it drops it where it is plain.
    pub(crate) at: u64,
    /// Taken back past another editor's later steps (a scoped undo): its redo names it.
    pub(crate) scoped: bool,
}

#[derive(Debug, Default)]
struct Kept {
    by_number: BTreeMap<u64, StepOwner>,
    own_undos: Vec<OwnUndo>,
    /// The newest step noted (its version's sequence number): a plain own undo published
    /// before it is dropped as it is noted.
    stepped: u64,
}

/// Who made each of a document's steps, and its callers' own undos.
#[derive(Debug, Default)]
pub struct Owners(Mutex<Kept>);

/// Owners kept before the record is thinned to the steps the history still holds.
const KEEP: usize = 256;

impl Owners {
    // A poisoned record is still consistent: every change to it is one insert or remove.
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new step, the version `seq` numbered `number`, made by `owner` (`None`: by no tool,
    /// a change from outside the tools); `held`: the numbers the history still holds, which
    /// the record is thinned to once it grows. Every plain own undo published before it goes:
    /// the new step dropped plain redo.
    pub(crate) fn stepped(&self, seq: u64, number: u64, owner: Option<StepOwner>, held: impl FnOnce() -> Vec<u64>) {
        let mut kept = self.kept();
        kept.own_undos.retain(|undo| undo.scoped || undo.at > seq);
        kept.stepped = kept.stepped.max(seq);
        match owner {
            Some(owner) => kept.by_number.insert(number, owner),
            None => kept.by_number.remove(&number),
        };
        if kept.by_number.len() > KEEP {
            let held = held();
            kept.by_number.retain(|n, _| *n == number || held.contains(n));
        }
    }

    /// Another editor's step numbered `number` came in (a co-authoring refresh): its owner
    /// noted, the own undos kept (it drops no redo: [`ooxml_store::Store::receive`]).
    pub(crate) fn arrived(&self, number: u64, owner: StepOwner) {
        self.kept().by_number.insert(number, owner);
    }

    /// A take-out renumbered the steps after the one it took out (`renumber_owners`): each
    /// keeps its owner under its new number.
    pub(crate) fn renumbered(&self, renumbered: &[ooxml_store::Renumbered]) {
        let mut kept = self.kept();
        for step in renumbered {
            if let Some(owner) = kept.by_number.get(&step.was).cloned() {
                kept.by_number.insert(step.now, owner);
            }
        }
    }

    /// Who made the step numbered `number`, if a tool did.
    pub(crate) fn of(&self, number: u64) -> Option<StepOwner> {
        self.kept().by_number.get(&number).cloned()
    }

    /// `undo`: `caller` took back its own step; a plain one not where a step published after
    /// the undo was noted first (it dropped it).
    pub(crate) fn undone(&self, undo: OwnUndo) {
        let mut kept = self.kept();
        if undo.scoped || undo.at > kept.stepped {
            kept.own_undos.push(undo);
        }
    }

    /// `caller`'s latest own undo (its redo's next), if any.
    pub(crate) fn latest_undo(&self, caller: &str) -> Option<OwnUndo> {
        let kept = self.kept();
        kept.own_undos.iter().rev().find(|u| &*u.caller == caller).cloned()
    }

    /// `caller`'s latest own undo that `wanted` takes, if any.
    pub(crate) fn latest_undo_where(&self, caller: &str, wanted: impl Fn(&OwnUndo) -> bool) -> Option<OwnUndo> {
        let undos: Vec<OwnUndo> = self.kept().own_undos.clone();
        undos.into_iter().rev().find(|u| &*u.caller == caller && wanted(u))
    }

    /// `undo` brought back, or gone with the redo it waited on.
    pub(crate) fn forget(&self, undo: &OwnUndo) {
        let mut kept = self.kept();
        if let Some(index) = kept.own_undos.iter().rposition(|u| u == undo) {
            kept.own_undos.remove(index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_store::Caller;

    fn context(caller: Option<&str>, given: Option<Value>) -> CallContext {
        CallContext {
            caller: caller.map_or_else(Caller::anonymous, Caller::named),
            caller_context: given.and_then(|v| match v {
                Value::Object(fields) => Some(Arc::new(fields)),
                _ => None,
            }),
            ..CallContext::default()
        }
    }

    #[test]
    fn a_caller_is_described_in_the_order_its_context_was_given() {
        let given = serde_json::json!({"turn": 3, "agent": "b"});
        let owner = StepOwner::of(
            "word_insert_text",
            &context(Some(r#"{"agent":"b","turn":3}"#), Some(given)),
        );
        assert_eq!(owner.describe(), "word_insert_text by turn=3, agent=b");
        assert!(owner.is(Some(r#"{"agent":"b","turn":3}"#)));
        let sorted = StepOwner::of("word_delete", &context(Some(r#"{"agent":"b","turn":3}"#), None));
        assert_eq!(sorted.describe(), "word_delete by agent=b, turn=3");
        let plain = StepOwner::of("word_delete", &context(Some("writer-2"), None));
        assert_eq!(plain.describe(), "word_delete by caller=writer-2");
        let own = StepOwner::of("word_delete", &context(None, None));
        assert_eq!(own.describe(), "word_delete (a call with no caller context)");
        assert_eq!(
            Value::Object(own.to_json()),
            serde_json::json!({"tool": "word_delete", "context": {}})
        );
    }

    #[test]
    fn a_renumbered_step_keeps_its_owner_under_its_new_number() {
        let owners = Owners::default();
        owners.stepped(3, 3, Some(StepOwner::of("t", &context(Some("a"), None))), Vec::new);
        let step = |was, now| ooxml_store::Renumbered {
            step: ooxml_store::Seq(was),
            was,
            now,
        };
        owners.renumbered(&[step(3, 5), step(4, 6)]);
        assert_eq!(owners.of(5).map(|o| o.describe()), owners.of(3).map(|o| o.describe()));
        assert!(owners.of(5).is_some());
        assert!(owners.of(6).is_none(), "a step no tool made has no owner");
    }

    #[test]
    fn a_new_step_drops_the_own_undos_and_the_record_keeps_what_the_history_holds() {
        let owners = Owners::default();
        let owner = || Some(StepOwner::of("t", &context(Some("a"), None)));
        owners.stepped(1, 1, owner(), Vec::new);
        owners.undone(own_undo(1, 2, false));
        assert!(owners.latest_undo("a").is_some());
        assert!(owners.latest_undo("b").is_none());
        owners.stepped(3, 2, owner(), Vec::new);
        assert!(owners.latest_undo("a").is_none());
        for number in 3..=(KEEP as u64 + 2) {
            owners.stepped(number + 1, number, owner(), || vec![2]);
        }
        assert!(owners.of(1).is_none());
        assert!(owners.of(2).is_some());
        owners.stepped(KEEP as u64 + 4, 2, None, Vec::new);
        assert!(owners.of(2).is_none());
    }

    /// `caller` a's undo of the step `seq`, published as the version `at`.
    fn own_undo(seq: u64, at: u64, scoped: bool) -> OwnUndo {
        OwnUndo {
            caller: Arc::from("a"),
            number: seq,
            seq,
            at,
            scoped,
        }
    }

    #[test]
    fn plain_own_undos_and_new_steps_are_kept_in_the_order_the_store_published_them() {
        let owners = Owners::default();
        let owner = || Some(StepOwner::of("t", &context(Some("b"), None)));
        // the undo (version 5) published before a step (version 6), noted after it: dropped
        owners.stepped(6, 4, owner(), Vec::new);
        owners.undone(own_undo(2, 5, false));
        assert!(owners.latest_undo("a").is_none());
        // the undo (version 8) published after a step (version 7) noted after it: kept
        owners.undone(own_undo(3, 8, false));
        owners.stepped(7, 5, owner(), Vec::new);
        assert_eq!(owners.latest_undo("a").map(|u| u.at), Some(8));
        // a step published after it drops it
        owners.stepped(9, 6, owner(), Vec::new);
        assert!(owners.latest_undo("a").is_none());
    }

    #[test]
    fn an_own_undo_taken_out_stays_across_new_steps() {
        // (ooxml-edit's session.py:960 drops plain ones only: a taken-out step's redo is the
        // store's, refused where a later step is in the way)
        let owners = Owners::default();
        let owner = || Some(StepOwner::of("t", &context(Some("b"), None)));
        owners.stepped(6, 4, owner(), Vec::new);
        owners.undone(own_undo(2, 5, true));
        owners.stepped(7, 5, owner(), Vec::new);
        assert_eq!(owners.latest_undo("a").map(|u| u.seq), Some(2));
    }
}
