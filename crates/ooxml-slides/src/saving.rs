//! Owns: the package a deck is saved as (pptx-agent 0.1's `write_replacements`): its own,
//! with its redline copies where it has a redline ([`Redlined`]: [`crate::redline`]'s plan
//! of each slide against its base, marked by the redline diff), `app.xml` brought up to date
//! with the slides as saved, copies counted ([`crate::app::saved_with_app`]), and the main
//! part's content type a presentation's or a template's as the save asks ([`saved_as`]),
//! plain or macro-enabled as the deck is: a macro-enabled deck stays one (0.1's
//! `wanted_content_type` with `macro=None`). A main part of another type (a slide show, an
//! add-in) is left as it is. The one home of both saves (the application's and
//! `save_document`'s).
//!
//! Must not: change the deck, or decide a file's name.

use crate::app::saved_with_app;
use crate::deck::Deck;
use crate::redline::{planned, with_copies_from, Based, Diff};
use crate::SlidesError;
use ooxml_opc::write::with_retyped;
use ooxml_opc::Package;

const OOXML: &str = "application/vnd.openxmlformats-officedocument.";

/// The main part's content type of a deck kind (ooxml-common's `KINDS`): by whether it is
/// macro-enabled and whether it is a template.
fn main_type(macros: bool, template: bool) -> String {
    match (macros, template) {
        (false, false) => format!("{OOXML}presentationml.presentation.main+xml"),
        (false, true) => format!("{OOXML}presentationml.template.main+xml"),
        (true, false) => "application/vnd.ms-powerpoint.presentation.macroEnabled.main+xml".to_owned(),
        (true, true) => "application/vnd.ms-powerpoint.template.macroEnabled.main+xml".to_owned(),
    }
}

/// A save's redline: the versions its slides are compared with and which is whose.
pub struct Redlined<'a> {
    /// The save, as a copy's mark names it: `<nonce>-<seq>`.
    pub save: &'a str,
    /// The bases; the first the whole deck's.
    pub bases: &'a [Based<'a>],
    /// The base (an index into `bases`) of each slide by `p:sldId`.
    pub base_of: &'a dyn Fn(u32) -> usize,
}

/// The package a save writes, and the redline copies in it.
#[derive(Debug, Clone)]
pub struct SavedAs {
    /// The package.
    pub package: Package,
    /// The copies it holds.
    pub copies: usize,
}

/// The package `deck` (opened as `opened`: the package whose slides its `app.xml` describes)
/// saves as: a template where `template`, else a presentation; with `redline`, with its
/// copies.
///
/// # Errors
/// When a part cannot be read or written; the redline's.
pub fn saved_as(
    deck: &Deck,
    opened: &Deck,
    template: bool,
    redline: Option<&Redlined<'_>>,
) -> Result<SavedAs, SlidesError> {
    let (deck, copies) = match redline {
        Some(redline) => with_redline(deck, redline)?,
        None => (deck.clone(), 0),
    };
    let package = saved_with_app(&deck, opened)?;
    Ok(SavedAs {
        package: retyped(package, deck.presentation(), template)?,
        copies,
    })
}

/// `deck` with the copies `redline` plans, and how many.
fn with_redline(deck: &Deck, redline: &Redlined<'_>) -> Result<(Deck, usize), SlidesError> {
    let Some(whole) = redline.bases.first() else {
        return Ok((deck.clone(), 0));
    };
    let now = deck.package();
    let packages: Vec<&Package> = redline.bases.iter().map(|b| b.package).collect();
    let entries = planned(now, &packages, redline.base_of)?;
    if entries.is_empty() {
        return Ok((deck.clone(), 0));
    }
    let diff = Diff::between(now, whole.package)?;
    let package = with_copies_from(now, redline.bases, redline.save, &entries, Some(&diff))?;
    Ok((Deck::read(package)?, entries.len()))
}

/// `package` with its main part `main` typed a template's where `template`, else a
/// presentation's, macro-enabled as it is.
fn retyped(package: Package, main: &str, template: bool) -> Result<Package, SlidesError> {
    let Some(current) = package.content_types()?.of(main).map(str::to_owned) else {
        return Ok(package);
    };
    let Some(macros) = [false, true]
        .into_iter()
        .find(|&m| [false, true].iter().any(|&t| main_type(m, t) == current))
    else {
        return Ok(package);
    };
    let wanted = main_type(macros, template);
    if wanted == current {
        return Ok(package);
    }
    Ok(with_retyped(&package, main, &wanted)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use ooxml_opc::Limits;
    use std::sync::Arc;

    const SAMPLE: &[u8] = include_bytes!("../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");

    fn deck(package: Package) -> Deck {
        Deck::read(package).unwrap()
    }

    fn main_of(package: &Package, deck: &Deck) -> String {
        package
            .content_types()
            .unwrap()
            .of(deck.presentation())
            .unwrap()
            .to_owned()
    }

    #[test]
    fn a_template_is_saved_with_a_templates_type_and_back() {
        let opened = deck(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap());
        let same = saved_as(&opened, &opened, false, None).unwrap().package;
        assert_eq!(main_of(&same, &opened), main_type(false, false));
        assert_eq!(
            same.tree("[Content_Types].xml").unwrap().unwrap().write(),
            opened.package().tree("[Content_Types].xml").unwrap().unwrap().write()
        );
        let template = saved_as(&opened, &opened, true, None).unwrap().package;
        assert_eq!(main_of(&template, &opened), main_type(false, true));
        let back = deck(template);
        assert_eq!(
            main_of(&saved_as(&back, &opened, false, None).unwrap().package, &back),
            main_type(false, false)
        );
    }

    #[test]
    fn a_macro_enabled_deck_stays_macro_enabled() {
        let opened = deck(Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap());
        let pptm = deck(with_retyped(opened.package(), opened.presentation(), &main_type(true, false)).unwrap());
        let potm = saved_as(&pptm, &opened, true, None).unwrap().package;
        assert_eq!(main_of(&potm, &pptm), main_type(true, true));
    }
}
