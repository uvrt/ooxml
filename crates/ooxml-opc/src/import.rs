//! Owns: parts of another package copied into a package (pptx-agent 0.1's `copying._import`
//! and `importing._copy_relationships`, ooxml-edit's `add_part`): each part once, under a free
//! name beside where the source kept it ([`numbered_template`]), with what it relates to; a
//! part the caller lets be shared by its bytes (0.1: media) not copied where the package holds
//! one with the same bytes and content type; its content type declared as `add_part` declares
//! it (an `Override` where the source gave it one); its relationships kept by id, so its XML
//! needs no rewriting, each internal target re-pointed at the copy.
//!
//! The source package is untrusted input: every XML part copied is parsed under the target
//! package's limits ([`Package::limits`]), every part's bytes and their total are held to the
//! target's archive limits, a relationship whose target leaves the source package is refused,
//! and so is one of a kind the caller refuses (0.1: a layout, master, theme, notes or slide
//! relationship of a part that is copied as it is).
//!
//! Must not: know a format's parts (the caller says which parts are shared by bytes, which
//! relationships are refused, and where the top-level ones go), or change the source.

use crate::name::{directory, normalize, rels_for};
use crate::write::{numbered_template, part_with_bytes, relative_to, unused_name, with_declared, with_retyped};
use crate::{ContentTypes, OpcError, Package, Relationship};
use ooxml_xml::owned::Owned;
use ooxml_zip::ZipError;
use std::collections::HashMap;
use std::sync::Arc;

/// Where a relationship of a part being placed goes ([`Importer::relationships`]).
pub enum Route {
    /// To this part of the package.
    To(String),
    /// As written (its target is not in the source package: nothing to copy).
    AsWritten,
    /// Left out.
    Drop,
}

/// Where each relationship of a part being placed goes ([`Importer::relationships`]): given
/// the import and the package so far, the package then and the route.
pub type RouteFn<'f, 's> =
    dyn FnMut(&mut Importer<'s>, &Package, &Relationship) -> Result<(Package, Route), OpcError> + 'f;

/// What a copied part may not carry, and what may be shared by its bytes.
pub struct Rules<'r> {
    /// A relationship a copied part may not carry: the copy is refused.
    pub refused: &'r dyn Fn(&Relationship) -> bool,
    /// A source part that a part of the package with the same bytes (below the same folder,
    /// of the same content type) stands for.
    pub shared_by_bytes: &'r dyn Fn(&str) -> bool,
}

/// One import from `source`: the parts copied so far (source name -> copy) and the bytes
/// copied, held to the target's limits.
pub struct Importer<'s> {
    source: &'s Package,
    types: ContentTypes,
    rules: Rules<'s>,
    imported: HashMap<String, String>,
    /// The source names in `imported`, in the order they were added: what a failed
    /// [`Importer::part`] takes back out.
    journal: Vec<String>,
    copied: u64,
}

impl<'s> Importer<'s> {
    /// An import from `source` under `rules`.
    ///
    /// # Errors
    /// When the source's content types are not XML.
    pub fn new(source: &'s Package, rules: Rules<'s>) -> Result<Self, OpcError> {
        Ok(Self {
            source,
            types: source.content_types()?,
            rules,
            imported: HashMap::new(),
            journal: Vec::new(),
            copied: 0,
        })
    }

