//! Owns: what a take-in brings beside the parts another editor's deck changed, put in place
//! ([`ooxml_opc::brought`] decides): a file of ours moved to a name of its own, a part of theirs this deck
//! had taken away, the entries merged where this deck or theirs took one away.
//!
//! Must not: decide what comes.

use super::{model, Arrival, How, Unlanded};
use crate::model::{DeckChange, DeckDoc, Landing, Merge};
use ooxml_opc::brought::{brought, typed, Brought};
use ooxml_opc::{Package, CONTENT_TYPES_PART};
use ooxml_store::Txn;

impl Arrival {
    /// What their version needs on `tx`'s head beside its own parts, `on` the base's package; our files that
    /// give their names up moved.
    pub(super) fn made_room(&self, tx: &mut Txn<'_, DeckDoc>, on: &Package) -> Result<Brought, Unlanded> {
        let brought = brought(on, tx.doc().package(), &self.from).map_err(model)?;
        for (from, to) in &brought.moved {
            let rels = ooxml_opc::merge::targeting(tx.doc().package(), from).map_err(model)?;
            let (from, to) = (from.clone(), to.clone());
            tx.write(DeckChange::Merged(Merge::Moved { from, to, rels }))?;
        }
        Ok(brought)
    }

    /// The parts of theirs `brought` names put in place, and the relationships parts merged that their version
    /// did not change (those it changed merge with the others: [`Arrival::prepare`]).
    pub(super) fn bring(&self, tx: &mut Txn<'_, DeckDoc>, brought: &Brought) -> Result<(), Unlanded> {
        for part in &brought.parts {
            tx.write(DeckChange::Arrived {
                part: part.clone(),
                from: self.from.clone(),
                landing: Landing::Theirs,
            })?;
        }
        for name in brought.links.keys() {
            if self.parts.iter().any(|(part, how)| part == name && *how == How::Rels) {
                continue;
            }
            if let Some(merge) = self.relinked(brought, name) {
                tx.write(DeckChange::Merged(merge))?;
            }
        }
        Ok(())
    }

    /// The merge of the relationships part `name` as `brought` says it, where it says one.
    pub(super) fn relinked(&self, brought: &Brought, name: &str) -> Option<Merge> {
        let (base, theirs) = brought.links.get(name).cloned()?;
        Some(Merge::Relinked {
            part: name.to_owned(),
            base,
            theirs,
            from: self.from.clone(),
        })
    }

    /// The content types of the parts brought, declared once theirs are merged.
    pub(super) fn declared(&self, tx: &mut Txn<'_, DeckDoc>, brought: &Brought) -> Result<(), Unlanded> {
        let package = tx.doc().package();
        let made = typed(package, &self.from, &brought.parts).map_err(model)?;
        if let Some(theirs) = made {
            let base = package.tree(CONTENT_TYPES_PART).map_err(model)?;
            tx.write(DeckChange::Merged(Merge::Typed { base, theirs }))?;
        }
        Ok(())
    }
}
