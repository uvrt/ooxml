//! Owns: which face of a set draws a character that a text's own face lacks ([`Selector`]): of
//! the faces that have it, the one the application falls back to or its substitute
//! (`ooxml_fonts::FallbackOrder`, the table the text is measured by), then one in the text's
//! style, then the nearest weight (a variable face has every weight of its axis), then stretch,
//! then by family name, face name and file -- never by the order the faces were loaded or
//! found in. [`LAST`] draws only what no other face has. A set's choices are kept with it ([`Choices`]).
//!
//! Must not: decide what an application falls back to (`ooxml-fonts` does), or shape text.

use ooxml_fonts::{fallback_script, FallbackOrder, FallbackScript};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// How many choices a set keeps before it starts again.
const KEPT: usize = 4096;
/// How many faces a choice lists: the best, and those after it where that one does not shape it.
const LISTED: usize = 4;

/// The family asked after every other, which the font package has for the arrows and maths signs none
/// of its others has (decision maths-font-last-2027-01-01): a character drawn without it stays as it was.
const LAST: &str = "Noto Sans Math";

/// Whether [`LAST`] is not to draw `ch` in a text that does not name it: it has the Arabic letters of
/// formulas only, unjoined, so an Arabic word would be drawn in pieces.
fn left_out(ch: char) -> bool {
    fallback_script(ch) == Some(FallbackScript::Arabic) || ('\u{1EE00}'..='\u{1EEFF}').contains(&ch)
}

/// What a choice depends on: the character, and the style, weight and stretch the text asks for.
type Asked = (char, usvg::FontStyle, u16, usvg::FontStretch);

/// The faces that draw each character asked for so far, best first.
#[derive(Debug, Default)]
pub(crate) struct Choices {
    kept: Mutex<HashMap<Asked, Arc<[fontdb::ID]>>>,
}

/// An application's fallback in one font set.
#[derive(Debug, Clone)]
pub(crate) struct Selector {
    pub(crate) order: FallbackOrder,
    pub(crate) choices: Arc<Choices>,
}

/// How far a face's style is from the one asked for: the slanted ones stand in for each other
/// first.
fn style_distance(asked: usvg::FontStyle, face: fontdb::Style) -> u8 {
    use usvg::FontStyle::{Italic, Normal, Oblique};
    match (asked, face) {
        (Normal, fontdb::Style::Normal) | (Italic, fontdb::Style::Italic) | (Oblique, fontdb::Style::Oblique) => 0,
        (Normal, _) | (_, fontdb::Style::Normal) => 2,
        _ => 1,
    }
}

/// How far a face's weight is from the one asked for: none within a variable face's axis.
fn weight_distance(font: &skrifa::FontRef<'_>, own: u16, asked: u16) -> u16 {
    use skrifa::MetadataProvider;
    let Some(axis) = font.axes().get_by_tag(skrifa::Tag::new(b"wght")) else {
        return own.abs_diff(asked);
    };
    let wanted = f32::from(asked);
    // a weight axis lies within 1 to 1000
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let short = (axis.min_value() - wanted).max(wanted - axis.max_value()).max(0.0) as u16;
    short
}

/// A candidate's standing, the least best: whether it is [`LAST`]'s, its place among the
/// application's families, its style's, weight's and stretch's distance, and what tells two such
/// faces apart on any machine.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Standing {
    last: bool,
    family: usize,
    style: u8,
    weight: u16,
    stretch: u16,
    name: String,
    face: String,
    file: String,
    index: u32,
}

impl Choices {
    /// The faces for `asked`, by `rank` where not kept.
    fn listed(&self, asked: Asked, rank: impl FnOnce() -> Vec<fontdb::ID>) -> Arc<[fontdb::ID]> {
        let kept = |m: &Mutex<HashMap<Asked, Arc<[fontdb::ID]>>>| {
            m.lock().unwrap_or_else(PoisonError::into_inner).get(&asked).cloned()
        };
        if let Some(found) = kept(&self.kept) {
            return found;
        }
        let found: Arc<[fontdb::ID]> = rank().into();
        let mut all = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if all.len() >= KEPT {
            all.clear();
        }
        all.insert(asked, Arc::clone(&found));
        found
    }
}

impl Selector {
    /// usvg's fallback selector: the best face of the set that has the character and was not
    /// tried.
    pub(crate) fn boxed(self) -> usvg::FallbackSelectionFn<'static> {
        Box::new(move |ch, font, tried, database| {
            let asked = (ch, font.style(), font.weight(), font.stretch());
            let listed = self.choices.listed(asked, || self.ranked(asked, database));
            listed.iter().copied().find(|id| !tried.contains(id))
        })
    }

    /// The faces of `database` that have the character, best first.
    fn ranked(&self, (ch, style, weight, stretch): Asked, database: &fontdb::Database) -> Vec<fontdb::ID> {
        let families = self.order.drawn_families(ch);
        let mut found: Vec<(Standing, fontdb::ID)> = database
            .faces()
            .filter_map(|face| {
                let named = |f: &str| face.families.iter().any(|(n, _)| n.eq_ignore_ascii_case(f));
                let last = named(LAST);
                if last && left_out(ch) {
                    return None;
                }
                let weight = database.with_face_data(face.id, |data, index| {
                    let font = skrifa::FontRef::from_index(data, index).ok()?;
                    skrifa::charmap::Charmap::new(&font).map(ch)?;
                    Some(weight_distance(&font, face.weight.0, weight))
                })??;
                let standing = Standing {
                    last,
                    family: families.iter().position(|f| named(f)).unwrap_or(families.len()),
                    style: style_distance(style, face.style),
                    weight,
                    stretch: (stretch as u16).abs_diff(face.stretch as u16),
                    name: face.families.first().map(|(n, _)| n.clone()).unwrap_or_default(),
                    face: face.post_script_name.clone(),
                    file: crate::withheld::source_path(&face.source)
                        .unwrap_or_default()
                        .to_owned(),
                    index: face.index,
                };
                Some((standing, face.id))
            })
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        // a variable face filed at several weights is one face
        found.dedup_by(|a, b| !a.0.file.is_empty() && (&a.0.file, a.0.index) == (&b.0.file, b.0.index));
        found.into_iter().take(LISTED).map(|(_, id)| id).collect()
    }
}
