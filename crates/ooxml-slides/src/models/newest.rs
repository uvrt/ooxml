//! Owns: [`Newest`], which contents of a deck's parts are worth keeping reads of: the one
//! policy for what [`super::PartModels`] keeps across a deck's versions, beside its budget.
//! Each part's newest content is (the one asked for last), and of the contents before it at
//! most [`PER_PART`] of a part and [`IN_DECK`] of the deck, counting at most [`BYTES`]
//! together, those asked for last; the last one whatever it counts.
//!
//! It follows how a deck is read: an edit asks for the content it starts from, the one it
//! makes and the one its commit publishes, each writer on a slide of its own maybe, and a
//! reader stays a few versions behind the writers. No call goes back through the versions, so
//! without this each edit would leave its slide's model behind until the deck is closed. A
//! content let go and asked for again is read again, the same.
//!
//! Must not: hold a read (the memo does), or let go a content that is some part's newest.

use ooxml_opc::PartIdentity;
use std::collections::{HashMap, VecDeque};

/// The most contents of one part kept beside its newest.
pub(super) const PER_PART: usize = 2;
/// The most contents of a deck's parts kept beside each one's newest.
pub(super) const IN_DECK: usize = 16;
/// The most those count together, as the memo counts them: bytes of XML, of which the
/// models hold 27 to 40 times as many ([`super::Kept`]).
pub(super) const BYTES: usize = 2 << 20;

/// A content of the part named.
#[derive(Debug)]
struct Superseded {
    part: String,
    content: PartIdentity,
}

/// The contents of a deck's parts worth keeping reads of.
#[derive(Debug, Default)]
pub(super) struct Newest {
    /// Each part's content asked for last.
    of: HashMap<String, PartIdentity>,
    /// The contents before those, the last asked for first.
    superseded: VecDeque<Superseded>,
}

impl Newest {
    /// `content` of the part `name` is asked for: the contents no longer worth keeping reads
    /// of. `weight`: what the reads of a content count.
    pub(super) fn asked(
        &mut self,
        name: &str,
        content: &PartIdentity,
        weight: impl Fn(&PartIdentity) -> usize,
    ) -> Vec<PartIdentity> {
        let Some(newest) = self.of.get_mut(name) else {
            self.of.insert(name.to_owned(), content.clone());
            return Vec::new();
        };
        if newest == content {
            return Vec::new();
        }
        let before = std::mem::replace(newest, content.clone());
        self.superseded.retain(|kept| kept.content != *content);
        self.superseded.push_front(Superseded {
            part: name.to_owned(),
            content: before,
        });
        self.trimmed(weight)
    }

    /// The superseded contents past the limits, let go.
    fn trimmed(&mut self, weight: impl Fn(&PartIdentity) -> usize) -> Vec<PartIdentity> {
        let mut kept: VecDeque<Superseded> = VecDeque::with_capacity(IN_DECK);
        let mut gone = Vec::new();
        let mut bytes = 0usize;
        for next in std::mem::take(&mut self.superseded) {
            let of_part = kept.iter().filter(|k| k.part == next.part).count();
            let with = bytes.saturating_add(weight(&next.content));
            if kept.is_empty() || (of_part < PER_PART && kept.len() < IN_DECK && with <= BYTES) {
                bytes = with;
                kept.push_back(next);
            } else {
                gone.push(next.content);
            }
        }
        self.superseded = kept;
        // (one content may be two parts': a slide and its copy)
        gone.retain(|content| {
            let newest = self.of.values().any(|newest| newest == content);
            !newest && !self.superseded.iter().any(|kept| kept.content == *content)
        });
        gone
    }

    /// No read is kept any more of `content`, of the part `name`.
    pub(super) fn forget(&mut self, name: &str, content: &PartIdentity) {
        if self.of.get(name).is_some_and(|newest| newest == content) {
            self.of.remove(name);
        }
        self.superseded.retain(|kept| kept.content != *content);
    }

    /// Only the contents `held` says a read is kept of: the budget let others go, and a
    /// content named here would be held for nothing.
    pub(super) fn retain(&mut self, held: impl Fn(&PartIdentity) -> bool) {
        self.of.retain(|_, content| held(content));
        self.superseded.retain(|kept| held(&kept.content));
    }
}
