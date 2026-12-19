//! Owns: a deck's redline copies -- hidden slides at the end of the deck, each showing what
//! changed on one slide since a base version, written as a deck is saved and taken out again
//! as one is opened, so the deck held in between never has them.
//!
//! - Each copy carries a mark ([`marker`]: the slide tag [`REDLINE_TAG`]); a slide is a copy
//!   while it carries one and is still hidden. One a person has shown again is a slide of the
//!   deck's like any other.
//! - [`with_copies`] adds them as a [`Plan`] lists them: past the last slide in its order
//!   (the diff lists them in the source's order), ids from the top of the id space down
//!   ([`place`]), part names the next free `slideN`, a `p14:creationId` hashed from the slide
//!   copied and the save (the same save, the same bytes), and, where the deck has sections, a
//!   section of their own last. A changed slide is copied from the saved version and marked
//!   by a [`ChangedSlide`]; a new one is copied with all its text inserted; a removed one is
//!   imported from the base with all its text struck. Each copy is hidden, without its
//!   animations and the tools' own tags ([`copy`]), and has one label ([`label`]) naming
//!   what it shows, its banner jumping to the slide it is of.
//! - [`plan`] says which copies a save writes, and [`Diff`] marks a changed slide's copy (the
//!   redline diff, [`diff`]).
//! - [`without_copies`] takes the copies out ([`crate::slide_list::with_removed`]), with the
//!   templates (a layout, a master, a notes master) a removed slide's copy brought in and
//!   tagged as its own, keeping the package as it came beside the cleaned one.
//!
//! Must not: save the deck (`saving`), or draw
//! from the deck's ledger.

mod brought;
pub mod copy;
pub mod diff;
pub mod label;
pub mod marker;
pub mod place;
pub mod plan;

pub use diff::{Diff, SlideDiff};
pub use marker::{Kind, Marker, REDLINE_TAG};
pub use plan::{plan, planned};

use crate::importing::{layout_by_name, with_imported, SlideImport};
use crate::new_parts::default_language;
use crate::slide_list::{creation_ids, with_copied_keeping_id, with_creation_id_among, with_listed, with_removed};
use crate::{Deck, SlidesError};
use ooxml_drawingml::redline::{inserted_body, struck_body};
use ooxml_opc::Package;
use ooxml_xml::view::attr;
use std::collections::BTreeSet;

/// One copy a save writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// The saved version's slide `now`, marked against the base's slide `base`.
    Changed {
        /// Its `p:sldId` in the saved version.
        now: u32,
        /// Its `p:sldId` in the base.
        base: u32,
    },
    /// The saved version's slide `now`, which the base lacks.
    New {
        /// Its `p:sldId` in the saved version.
        now: u32,
    },
    /// The base's slide `base`, which the saved version lacks.
    Removed {
        /// Its `p:sldId` in the base.
        base: u32,
    },
}

impl Entry {
    /// What its copy shows, and the id its mark names.
    #[must_use]
    pub fn marked(self) -> (Kind, u32) {
        match self {
            Self::Changed { now, .. } => (Kind::Changed, now),
            Self::New { now } => (Kind::New, now),
            Self::Removed { base } => (Kind::Removed, base),
        }
    }
}

/// The copies one save writes.
#[derive(Debug, Clone, Copy)]
pub struct Plan<'a> {
    /// The save: `<nonce>-<seq>`.
    pub save: &'a str,
    /// The base compared with: a prefix of its SHA-256.
    pub base: &'a str,
    /// The copies, in the order they go.
    pub entries: &'a [Entry],
}

/// A slide of one version, as a [`ChangedSlide`] reads it.
#[derive(Debug, Clone, Copy)]
pub struct Slide<'a> {
    /// The version's package.
    pub package: &'a Package,
    /// The slide's part.
    pub part: &'a str,
    /// Its `p:sldId`.
    pub id: u32,
    /// Its number in the version (from 1).
    pub number: usize,
}

/// What marks a changed slide's copy against its base version: the redline diff.
pub trait ChangedSlide {
    /// `package` with the copy `copy` (made from `now`, already hidden) marked against
    /// `base`, and the label's lines after its banner: one for each object it marks.
    ///
    /// # Errors
    /// The diff's.
    fn marked(
        &self,
        package: Package,
        copy: &str,
        base: Slide<'_>,
        now: Slide<'_>,
    ) -> Result<(Package, Vec<String>), SlidesError>;
}

