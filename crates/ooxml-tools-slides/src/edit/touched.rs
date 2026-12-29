//! Owns: the slides whose tables an edit may have changed ([`Working::slides_touched`]): what is worked
//! out once it is done, whichever it was, looks at these ([`crate::shapes::bonded`]); and a part looked
//! at ([`Working::peek`]) and a shape read ([`Working::reads_alone`]) without the edit coming to depend
//! on more; and the new icons it leaves their cells to place ([`Working::leaves_to_cell`]).
//!
//! Must not: say what follows for a slide.

use super::{Content, Working};
use ooxml_opc::name::normalize;
use ooxml_slides::{PartKind, SlideEntry};
use ooxml_tools::ToolError;
use ooxml_xml::view::local;
use ooxml_xml::{Element, Tree};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// A slide an edit may have changed the tables of.
pub(crate) struct Touched {
    pub slide: SlideEntry,
    /// Whether every table on it may be laid out otherwise: the edit made the slide or put it on another
    /// layout, or wrote its layout, its master, their theme or the deck's table styles. Else it wrote the
    /// slide.
    pub anew: bool,
}

impl Working {
    /// The slides the edit wrote or made, and those whose text takes its look from a part it wrote.
    ///
    /// # Errors
    /// As [`Working::deck_now`].
    pub(crate) fn slides_touched(&self) -> Result<Vec<Touched>, ToolError> {
        let wrote = |part: &str| self.written.iter().any(|(name, _)| name == part) && !self.only_listed(part);
        let slides = |part: &str| self.deck.kind_of(part) == Some(PartKind::Slide);
        // (as a rule an edit writes slides alone)
        let others = self.written.iter().any(|(part, _)| !slides(part));
        let relinked = others && self.written.iter().any(|(part, _)| part.ends_with(".rels"));
        let deck = if relinked { self.deck_now()? } else { self.deck.clone() };
        let was: HashMap<&str, &SlideEntry> = match relinked {
            true => self
                .deck
                .slides()
                .iter()
                .map(|slide| (slide.part.as_str(), slide))
                .collect(),
            false => HashMap::new(),
        };
        let styles = others
            && deck
                .table_styles_part()
                .ok()
                .flatten()
                .is_some_and(|part| wrote(&normalize(&part)));
        let anew = |slide: &SlideEntry| {
            let theme = slide.master.as_deref().and_then(|master| deck.theme_of(master));
            let above = [slide.layout.as_deref(), slide.master.as_deref(), theme];
            let put = |was: &&SlideEntry| (&was.layout, &was.master) != (&slide.layout, &slide.master);
            styles || above.into_iter().flatten().any(wrote) || relinked && was.get(slide.part.as_str()).is_none_or(put)
        };
        let touched = deck.slides().iter().filter_map(|slide| {
            let anew = others && anew(slide);
            let slide = (anew || wrote(&slide.part)).then(|| slide.clone())?;
            Some(Touched { slide, anew })
        });
        Ok(touched.collect())
    }

    /// Whether the edit changed nothing of the master `part` but the list of its layouts, which lays out no
    /// slide otherwise.
    fn only_listed(&self, part: &str) -> bool {
        if self.deck.kind_of(part) != Some(PartKind::Master) {
            return false;
        }
        let was = self.deck.package().tree(part).ok().flatten();
        let (Some(was), Ok(Some(now))) = (was, self.peek(part)) else {
            return false;
        };
        let rest = |tree: &Tree| -> Vec<Arc<Element>> {
            let own = tree.root().child_elements();
            own.filter(|e| local(e) != "sldLayoutIdLst").cloned().collect()
        };
        rest(&was) == rest(&now)
    }

    /// `part` as the edit has left it, which its commit does not come to depend on; `None` where there is
    /// none, or it is not XML.
    ///
    /// # Errors
    /// As [`Working::deck_now`].
    pub(crate) fn peek(&self, part: &str) -> Result<Option<Tree>, ToolError> {
        match self.written.iter().find(|(name, _)| name == part) {
            Some((_, Content::Tree(tree))) => Ok(Some(tree.clone())),
            Some(_) => Ok(self.deck_now()?.package().tree(part).ok().flatten()),
            None => Ok(self.deck.package().tree(part).ok().flatten()),
        }
    }

    /// The edit read which icons of the slide `part` are tied to a cell.
    pub(crate) fn reads_tied(&mut self, part: &str) {
        self.reads.tied.insert(part.to_owned());
    }

    /// The edit read the shape `local` of the slide `part`, and nothing else of it, also where it reads
    /// parts whole ([`super::DeckEdit::reads_shapes_only`]).
    pub(crate) fn reads_alone(&mut self, part: &str, local: &str) {
        self.reads.sheets.insert(part.to_owned());
        self.reads.shapes.insert((part.to_owned(), local.to_owned()));
    }

    /// The edit put the icon `local`, tied to a cell, on the slide `part` where it stood elsewhere: the
    /// cell puts it in its place once the edit is done.
    pub(crate) fn leaves_to_cell(&mut self, part: &str, local: &str) {
        self.left_to_cells.insert((normalize(part), local.to_owned()));
    }

    /// The icons of the slide `part` so left.
    pub(crate) fn left_to_cells(&self, part: &str) -> BTreeSet<String> {
        let own = self.left_to_cells.iter().filter(|(of, _)| of == part);
        own.map(|(_, local)| local.clone()).collect()
    }
}
