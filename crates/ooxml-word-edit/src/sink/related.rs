//! Owns: the parts an edit relates to and did not make ([`related`]): the edit depends on each
//! staying, since another edit beside it may take away the last other relationship to the part, and
//! the part with it (a picture copied from another document, shown from a file this one has). Asked
//! of every relationships part an edit writes ([`super::EditSink`]'s one write), so no edit has to
//! think of it.
//!
//! Must not: write anything, or decide what a part relates to.

use crate::doc::Key;
use crate::Result;
use ooxml_opc::name::{normalize, rels_owner};
use ooxml_opc::Package;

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
