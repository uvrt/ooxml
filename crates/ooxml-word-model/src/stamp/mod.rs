//! Owns: a Word package as every reader reads it ([`WordPackage`]): each story's
//! paragraphs, rows and drawings with durable ids from the first read (stamp-on-open design,
//! 2026-11-26). A block without a valid and unique id is given one in memory when the
//! package is opened, by docx-agent's stamping rules ([`blocks`]) and draws from a pool of
//! the ids the opened bytes hold, so the ids are a function of the bytes alone; the part is
//! kept unwritten ([`ooxml_opc::Unwritten`]), saved as it was until an edit writes it. And
//! the namespaces stamping declares ([`declared`], [`namespaces`]).
//!
//! Must not: draw from an edit's ledger (an edit stamps what it writes through its sink),
//! write a part's bytes, or fail where a reader would not: a part that does not read is
//! left as it is, for the reader to refuse.

pub mod blocks;
pub mod declared;
pub mod namespaces;

pub use blocks::{prefix_at, unstamped, with_attribute, DrawnId, Stamp, Unstamped};
pub use declared::ensured_head;

use crate::docx::at_path;
use crate::ids::{hex_value, used_long_hex, valid_long_hex, IdPool, PartIds, W14};
use crate::parts::{main_part, story_parts};
use ooxml_opc::{Package, PartVersion};
use ooxml_xml::Element;
use std::collections::{HashMap, HashSet};
use std::convert::Infallible;
use std::sync::Arc;

/// A version of a Word package whose every story block has a durable id: what a reading
/// ([`crate::docx::Docx`]), the layout model ([`crate::Model`]) and the page engine are
/// made from. Made by opening a package ([`WordPackage::open`]), or by an editor for a
/// version it made from one ([`WordPackage::edited`]). Cloning is cheap.
#[derive(Debug, Clone)]
pub struct WordPackage {
    package: Package,
    /// Each part stamped at open, by the values it was given: a later open of the same
    /// part with the same values takes its tree ([`WordPackage::open_after`]).
    given: Arc<HashMap<String, Arc<[u32]>>>,
    /// The ids each part stamped at open holds as it is saved, for as long as a version has
    /// the part unwritten: its tree as saved is not kept ([`WordPackage::saved_ids`]).
    saved: Arc<HashMap<String, SavedPart>>,
}

/// A part as it is saved, and the ids it holds so.
#[derive(Debug)]
struct SavedPart {
    content: PartVersion,
    ids: HashSet<u32>,
}

impl std::ops::Deref for WordPackage {
    type Target = Package;

    fn deref(&self) -> &Package {
        &self.package
    }
}

impl WordPackage {
    /// `package` opened: every story part with a block lacking a durable id read as that
    /// part stamped, kept unwritten; and the pool the ids were drawn from (the values the
    /// bytes hold and those given, with each seed's cursor).
    #[must_use]
    pub fn open(package: Package) -> (WordPackage, IdPool) {
        WordPackage::open_after(package, None)
    }

    /// [`WordPackage::open`], a part `before` stamped from the same content and given the
    /// same values taking `before`'s tree (what a reader keeps of the part stays its own),
    /// one stamped anew sharing every subtree it has alike with `before`'s.
    #[must_use]
    pub fn open_after(package: Package, before: Option<&WordPackage>) -> (WordPackage, IdPool) {
        let mut stamped = package.clone();
        let (mut given, mut saved) = (HashMap::new(), HashMap::new());
        let names = match main_part(&package) {
            Ok(Some(main)) => {
                let mut names = vec![main.clone()];
                names.extend(story_parts(&package, &main).unwrap_or_default());
                names
            }
            _ => Vec::new(),
        };
        let mut trees = Vec::with_capacity(names.len());
        for part in names {
            if let Ok(Some(tree)) = package.tree_once(&part) {
                trees.push((part, tree));
            }
        }
        let held: Vec<HashSet<u32>> = trees.iter().map(|(_, t)| used_long_hex(&[&**t.root()])).collect();
        let mut pool = IdPool::of(held.iter().flatten().copied().collect());
        for ((part, tree), ids) in trees.iter().zip(held) {
            let Some(found) = blocks::unstamped_at_open(part, tree.root()) else {
                // read as it is saved
                package.keep_tree(part, tree);
                continue;
            };
            let mut draw = |seed: &str, count: usize| Ok::<_, Infallible>(pool.draw(seed, count));
            let Ok(stamp) = found.stamp(&mut draw);
            let values: Arc<[u32]> = stamp.given.into();
            let kept = before.and_then(|b| b.kept(part, &package, &values));
            // else stamped anew, sharing every subtree it has alike with `before`'s stamping
            // of the part (a block stamped the same is the same element, read as it was)
            let tree = kept.unwrap_or_else(|| {
                let earlier = before.and_then(|b| b.package.tree(part).ok().flatten());
                ooxml_xml::shared_with(earlier, tree.with_root(stamp.root))
            });
            if let Ok(next) = stamped.with_unwritten(part, tree) {
                stamped = next;
                given.insert(part.clone(), values);
                if let Some(content) = package.part(part).map(PartVersion::saved) {
                    let content = content.clone();
                    saved.insert(ooxml_opc::name::normalize(part), SavedPart { content, ids });
                }
            }
        }
        let package = WordPackage {
            package: stamped,
            given: Arc::new(given),
            saved: Arc::new(saved),
        };
        (package, pool)
    }

