//! Owns: a deck's layouts and masters as its addresses name them ([`Template`]: `L<n>`,
//! `M<n>` from `sldLayoutId`/`sldMasterId`), in pptx-agent 0.1's order: masters in
//! `p:sldMasterIdLst` order, layouts master by master in each master's `p:sldLayoutIdLst`
//! order, an entry whose part is missing skipped (0.1's `masters` and `layouts`).
//!
//! Must not: read a template's shapes (the deck model's) or change a part.

use crate::deck::{Deck, SlidesError};
use crate::ids::{template_number, Sheet};
use ooxml_opc::Package;
use ooxml_xml::view::{attr, attr_ns, child, children};
use ooxml_xml::Element;

/// The relationships namespace of transitional Open XML (`r:id`).
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The relationships namespace of strict Open XML.
const STRICT_RELATIONSHIPS: &str = "http://purl.oclc.org/ooxml/officeDocument/relationships";

/// What a master's key gets added when its `sldMasterId` is below the schema's minimum.
const MASTER_FALLBACK: u64 = 1 << 20;
/// What a layout's key gets added when its `sldLayoutId` is below the schema's minimum.
const LAYOUT_FALLBACK: u64 = 1 << 21;

/// A layout or a master.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    /// Its key, `L<n>` or `M<n>`.
    pub key: Sheet,
    /// Its part.
    pub part: String,
    /// Its name: `p:cSld@name`; a master without one its theme's name; else empty.
    pub name: String,
    /// A layout's master's part (`None` for a master).
    pub master: Option<String>,
}

impl Deck {
    /// The deck's masters, in `p:sldMasterIdLst` order.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn masters(&self) -> Result<Vec<Template>, SlidesError> {
        let mut out = Vec::new();
        for (id, part, root) in self.listed(self.presentation(), "sldMasterIdLst", "sldMasterId")? {
            let mut name = sheet_name(root.root());
            if name.is_empty() {
                name = self.theme_name(&part)?;
            }
            let key = Sheet::Master(template_number(id.as_deref(), MASTER_FALLBACK));
            out.push(Template {
                key,
                part,
                name,
                master: None,
            });
        }
        Ok(out)
    }

    /// The deck's layouts, master by master, in each master's `p:sldLayoutIdLst` order.
    ///
    /// # Errors
    /// As [`Deck::masters`].
    pub fn layouts(&self) -> Result<Vec<Template>, SlidesError> {
        let mut out = Vec::new();
        for (_, master, _) in self.listed(self.presentation(), "sldMasterIdLst", "sldMasterId")? {
            for (id, part, root) in self.listed(&master, "sldLayoutIdLst", "sldLayoutId")? {
                let key = Sheet::Layout(template_number(id.as_deref(), LAYOUT_FALLBACK));
                out.push(Template {
                    key,
                    part,
                    name: sheet_name(root.root()),
                    master: Some(master.clone()),
                });
            }
        }
        Ok(out)
    }

    /// The layout or master `key` names.
    ///
    /// # Errors
    /// As [`Deck::masters`].
    pub fn template(&self, key: &Sheet) -> Result<Option<Template>, SlidesError> {
        let found = match key {
            Sheet::Layout(_) => self.layouts()?,
            Sheet::Master(_) => self.masters()?,
            Sheet::Slide(_) => return Ok(None),
        };
        Ok(found.into_iter().find(|t| &t.key == key))
    }

    /// The entries of `list/entry` in `owner`'s part, each as its `@id`, the part its `r:id`
    /// leads to and that part's tree; an entry whose part is missing left out.
    fn listed(
        &self,
        owner: &str,
        list: &str,
        entry: &str,
    ) -> Result<Vec<(Option<String>, String, ooxml_xml::Tree)>, SlidesError> {
        let package = self.package();
        let Some(tree) = package.tree(owner)? else {
            return Ok(Vec::new());
        };
        let rels = package.relationships(owner)?;
        let mut out = Vec::new();
        for node in child(tree.root(), list).into_iter().flat_map(|l| children(l, entry)) {
            let rid = attr_ns(node, RELATIONSHIPS, "id").or_else(|| attr_ns(node, STRICT_RELATIONSHIPS, "id"));
            let Some(part) = rid.and_then(|r| rels.get(r)).and_then(|r| r.target_part.clone()) else {
                continue;
            };
            if let Some(root) = package.tree(&part)? {
                out.push((attr(node, "id").map(str::to_owned), part, root));
            }
        }
        Ok(out)
    }

    /// The name of the theme master `part` is coloured from, empty where none.
    fn theme_name(&self, part: &str) -> Result<String, SlidesError> {
        let Some(theme) = self.theme_of(part) else {
            return Ok(String::new());
        };
        Ok(theme_root_name(self.package(), theme)?)
    }
}

/// `p:cSld@name`, empty where none.
fn sheet_name(root: &Element) -> String {
    child(root, "cSld")
        .and_then(|c| attr(c, "name"))
        .unwrap_or_default()
        .to_owned()
}

/// A theme part's `@name`, empty where none.
fn theme_root_name(package: &Package, theme: &str) -> Result<String, ooxml_opc::OpcError> {
    Ok(package
        .tree(theme)?
        .and_then(|t| attr(t.root(), "name").map(str::to_owned))
        .unwrap_or_default())
}

#[cfg(test)]
mod tests;
