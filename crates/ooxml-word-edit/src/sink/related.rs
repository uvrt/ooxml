//! Owns: the parts an edit relates to and did not make ([`related`]): the edit depends on each
//! staying, since another edit beside it may take away the last other relationship to the part, and
//! the part with it (a picture copied from another document, shown from a file this one has). Asked
//! of every relationships part an edit writes ([`super::EditSink`]'s one write), so no edit has to
//! think of it. And a relationship made from a part ([`EditSink::relate_part`],
//! [`EditSink::relate_address`]), or the one the part has already reused: the edit then depends on
//! that one staying as it is, and on no other of the part.
//!
//! Must not: write anything but the relationship asked for, or decide what a part relates to.

use super::EditSink;
use crate::doc::{Key, WordDoc};
use crate::new_part::{add_external, add_internal};
use crate::Result;
use ooxml_opc::name::{normalize, rels_for, rels_owner};
use ooxml_opc::{Package, PartName, Relationship};
use ooxml_store::ReadPredicate;
use std::sync::Arc;

/// The parts of `base`, the version the edit began on, that the relationships part `rels` leads to
/// as `now` holds it and did not in `base`; none where `rels` is no relationships part.
///
/// Each is read as a whole part: written when it is put or taken away, not when a block in it
/// changes, so an edit of a header's text is no conflict with a relationship to the header.
///
/// # Errors
/// When the relationships are not XML.
pub(super) fn related(base: &Package, now: &Package, rels: &str) -> Result<Vec<Key>> {
    let Some(source) = rels_owner(&normalize(rels)) else {
        return Ok(Vec::new());
    };
    let had = base.relationships(&source)?;
    let had: Vec<&str> = had.iter().filter_map(|r| r.target_part.as_deref()).collect();
    let has = now.relationships(&source)?;
    let new = has.iter().filter_map(|r| r.target_part.as_deref());
    let new = new.filter(|target| !had.contains(target) && base.has_part(target));
    Ok(new.map(|target| Key::part(normalize(target))).collect())
}

/// One relationship of a part, which an edit found there and names: a write of the part's
/// relationships is a conflict only where this one went or leads elsewhere (another edit beside it
/// took away its last other user). Kept as a condition in the history too: undoing a step ties to this
/// edit only where that takes the relationship away, not for any other of the part.
#[derive(Debug)]
struct Stays {
    /// The part's relationships part.
    rels: PartName,
    /// The part.
    source: String,
    /// The relationship as the edit found it.
    found: Relationship,
}

impl ReadPredicate<WordDoc> for Stays {
    fn depends(&self, head: &WordDoc, key: &Key) -> bool {
        match key {
            Key::Part(part) if *part == self.rels => {
                let now = head.package().relationships(&self.source);
                !now.is_ok_and(|now| now.get(&self.found.id) == Some(&self.found))
            }
            _ => false,
        }
    }
}

impl EditSink<'_, '_> {
    /// A relationship of `rel_type` from `part` to the part `target`: the one it has, or a new one;
    /// its id.
    ///
    /// # Errors
    /// When the relationships are not XML.
    pub(crate) fn relate_part(&mut self, part: &str, target: &str, rel_type: &str) -> Result<String> {
        let made = add_internal(self.doc().package(), part, target, rel_type)?;
        Ok(self.made_or_found(part, made)?.0)
    }

    /// A relationship of `rel_type` from `part` to the address `url`: the one it has, or a new one;
    /// its id, and whether it is new.
    ///
    /// # Errors
    /// When the relationships are not XML.
    pub(crate) fn relate_address(&mut self, part: &str, url: &str, rel_type: &str) -> Result<(String, bool)> {
        let made = add_external(self.doc().package(), part, rel_type, url)?;
        self.made_or_found(part, made)
    }

    /// The relationships of `part` put in place where one was `made`, else the one found, `id`, read.
    fn made_or_found(&mut self, part: &str, (made, id): (Option<Package>, String)) -> Result<(String, bool)> {
        let rels = rels_for(part);
        if let Some(made) = made {
            if let Some(tree) = made.tree(&rels)? {
                self.put(&rels, tree)?;
            }
            return Ok((id, true));
        }
        // (one this edit made itself is no other's to take away)
        let source = normalize(part);
        let had = self.base().package().relationships(&source)?;
        if let Some(found) = had.get(&id).cloned() {
            let rels = PartName::normalize(&rels);
            self.read_where(Arc::new(Stays { rels, source, found }));
        }
        Ok((id, false))
    }
}
