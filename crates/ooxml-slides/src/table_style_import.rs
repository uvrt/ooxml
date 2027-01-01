//! Owns: which table style a table has once it comes from another deck (decision
//! table-style-imported-2026-12-31): [`StyleImport::style_for`] by [`Look`], every table of a part
//! put in it ([`StyleImport::restyled`]), and the definitions that come along
//! ([`StyleImport::with_definitions`]).
//! - A slide that takes the deck's look takes its default table style, except where the table's
//!   style is one the deck has too, or a built-in one that is not the source's default.
//! - A slide that keeps its own look, its master with it, brings its style's definition; where the
//!   deck has another look under that id, under a new one.
//! - A table that names no style has none, whatever the deck's default is (measured in PowerPoint
//!   for Windows, `table-paste.json`), and stays so.
//!
//! Must not: change a table's flags or cells, or word a reply.

use crate::copies::{with_relationships_from, Origin};
use crate::deck::{Deck, SlidesError};
use crate::new_parts::{a, unwritable, A, R};
use crate::new_shapes::DEFAULT_TABLE_STYLE;
use crate::table::format::{drop_broken_style_id, set_style_id};
use crate::table::{own_format_cells, style_id};
use crate::table_style_change::{id_for, style_in, with_table_styles};
use ooxml_drawingml::table_styles::builtin_name;
use ooxml_opc::Package;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, elements, local};
use ooxml_xml::Element;
use std::sync::Arc;

/// Whose look an imported table's slide has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// That of the deck it comes into.
    Target,
    /// Its own: its master came with it.
    Source,
}

/// A table put in another style than it named, or whose style came along.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Restyled {
    /// The style's name; its id where it has none.
    pub style: String,
    /// How many of the table's cells keep a fill or a line of their own.
    pub own_format_cells: usize,
}

/// The table styles of two decks, for tables that come from one into the other.
pub struct StyleImport<'a> {
    look: Look,
    source: &'a Package,
    source_part: Option<String>,
    theirs: Element,
    /// The deck's, with the definitions added so far.
    ours: Element,
    /// The ids of the definitions added.
    added: Vec<String>,
}