/// `now` with the copies `plan` lists, `base` the version compared with; a changed slide's
/// marked by `changed`.
///
/// # Errors
/// A plan that names a slide its version lacks, or a changed slide with no `changed`; a
/// deck that cannot be read or written.
pub fn with_copies(
    now: &Package,
    base: &Package,
    plan: &Plan<'_>,
    changed: Option<&dyn ChangedSlide>,
) -> Result<Package, SlidesError> {
    let entries: Vec<(Entry, usize)> = plan.entries.iter().map(|e| (*e, 0)).collect();
    let bases = [Based {
        package: base,
        name: plan.base,
    }];
    with_copies_from(now, &bases, plan.save, &entries, changed)
}

/// One version a save's copies are compared with ([`with_copies_from`]).
#[derive(Debug, Clone, Copy)]
pub struct Based<'a> {
    /// Its package.
    pub package: &'a Package,
    /// What a copy's mark names it by (`base`: a prefix of its file's SHA-256, or the
    /// session's token of the version).
    pub name: &'a str,
}

/// `now` with the copies `entries` lists, each `(entry, k)` compared with `bases[k]` (a deck
/// whose slides have bases of their own: [`planned`]), the save `save`; a changed slide's
/// marked by `changed`. One run of ids and one section for all of them, as
/// [`with_copies`].
///
/// # Errors
/// As [`with_copies`]; an entry naming a base past `bases`.
pub fn with_copies_from(
    now: &Package,
    bases: &[Based<'_>],
    save: &str,
    entries: &[(Entry, usize)],
    changed: Option<&dyn ChangedSlide>,
) -> Result<Package, SlidesError> {
    if entries.is_empty() {
        return Ok(now.clone());
    }
    let now_deck = Deck::read(now.clone())?;
    let base_decks = bases
        .iter()
        .map(|b| Deck::read(b.package.clone()))
        .collect::<Result<Vec<_>, _>>()?;
    let presentation = now_deck.presentation().to_owned();
    let root = now
        .tree(&presentation)?
        .ok_or_else(|| SlidesError::Unwritable(format!("{presentation} is not XML")))?;
    let ids = place::top_ids(root.root(), entries.len())?;
    let language = default_language(now, &presentation, None);
    let width = now_deck.size().0;
    let mut out = now.clone();
    let mut used = creation_ids(now)?;
    for (&(entry, k), &id) in entries.iter().zip(&ids) {
        let (Some(base_deck), Some(based)) = (base_decks.get(k), bases.get(k)) else {
            return Err(SlidesError::Unwritable(format!("no base {k} for a redline copy")));
        };
        let plan = Plan {
            save,
            base: based.name,
            entries: &[],
        };
        let copy = Copy {
            entry,
            id,
            plan: &plan,
            language: &language,
            width,
        };
        out = with_copy(&out, &now_deck, base_deck, &copy, changed, &mut used)?;
    }
    place::with_section(&out, &presentation, &ids, save)
}

/// The slide `id` of `deck` with its number, or the refusal naming it.
fn slide_of<'d>(deck: &'d Deck, id: u32, version: &str) -> Result<(&'d crate::SlideEntry, usize), SlidesError> {
    deck.slides()
        .iter()
        .enumerate()
        .find(|(_, s)| s.id == id)
        .map(|(k, s)| (s, k + 1))
        .ok_or_else(|| SlidesError::Unwritable(format!("the {version} has no slide with id {id}")))
}

/// One copy to write: what it is of, its `p:sldId`, the save's plan, and the deck's language
/// and width (for its label).
struct Copy<'a> {
    entry: Entry,
    id: u32,
    plan: &'a Plan<'a>,
    language: &'a str,
    width: i64,
}

