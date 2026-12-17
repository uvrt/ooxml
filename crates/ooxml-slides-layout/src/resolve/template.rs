//! Owns: a template view resolved ([`resolve_template`]): a slide layout or master on its own,
//! without a slide, as pptx2svg 0.3.10 resolves one (`resolve/templates.py`), the shared entry
//! for `render` of a layout or master and for the deck tools that show one:
//! - the background: the layout's, else its master's (a master's: its own);
//! - the master's shapes, its placeholders left out, unless the layout hides them
//!   (`showMasterSp`); then the layout's, its placeholders left out;
//! - then every placeholder the layout or master has, resolved as a slide's would be (its
//!   frame, fill and text through its chain), its prompt text kept and an empty one kept too,
//!   listed in [`ResolvedTemplate::placeholders`] for the painter's wireframe;
//! - its colours: the master's theme under the master's colour map and the layout's override.
//!
//! A hidden shape does not show, as on a slide.
//!
//! Must not: draw the wireframe (the painter's, `ooxml-slides-render`), lay text out, or
//! resolve a slide (a slide is [`super::resolve_slide`]'s).

use super::{Layer, Own, ResolvedSlide, SheetContext};
use crate::placeholder;
use crate::text_chain::Holder;
use ooxml_fonts::OfficeTables;
use ooxml_slides::{Deck, SlidesError, Template};
use std::sync::Arc;

/// What a template view is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateKind {
    /// A slide layout (`L2`).
    Layout,
    /// A slide master (`M0`).
    Master,
}

/// A layout or master resolved on its own ([`resolve_template`]).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTemplate {
    /// The layout or master: its key, part and name (a master without a name its theme's).
    pub template: Template,
    /// What it is.
    pub kind: TemplateKind,
    /// What it shows, in drawing order, as a slide is resolved (its id 0: no slide's).
    pub view: ResolvedSlide,
    /// The indexes into `view.elements` of the layout's or master's own placeholders, in its
    /// shape tree's order (they are drawn last).
    pub placeholders: Vec<usize>,
}

/// The template view of `template`, a layout or master of `deck`; `None` where its part is
/// neither or reads as nothing.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn resolve_template(
    deck: &Deck,
    office: &Arc<OfficeTables>,
    template: &Template,
) -> Result<Option<ResolvedTemplate>, SlidesError> {
    let Some(mut sheet) = SheetContext::new(deck, office, &template.part)? else {
        return Ok(None);
    };
    // a template view shows what a slide on it starts as: a hidden shape does not show
    sheet.hidden_too = false;
    let (kind, show_master) = match &sheet.own {
        Own::Layout(layout) => (TemplateKind::Layout, layout.show_master_shapes),
        Own::Master(_) => (TemplateKind::Master, true),
        Own::Slide(_) | Own::Notes(_) => return Ok(None),
    };
    let part = sheet.part.clone();
    let mut elements = Vec::new();
    if kind == TemplateKind::Layout && show_master {
        if let Some((master, at)) = &sheet.master {
            sheet.template(&master.sheet.shapes, at, Layer::Master, &mut elements);
        }
    }
    let own = sheet.own_shapes();
    sheet.template(own, &part, sheet.layer, &mut elements);
    let mut placeholders = Vec::new();
    for (index, node) in own.iter().enumerate() {
        if placeholder::of(node).is_none() {
            continue;
        }
        if let Some(element) = sheet.element(node, &[index], (&part, Holder::Shape), sheet.layer, &mut Vec::new()) {
            placeholders.push(elements.len());
            elements.push(element);
        }
    }
    let own_sheet = match &sheet.own {
        Own::Layout(layout) => &layout.sheet,
        Own::Master(master) => &master.sheet,
        Own::Slide(_) | Own::Notes(_) => return Ok(None),
    };
    let above = match kind {
        TemplateKind::Layout => sheet.master.as_ref().map(|(m, p)| (&m.sheet, p.as_str())),
        TemplateKind::Master => None,
    };
    let background = sheet.first_background([Some((own_sheet, part.as_str())), above]);
    Ok(Some(ResolvedTemplate {
        template: template.clone(),
        kind,
        view: ResolvedSlide {
            id: 0,
            background,
            show_master_shapes: show_master,
            elements,
        },
        placeholders,
    }))
}

#[cfg(test)]
mod tests;