    /// The package copied from.
    #[must_use]
    pub fn source(&self) -> &'s Package {
        self.source
    }

    /// The source part `path`'s content type.
    #[must_use]
    pub fn content_type(&self, path: &str) -> Option<&str> {
        self.types.of(path)
    }

    /// `target` with the source part `path` copied in (0.1's `_import`), and the copy's
    /// name: the part copied once per import; one the rules let be shared by its bytes not
    /// copied where `target` holds it; else under a free name ([`numbered_template`]), its
    /// relationships copied with their targets copied in turn. A copy that fails leaves the
    /// import as it was: no part it reached counts as copied, nor do its bytes.
    ///
    /// # Errors
    /// A part the source does not have; a relationship refused or leaving the package; a
    /// part over the target's limits.
    pub fn part(&mut self, target: &Package, path: &str) -> Result<(Package, String), OpcError> {
        let (journaled, copied) = (self.journal.len(), self.copied);
        let result = self.copied_in(target, path);
        if result.is_err() {
            for path in self.journal.drain(journaled..) {
                self.imported.remove(&path);
            }
            self.copied = copied;
        }
        result
    }

    /// [`Importer::part`], without taking back what a failed copy recorded.
    fn copied_in(&mut self, target: &Package, path: &str) -> Result<(Package, String), OpcError> {
        let path = normalize(path);
        if let Some(copy) = self.imported.get(&path) {
            return Ok((target.clone(), copy.clone()));
        }
        let bytes = self.bytes(target, &path)?;
        let content_type = self.types.of(&path).map(str::to_owned);
        if (self.rules.shared_by_bytes)(&path) {
            if let Some(found) = part_with_bytes(target, &bytes, directory(&path))? {
                if target.content_types()?.of(&found) == content_type.as_deref() {
                    self.remember(path, found.clone());
                    return Ok((target.clone(), found));
                }
            }
        }
        let new = unused_name(target, &numbered_template(&path));
        self.remember(path.clone(), new.clone());
        let mut out = self.placed(target, &new, &path, bytes)?;
        let refused = self.rules.refused;
        out = self.relationships(out, &path, &new, &mut |importer, package, relationship| {
            if refused(relationship) {
                let target = relationship.target_part.as_deref().unwrap_or(&relationship.target);
                return Err(OpcError::Refused(format!(
                    "{path} relates to {target}, which cannot be copied into another package"
                )));
            }
            importer.followed(package, relationship)
        })?;
        Ok((out, new))
    }

    /// The source part `path` copied as `copy`.
    fn remember(&mut self, path: String, copy: String) {
        self.journal.push(path.clone());
        self.imported.insert(path, copy);
    }

    /// `target` with the source part `path`'s bytes at `new`, its content type declared as
    /// the source declares it (0.1's `add_part(override=...)`); its relationships not yet.
    ///
    /// # Errors
    /// A part the source does not have, or one over the target's limits.
    pub fn placed(&mut self, target: &Package, new: &str, path: &str, bytes: Arc<[u8]>) -> Result<Package, OpcError> {
        let content_type = self.types.of(path).map(str::to_owned);
        let overridden = self.types.overrides.iter().any(|(name, _)| *name == normalize(path));
        let out = target.with_bytes(new, bytes);
        let Some(content_type) = content_type else {
            return Ok(out);
        };
        if overridden && default_type(&out, new)?.as_deref() != Some(content_type.as_str()) {
            return with_retyped(&out, new, &content_type);
        }
        with_declared(&out, new, &content_type)
    }

    /// The source part `path`'s bytes, held to `target`'s limits: their size and the
    /// import's total within the archive limits, an XML part parsed under its XML limits.
    ///
    /// # Errors
    /// A part the source does not have, one over the limits, or XML that does not parse.
    pub fn bytes(&mut self, target: &Package, path: &str) -> Result<Arc<[u8]>, OpcError> {
        let path = normalize(path);
        let bytes = self.source.read(&path)?.ok_or_else(|| OpcError::NoPart(path.clone()))?;
        let limits = target.limits();
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let over = |what, limit| OpcError::Zip(ZipError::Limit { what, limit });
        if size > limits.zip.max_entry_size {
            return Err(over("imported part size", limits.zip.max_entry_size));
        }
        self.copied = self.copied.saturating_add(size);
        if self.copied > limits.zip.max_total_size {
            return Err(over("imported parts' total size", limits.zip.max_total_size));
        }
        if target.part_names().len() >= limits.zip.max_entries {
            return Err(over("parts", limits.zip.max_entries as u64));
        }
        let xml = path.ends_with(".rels") || self.types.of(&path).is_some_and(|t| t.ends_with("xml"));
        if xml {
            ooxml_xml::parse(&bytes, &limits.xml).map_err(|error| OpcError::Xml { part: path, error })?;
        }
        Ok(bytes)
    }

    /// Where a relationship of a part being copied goes: its target copied in (0.1's
    /// `_import` of it); as written where the source has no such part.
    ///
    /// # Errors
    /// As [`Importer::part`].
    pub fn followed(&mut self, target: &Package, relationship: &Relationship) -> Result<(Package, Route), OpcError> {
        match relationship.target_part.as_deref() {
            Some(part) if self.source.has_part(part) => {
                let (out, copy) = self.part(target, part)?;
                Ok((out, Route::To(copy)))
            }
            _ => Ok((target.clone(), Route::AsWritten)),
        }
    }

    /// `target` with `new`'s relationships part: the source part `source_part`'s, each
    /// internal relationship where `route` sends it (re-pointed at a part, as written, or
    /// left out), in order; external ones as they are; ids kept (0.1's
    /// `_copy_relationships`). Nothing where the source part has none.
    ///
    /// # Errors
    /// A relationship whose target leaves the source package; `route`'s; the relationships
    /// part over the limits.
    pub fn relationships(
        &mut self,
        target: Package,
        source_part: &str,
        new: &str,
        route: &mut RouteFn<'_, 's>,
    ) -> Result<Package, OpcError> {
        let rels = rels_for(&normalize(source_part));
        if !self.source.has_part(&rels) {
            return Ok(target);
        }
        let bytes = self.bytes(&target, &rels)?;
        let held = self.source.relationships(source_part)?;
        let mut out = target;
        let mut changes: Vec<(String, Option<String>)> = Vec::new();
        for relationship in held.iter().filter(|r| !r.external) {
            if relationship
                .target_part
                .as_deref()
                .is_some_and(|t| t == "." || t == ".." || t.starts_with("../"))
            {
                return Err(OpcError::Refused(format!(
                    "{source_part}: relationship {} leaves the package ({})",
                    relationship.id, relationship.target
                )));
            }
            let (next, routed) = route(self, &out, relationship)?;
            out = next;
            match routed {
                Route::To(part) => changes.push((relationship.id.clone(), Some(relative_to(&part, directory(new))))),
                Route::Drop => changes.push((relationship.id.clone(), None)),
                Route::AsWritten => {}
            }
        }
        let tree = ooxml_xml::parse(&bytes, &out.limits().xml).map_err(|error| OpcError::Xml {
            part: rels.clone(),
            error,
        })?;
        let mut root = Owned::open(tree.root());
        for (at, _) in root.elements().into_iter().rev() {
            let Some(node) = root.at(at) else { continue };
            let Some(id) = node.attr("Id").map(str::to_owned) else {
                continue;
            };
            // the last relationship of an id is the one read (a dictionary keyed by id)
            match changes.iter().rev().find(|(held, _)| *held == id) {
                Some((_, Some(target))) => node.set_attr("Target", target),
                Some((_, None)) => {
                    root.remove_with_space(at);
                }
                None => {}
            }
        }
        let tree = tree.with_root(Arc::new(root.close()));
        let new_rels = rels_for(new);
        let out = out.with_new_tree(&new_rels, tree);
        match self.types.of(&rels) {
            Some(content_type) => with_declared(&out, &new_rels, content_type),
            None => Ok(out),
        }
    }
}

/// The type `part`'s extension's `Default` gives, in `package`.
fn default_type(package: &Package, part: &str) -> Result<Option<String>, OpcError> {
    let extension = part.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
    Ok(package
        .content_types()?
        .defaults
        .iter()
        .find(|(e, _)| e.to_lowercase() == extension)
        .map(|(_, t)| t.clone()))
}

#[cfg(test)]
mod tests;