/// `out` with the copy `copy` lists, its `p14:creationId` stepped past `used`.
fn with_copy(
    out: &Package,
    now: &Deck,
    base: &Deck,
    copy: &Copy<'_>,
    changed: Option<&dyn ChangedSlide>,
    used: &mut BTreeSet<String>,
) -> Result<Package, SlidesError> {
    let (entry, id, plan, language) = (copy.entry, copy.id, copy.plan, copy.language);
    let presentation = now.presentation();
    let (kind, of) = entry.marked();
    let (mut out, part, mut lines, jump) = match entry {
        Entry::Changed { now: at, base: was } => {
            let Some(changed) = changed else {
                return Err(SlidesError::Unwritable(format!(
                    "slide {at} changed: its copy needs the redline diff to mark it"
                )));
            };
            let (source, number) = slide_of(now, at, "saved version")?;
            let (earlier, earlier_number) = slide_of(base, was, "base")?;
            let copied = with_copied_keeping_id(out, presentation, &source.part, id, None)?;
            let hidden = copy::hidden(&copied.package, &copied.part)?;
            let (package, marks) = changed.marked(
                hidden,
                &copied.part,
                Slide {
                    package: base.package(),
                    part: &earlier.part,
                    id: was,
                    number: earlier_number,
                },
                Slide {
                    package: now.package(),
                    part: &source.part,
                    id: at,
                    number,
                },
            )?;
            let mut lines = vec![format!("Slide {number} changed")];
            lines.extend(marks);
            (package, copied.part, lines, Some(source.part.clone()))
        }
        Entry::New { now: at } => {
            let (source, number) = slide_of(now, at, "saved version")?;
            let copied = with_copied_keeping_id(out, presentation, &source.part, id, None)?;
            let hidden = copy::hidden(&copied.package, &copied.part)?;
            let package = copy::with_bodies(&hidden, &copied.part, inserted_body)?;
            let lines = vec![format!("New slide (slide {number})")];
            (package, copied.part, lines, Some(source.part.clone()))
        }
        Entry::Removed { base: was } => {
            let (source, number) = slide_of(base, was, "base")?;
            let deck = Deck::read(out.clone())?;
            let by_name = layout_by_name(&deck, base, source)?;
            let import = SlideImport {
                presentation,
                source: base.package(),
                slide: &source.part,
                onto: by_name.onto(source),
                language,
                size: deck.size(),
            };
            let before = brought::templates(out);
            let (package, imported) = with_imported(out, &import)?;
            let package = brought::marked(package, &before)?;
            let package = with_listed(&package, presentation, &imported.part, id, None)?;
            let hidden = copy::hidden(&package, &imported.part)?;
            let package = copy::with_bodies(&hidden, &imported.part, struck_body)?;
            let lines = vec![format!("Slide removed (was slide {number})")];
            (package, imported.part, lines, None)
        }
    };
    let seed = format!("{}:{of}:{}", kind.name(), plan.save);
    out = with_creation_id_among(&out, &part, seed.as_bytes(), true, used)?;
    let mark = Marker {
        kind,
        of,
        save: plan.save.to_owned(),
        base: plan.base.to_owned(),
    };
    out = marker::stored(&out, &part, Some(&mark))?;
    lines.retain(|l| !l.is_empty());
    label::with_label(&out, &part, copy.width, &lines, jump.as_deref(), language)
}

/// Whether the slide `part` is a redline copy: it carries a mark and is still hidden (one a
/// person has shown again is a slide like any other).
///
/// # Errors
/// Where a part is not XML.
pub fn is_copy(package: &Package, part: &str) -> Result<bool, SlidesError> {
    Ok(marker::read(package, part)?.is_some() && hidden(package, part)?)
}

/// Whether the slide `part` is hidden (`p:sld/@show` false).
fn hidden(package: &Package, part: &str) -> Result<bool, SlidesError> {
    let tree = package.tree(part)?;
    Ok(tree
        .as_ref()
        .and_then(|t| attr(t.root(), "show"))
        .is_some_and(|show| show == "0" || show == "false"))
}

/// A deck as it came in, and without its redline copies ([`without_copies`]).
#[derive(Debug, Clone)]
pub struct Cleaned {
    /// The deck without its copies.
    pub package: Package,
    /// The deck as it came in.
    pub raw: Package,
    /// The copies taken out: each one's `p:sldId` and mark, in list order.
    pub removed: Vec<(u32, Marker)>,
    /// The marked slides kept, shown again: their `p:sldId`s, in list order.
    pub kept: Vec<u32>,
}

/// `package` without its redline copies: the slides that carry a mark and are still hidden,
/// each removed with every trace of it ([`with_removed`]), their section where it is left
/// empty, and the templates a removed slide's copy brought in that no slide is left on
/// (`brought`). Marked slides that are shown are kept as they are.
///
/// # Errors
/// A deck that cannot be read, or a copy another part refers to otherwise than by a link.
pub fn without_copies(package: &Package) -> Result<Cleaned, SlidesError> {
    let deck = Deck::read(package.clone())?;
    let mut removed = Vec::new();
    let mut kept = Vec::new();
    for slide in deck.slides() {
        let Some(mark) = marker::read(package, &slide.part)? else {
            continue;
        };
        if hidden(package, &slide.part)? {
            removed.push((slide.id, mark));
        } else {
            kept.push(slide.id);
        }
    }
    let mut out = package.clone();
    if !removed.is_empty() {
        for (id, _) in &removed {
            out = with_removed(&out, deck.presentation(), *id)?.package;
        }
        out = place::without_empty_section(&out, deck.presentation())?;
        out = brought::without_unused(out, deck.presentation())?;
    }
    Ok(Cleaned {
        package: out,
        raw: package.clone(),
        removed,
        kept,
    })
}

#[cfg(test)]
mod tests;
