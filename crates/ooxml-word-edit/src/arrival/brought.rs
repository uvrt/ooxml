//! Owns: what a take-in brings beside the parts another editor's version changed, put in place
//! ([`ooxml_opc::brought`] decides): a file of ours moved to a name of its own, a part of theirs this
//! document had taken away, the entries merged where this document or theirs took one away.
//!
//! Must not: decide what comes.

use super::{Arrival, ArrivalError, How};
use crate::doc::{Change, Key, WordDoc};
use crate::EditError;
use ooxml_opc::brought::{brought, typed, Brought};
use ooxml_opc::{PartName, CONTENT_TYPES_PART};
use ooxml_store::Txn;
use std::sync::Arc;

impl Arrival {
    /// What their version needs on `tx`'s head beside its own parts, `base` the version it was made from; our
    /// files that give their names up moved.
    pub(super) fn made_room(&self, tx: &mut Txn<'_, WordDoc>, base: &WordDoc) -> Result<Brought, ArrivalError> {
        let brought = brought(base.package(), tx.doc().package(), &self.from).map_err(EditError::from)?;
        for (from, to) in &brought.moved {
            let rels = ooxml_opc::merge::targeting(tx.doc().package(), from).map_err(EditError::from)?;
            tx.write(Change::Moved {
                from: Arc::from(from.as_str()),
                to: Arc::from(to.as_str()),
                rels: rels.iter().map(|r| Arc::from(r.as_str())).collect(),
            })?;
        }
        Ok(brought)
    }

    /// The parts of theirs `brought` names put in place, and the relationships parts merged that their version
    /// did not change (those it changed merge with the others: [`Arrival::prepare`]).
    pub(super) fn bring(&self, tx: &mut Txn<'_, WordDoc>, brought: &Brought) -> Result<(), ArrivalError> {
        for part in &brought.parts {
            tx.write(self.whole(Arc::from(part.as_str()), Arc::from([])))?;
        }
        for (rels, (base, theirs)) in &brought.links {
            let name = PartName::normalize(rels);
            let merged = |p: &super::ArrivedPart| p.name == name && matches!(p.how, How::Rels(..));
            if !self.parts.iter().any(merged) {
                tx.write(Change::Relinked {
                    part: Arc::clone(name.as_arc()),
                    base: base.clone(),
                    theirs: theirs.clone(),
                    from: self.from.clone(),
                    keys: Arc::from([Key::Part(name)]),
                })?;
            }
        }
        Ok(())
    }

    /// The content types of the parts brought, declared once theirs are merged.
    pub(super) fn declared(&self, tx: &mut Txn<'_, WordDoc>, brought: &Brought) -> Result<(), ArrivalError> {
        let package = tx.doc().package();
        let made = typed(package, &self.from, &brought.parts).map_err(EditError::from)?;
        if let Some(theirs) = made {
            let base = package.tree(CONTENT_TYPES_PART).map_err(EditError::from)?;
            tx.write(Change::Typed { base, theirs })?;
        }
        Ok(())
    }
}