    /// The tree this version stamped `part` as, where `package` has the part as this
    /// version saves it and it was given `values` here too.
    fn kept(&self, part: &str, package: &Package, values: &[u32]) -> Option<ooxml_xml::Tree> {
        if self.given.get(part).is_none_or(|given| **given != *values) {
            return None;
        }
        let PartVersion::Unwritten(unwritten) = self.package.part(part)? else {
            return None;
        };
        let theirs = package.part(part)?;
        unwritten.saved().same(theirs.saved()).then(|| unwritten.tree().clone())
    }

    /// A version an editor made from a [`WordPackage`]: its commands stamp every block they
    /// write without an id (word-edit's `Stamped`), so every story block of `package` has
    /// one.
    #[must_use]
    pub fn edited(package: Package) -> WordPackage {
        WordPackage {
            package,
            given: Arc::default(),
            saved: Arc::default(),
        }
    }

    /// [`WordPackage::edited`], `package` made from this version: what this one knows of a
    /// part still unwritten there, it knows too.
    #[must_use]
    pub fn succeeded(&self, package: Package) -> WordPackage {
        WordPackage {
            saved: Arc::clone(&self.saved),
            ..WordPackage::edited(package)
        }
    }

    /// The ids `part` holds as it is saved ([`used_long_hex`]; an id given at open and not
    /// written yet is none of them), into `ids`. A part unwritten since the open tells them
    /// without being parsed again.
    ///
    /// # Errors
    /// As [`Package::saved_tree`], of a part this version does not know them of.
    pub fn saved_ids(&self, part: &str, ids: &mut HashSet<u32>) -> Result<(), ooxml_opc::OpcError> {
        if let Some(known) = self.known_ids(part) {
            ids.extend(known);
        } else if let Some(tree) = self.package.saved_tree(part)? {
            ids.extend(used_long_hex(&[&**tree.root()]));
        }
        Ok(())
    }

    /// Whether `part` holds the id `value` as it is saved ([`WordPackage::saved_ids`]).
    #[must_use]
    pub fn saves_id(&self, part: &str, value: u32) -> bool {
        match self.known_ids(part) {
            Some(known) => known.contains(&value),
            None => (self.package.saved_tree(part).ok().flatten())
                .is_some_and(|tree| used_long_hex(&[&**tree.root()]).contains(&value)),
        }
    }

    /// What the open noted of `part`, where it is saved as it was then.
    fn known_ids(&self, part: &str) -> Option<&HashSet<u32>> {
        let known = self.saved.get(&ooxml_opc::name::normalize(part))?;
        let now = self.package.part(part)?;
        known.content.same(now.saved()).then_some(&known.ids)
    }

    /// The package as its bytes are, each block read with the id they give it (none, by
    /// place): what a comparison with the bytes a save writes reads (an edit's `touched`
    /// names what its bytes changed, the ids the open gave and the edit wrote among them).
    #[must_use]
    pub fn as_saved(&self) -> WordPackage {
        WordPackage {
            package: self.package.as_saved(),
            given: Arc::default(),
            saved: Arc::default(),
        }
    }

    /// Whether a part is read with ids given at open and not written yet.
    #[must_use]
    pub fn has_unwritten(&self) -> bool {
        !self.package.unwritten().is_empty()
    }

    /// The package.
    #[must_use]
    pub fn package(&self) -> &Package {
        &self.package
    }
}

/// A story part another writer put in place (a host's commit of parts, co-authoring's
/// refresh) whose blocks lack ids, stamped in memory: each paragraph or row the part's
/// version before held the same but for stamps (aligned as a version's change set pairs a
/// renamed block, [`PartIds::aligned`]) keeps that block's paraId and textId where no other block
/// holds them (`held`: whether a value is held elsewhere in the package); the rest drawn by
/// `draw`, as at open. `None` when every block of it has its id: the part is used as it is.
///
/// # Errors
/// What `draw` returns.
pub fn received<E>(
    (story, part): (&str, &str),
    before: Option<&Arc<Element>>,
    root: &Arc<Element>,
    held: &dyn Fn(u32) -> bool,
    draw: &mut blocks::Draw<'_, String, E>,
) -> Result<Option<Stamp<String>>, E> {
    let ids = PartIds::new(story, root);
    let Some(found) = blocks::unstamped(part, root, &ids, true) else {
        return Ok(None);
    };
    let inherited = match before {
        Some(old_root) => inherited(story, old_root, &ids, &found, held),
        None => HashMap::new(),
    };
    found.stamp_inheriting(&inherited, draw).map(Some)
}

/// Each block of `found` (in the part `new`) the version before
/// (`old_root`) held the same but for stamps: its place, and that block's paraId and textId.
fn inherited(
    story: &str,
    old_root: &Arc<Element>,
    new: &PartIds,
    found: &Unstamped<'_>,
    held: &dyn Fn(u32) -> bool,
) -> blocks::Inherited {
    let old = PartIds::new(story, old_root);
    let wanted: HashSet<&[u32]> = found.blocks().collect();
    let mut taken: HashSet<u32> = HashSet::new();
    let mut out = HashMap::new();
    for (from, to) in old.aligned(new) {
        if !wanted.contains(&*to) {
            continue;
        }
        let Some(element) = at_path(old_root, &from) else {
            continue;
        };
        let value = |local: &str| element.attribute(Some(W14), local).filter(|v| valid_long_hex(v));
        let (Some(para), Some(text)) = (value("paraId"), value("textId")) else {
            continue;
        };
        let Some(number) = hex_value(para) else { continue };
        // a value another block holds now, or one this part already gave, is not taken
        if held(number) || !taken.insert(number) {
            continue;
        }
        out.insert(to, [para.to_owned(), text.to_owned()]);
    }
    out
}