impl<'a> StyleImport<'a> {
    /// For tables of `source` that come into `target`.
    ///
    /// # Errors
    /// Where either deck's table styles cannot be read.
    pub fn new(target: &Deck, source: &'a Deck, look: Look) -> Result<StyleImport<'a>, SlidesError> {
        let list = |deck: &Deck, part: Option<&str>| -> Result<Element, SlidesError> {
            let tree = part.map(|part| deck.package().tree(part)).transpose()?.flatten();
            Ok(tree.map_or_else(
                || a("tblStyleLst").declaring("a", A).close(),
                |tree| (**tree.root()).clone(),
            ))
        };
        let source_part = source.table_styles_part()?;
        Ok(StyleImport {
            look,
            source: source.package(),
            theirs: list(source, source_part.as_deref())?,
            ours: list(target, target.table_styles_part()?.as_deref())?,
            source_part,
            added: Vec::new(),
        })
    }

    /// The style a table that names `id` has in the deck; `None`: it stays as it is.
    pub fn style_for(&mut self, id: Option<&str>) -> Option<String> {
        match self.look {
            Look::Target => self.in_target_look(id?),
            Look::Source => self.in_own_look(id?),
        }
    }

    fn in_target_look(&self, id: &str) -> Option<String> {
        let default = default_of(&self.ours);
        (!self.stays(id) && !id.eq_ignore_ascii_case(default)).then(|| default.to_owned())
    }

    /// Whether a table in the source's style `id` keeps it in the deck's look.
    fn stays(&self, id: &str) -> bool {
        match builtin_name(id) {
            Some(_) => !id.eq_ignore_ascii_case(default_of(&self.theirs)),
            None => self.has_alike(id),
        }
    }

    /// The style of a table that names `ours` once it follows one of the source's that names
    /// `theirs`: as an imported one has it, but that a style of the deck's own someone chose for
    /// it, or the source's own put there before, gives way only to one that stays.
    #[must_use]
    pub fn followed(&self, theirs: Option<&str>, ours: Option<&str>) -> Option<String> {
        if let Some(theirs) = theirs.filter(|id| self.stays(id)) {
            return Some(theirs.to_owned());
        }
        let kept = |id: &&str| {
            let same = theirs.is_some_and(|theirs| theirs.eq_ignore_ascii_case(id));
            self.is_chosen(id) || (same && self.is_known(id))
        };
        let default = theirs.map(|_| default_of(&self.ours));
        ours.filter(kept).or(default).map(str::to_owned)
    }

    fn in_own_look(&mut self, given: &str) -> Option<String> {
        let id = given.to_owned();
        let own = |id: String| (!given.eq_ignore_ascii_case(&id)).then_some(id);
        if self.has_alike(&id) {
            return own(id);
        }
        let Some(theirs) = style_in(&self.theirs, &id) else {
            return own(id);
        };
        let mut style = Owned::open(theirs);
        let id = if style_in(&self.ours, &id).is_some() {
            style.set_attr("styleId", "");
            let name = style.attr("styleName").unwrap_or_default().to_owned();
            let look = style.clone().close();
            let id = id_for(&self.ours, &name, &look, |there| alike(there, theirs));
            style.set_attr("styleId", &id);
            id
        } else {
            id
        };
        if style_in(&self.ours, &id).is_none() {
            let mut ours = Owned::open(&self.ours);
            ours.push(style);
            self.ours = ours.close();
            self.added.push(id.clone());
        }
        own(id)
    }

    /// Whether both decks define the style `id`, with one look.
    fn has_alike(&self, id: &str) -> bool {
        let both = style_in(&self.ours, id).zip(style_in(&self.theirs, id));
        both.is_some_and(|(ours, theirs)| alike(ours, theirs))
    }

    /// Whether `id` is a style of the deck's own, other than its default.
    fn is_chosen(&self, id: &str) -> bool {
        builtin_name(id).is_none()
            && style_in(&self.ours, id).is_some()
            && !id.eq_ignore_ascii_case(default_of(&self.ours))
    }

    /// Whether the deck or PowerPoint has the style `id`.
    fn is_known(&self, id: &str) -> bool {
        builtin_name(id).is_some() || style_in(&self.ours, id).is_some()
    }

    /// What a reply says of `table` (an `a:tbl`), in the style `id`.
    #[must_use]
    pub fn told(&self, table: &Element, id: &str) -> Restyled {
        let name = style_in(&self.ours, id).and_then(|style| attr(style, "styleName"));
        let name = name.filter(|name| !name.is_empty()).or_else(|| builtin_name(id));
        Restyled {
            style: name.unwrap_or(id).to_owned(),
            own_format_cells: own_format_cells(table),
        }
    }

    /// `root` with each table in it in its style, where that changes it; the tables whose style
    /// changed or came along added to `told`.
    pub fn restyled(&mut self, root: &Element, told: &mut Vec<Restyled>) -> Option<Element> {
        let mut owned = Owned::open(root);
        self.each(&mut owned, told).then(|| owned.close())
    }

    fn each(&mut self, element: &mut Owned, told: &mut Vec<Restyled>) -> bool {
        let mut changed = false;
        for (at, name) in element.elements() {
            let Some(read) = element.read(at) else { continue };
            if name != "tbl" {
                if holds_table(&read) {
                    if let Some(inner) = element.at(at) {
                        changed |= self.each(inner, told);
                    }
                }
                continue;
            }
            let given = style_id(&read);
            let new = self.style_for(given.as_deref());
            if let Some(id) = new.as_ref().or(given.as_ref()) {
                let came = builtin_name(id).is_none() && self.added.contains(id);
                if came || new.is_some() {
                    told.push(self.told(&read, id));
                }
            }
            let Some(table) = element.at(at) else { continue };
            changed |= match new {
                Some(id) => {
                    set_style_id(table, &id);
                    true
                }
                None => drop_broken_style_id(table),
            };
        }
        changed
    }

    /// `deck`'s package with the definitions that came along in its table styles, and that part;
    /// `None` where none did.
    ///
    /// # Errors
    /// The package's; [`SlidesError::Unwritable`] for a relationship of a definition's that cannot
    /// be carried.
    pub fn with_definitions(&self, deck: &Deck) -> Result<Option<(Package, String)>, SlidesError> {
        let (Some(from), false) = (&self.source_part, self.added.is_empty()) else {
            return Ok(None);
        };
        let (mut package, part) = with_table_styles(deck)?;
        for style in self.added.iter().filter_map(|id| style_in(&self.ours, id)) {
            let carried = with_relationships_from(&package, &part, style, Origin::Other(self.source, from))?;
            let tree = carried.package.tree(&part)?;
            let tree = tree.ok_or_else(|| unwritable(format!("{part} is not XML")))?;
            let mut root = Owned::open(tree.root());
            root.push(Owned::open(&carried.shape));
            package = carried
                .package
                .with_tree(&part, tree.with_root(Arc::new(root.close())))?;
        }
        Ok(Some((package, part)))
    }
}

/// The style a new table takes in a deck whose table styles are `list`: its `def`, where the deck
/// or PowerPoint has it, else PowerPoint's own.
fn default_of(list: &Element) -> &str {
    let known = |id: &&str| builtin_name(id).is_some() || style_in(list, id).is_some();
    attr(list, "def").filter(known).unwrap_or(DEFAULT_TABLE_STYLE)
}

/// Whether a table is in `element`.
#[must_use]
pub fn holds_table(element: &Element) -> bool {
    elements(element).any(|inner| local(inner) == "tbl" || holds_table(inner))
}

/// Whether two `a:tblStyle` have one look: the same elements and values, whatever their prefixes,
/// names, ids and relationships' ids; an empty `a:tcBdr`, which PowerPoint adds when it saves,
/// counts for nothing.
fn alike(one: &Element, other: &Element) -> bool {
    fn parts(element: &Element) -> Vec<&Element> {
        let empty = |e: &Element| local(e) == "tcBdr" && elements(e).next().is_none();
        elements(element).filter(|e| !empty(e)).collect()
    }
    fn values(element: &Element) -> Vec<(&str, &str)> {
        let named = |name: &str| local(element) == "tblStyle" && matches!(name, "styleId" | "styleName");
        let mut values: Vec<(&str, &str)> = element
            .attributes()
            .iter()
            .filter(|at| at.name.namespace() != Some(R) && !named(at.name.local()))
            .map(|at| (at.name.local(), &*at.value))
            .collect();
        values.sort_unstable();
        values
    }
    let (ours, theirs) = (parts(one), parts(other));
    local(one) == local(other)
        && values(one) == values(other)
        && ours.len() == theirs.len()
        && ours.iter().zip(&theirs).all(|(ours, theirs)| alike(ours, theirs))
}

#[cfg(test)]
mod tests;
