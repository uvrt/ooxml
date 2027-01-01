//! Owns: the looks of shapes that come from another deck, with their slide, layout or master or from a
//! sample ([`Arrival`]), by whose look that sheet has (`ooxml_slides::table_style_import::Look`, as for
//! its tables):
//!
//! - in the deck's look, a shape whose look the deck has by that name is put in the deck's, piece by
//!   piece as by a change of it ([`super::follow`]): what was its own stays, told by the default of the
//!   template it was made in, and a piece the deck's look does not say goes to this template's (not a
//!   picture that fills that one);
//! - one whose look the deck does not have keeps its formatting, and its record goes;
//! - on a sheet that keeps its own look a shape keeps its formatting, and its record only where both
//!   decks' looks of the name say the same: a change of this deck's would reach it else;
//! - an icon is another image in another colour, so it takes the look once it is in the deck
//!   ([`Arrival::icons`]);
//! - a record or a look not read here (a later version's) is left alone.
//!
//! Must not: find whose look a sheet has, or word a reply.

use super::defined::by_default;
use super::follow::{bare, bare_of, followed, made_of, within, Under};
use super::icons::Icons;
use super::words::LookWords;
use crate::edit::Working;
use crate::shapes::look::Style;
use ooxml_slides::looks::{default_look, home, kept, with_worn, KeptLook, Worn};
use ooxml_slides::new_look::NewLook;
use ooxml_slides::reshape::shape_at;
use ooxml_slides::table_style_import::Look;
use ooxml_slides::{Deck, SlidesError};
use ooxml_tools::ToolError;
use ooxml_tools_pictures::PictureInputs;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::local;
use ooxml_xml::Element;
use std::sync::Arc;

const WHERE: &str = "tools-slides:arrive";
/// What holds shapes, but for a group.
const HOLDERS: [&str; 5] = ["cSld", "spTree", "AlternateContent", "Choice", "Fallback"];

/// The looks of two decks, for shapes that come from one into the other.
pub(crate) struct Arrival {
    whose: Look,
    theirs: Vec<KeptLook>,
    ours: Vec<KeptLook>,
    /// The theme (`a:theme`) the shapes were made in, and the one they are drawn with here.
    from: Template,
    here: Template,
}

/// A theme, and the look its deck gives new shapes by default.
type Template = (Option<Arc<Element>>, Option<KeptLook>);

impl Arrival {
    /// For shapes of a sheet of `source` drawn with its theme `from`, that come onto one of
    /// `working`'s deck drawn with `here`.
    ///
    /// # Errors
    /// A theme that cannot be read.
    pub(crate) fn new(
        working: &mut Working,
        here: Option<&str>,
        (source, from): (&Deck, Option<&str>),
        whose: Look,
    ) -> Result<Arrival, ToolError> {
        let internal = |e: &SlidesError| ToolError::internal(e.to_string(), WHERE);
        let deck = working.deck_now()?;
        if let Some(theme) = home(&deck).map_err(|e| internal(&e))? {
            working.depends_on(&theme);
        }
        let from = from.map(|theme| source.package().tree(theme)).transpose();
        let from = from.map_err(|e| ToolError::internal(e.to_string(), WHERE))?.flatten();
        let default = by_default(working, here)?;
        let here = here.map(|theme| working.tree(theme)).transpose()?;
        let their_home = home(source).map_err(|e| internal(&e))?;
        let their_home = their_home.map(|theme| source.package().tree(&theme)).transpose();
        let their_home = their_home
            .map_err(|e| ToolError::internal(e.to_string(), WHERE))?
            .flatten();
        Ok(Arrival {
            whose,
            theirs: kept(source).map_err(|e| internal(&e))?,
            ours: kept(&deck).map_err(|e| internal(&e))?,
            from: (
                from.map(|tree| Arc::clone(tree.root())),
                their_home.and_then(|tree| default_look(tree.root())),
            ),
            here: (here.map(|tree| Arc::clone(tree.root())), default),
        })
    }

    /// `root` (a slide, layout or master) with its shapes in the looks they have here, where that changes
    /// one; of each whose formatting changed the look's name here added to `told`.
    pub(crate) fn dressed(&self, root: &Element, told: &mut Vec<String>) -> Option<Element> {
        let mut owned = Owned::open(root);
        self.each(&mut owned, (1.0, 1.0), told).then(|| owned.close())
    }

    /// The icons of `part`, which its [`Arrival::dressed`] root is in, in the colour and size their looks give
    /// here, and the tiles behind them as large as that takes, an icon's PNG drawn with `pictures`; each
    /// coloured again where `anew`, as this deck's theme may have other colours under the same names. The names
    /// of the looks of the icons that changed are added to `told`.
    ///
    /// # Errors
    /// The part; an image that cannot be read or stored.
    pub(crate) fn icons(
        &self,
        working: &mut Working,
        part: &str,
        (pictures, anew): (PictureInputs<'_>, bool),
        told: &mut Vec<String>,
    ) -> Result<(), ToolError> {
        if self.whose == Look::Source {
            return Ok(());
        }
        let looks: Vec<(&str, LookWords)> = self
            .ours
            .iter()
            .filter_map(|look| Some((look.name.as_str(), LookWords::kept(&look.words)?)))
            .collect();
        let named = |worn: &Worn| looks.iter().find(|(name, _)| same_name(name, &worn.look));
        let tree = working.tree(part)?;
        let index = working.index(&tree);
        let turn = |worn: &Worn| named(worn).map(|(_, look)| (None, look));
        for (local, came) in Icons::new(pictures, anew).follow(working, part, turn)? {
            let worn = index
                .find(&local)
                .and_then(|one| Worn::of(shape_at(tree.root(), &one.path)?));
            let icon = worn.filter(|worn| came.followed && worn.of == Worn::ICON);
            told.extend(icon.and_then(|worn| named(&worn)).map(|(name, _)| (*name).to_owned()));
        }
        Ok(())
    }

    fn each(&self, element: &mut Owned, scale: (f64, f64), told: &mut Vec<String>) -> bool {
        let mut changed = false;
        for (at, name) in element.elements() {
            let group = name == "grpSp";
            if !group && !HOLDERS.contains(&name.as_str()) && !is_shape(&name) {
                continue;
            }
            let Some(read) = element.read(at).filter(|read| wears(read)) else {
                continue;
            };
            if is_shape(&name) {
                if let Some(new) = self.one(&read, scale, told) {
                    element.remove(at);
                    element.insert(at, Owned::open(&new));
                    changed = true;
                }
                continue;
            }
            let scale = if group { within(scale, &read) } else { scale };
            if let Some(inner) = element.at(at) {
                changed |= self.each(inner, scale, told);
            }
        }
        changed
    }

    /// `shape`, shown `scale` larger than it says, as it is here; `None` where it stays as it is.
    fn one(&self, shape: &Element, scale: (f64, f64), told: &mut Vec<String>) -> Option<Element> {
        let worn = Worn::of(shape)?;
        let named = |looks: &[KeptLook]| looks.iter().find(|look| same_name(&look.name, &worn.look)).cloned();
        let Some(ours) = named(&self.ours) else {
            return with_worn(shape, None);
        };
        if self.whose == Look::Source {
            let alike = named(&self.theirs).is_some_and(|theirs| alike(&theirs.words, &ours.words));
            return if alike { None } else { with_worn(shape, None) };
        }
        let is = LookWords::kept(&ours.words)?;
        let gave = LookWords::kept(&worn.gave).unwrap_or_default();
        let made = made_of(shape);
        let default = |(theme, default): &Template| {
            bare_of(&worn.of)
                .unwrap_or_else(|| NewLook::of_template(theme.as_deref(), made, default.as_ref()).given_to(&bare(made)))
        };
        let style = self.here.0.as_ref().and_then(|theme| Style::stated_by(shape, theme));
        let under = Under {
            made,
            // (a picture there is the theme's: this sheet has no relationship to it)
            base: &without_picture(&default(&self.here)),
            from: &default(&self.from),
            style: style.as_ref(),
            scale,
        };
        let (after, came) = followed(shape, &worn, (&gave, &is), &under)?;
        if came.followed {
            told.push(ours.name);
        }
        (after != *shape).then_some(after)
    }
}

/// Whether two looks say the same, as read; where one is not read here, as written.
fn alike(one: &str, other: &str) -> bool {
    match (LookWords::kept(one), LookWords::kept(other)) {
        (Some(one), Some(other)) => one == other,
        _ => one == other,
    }
}

fn is_shape(name: &str) -> bool {
    matches!(name, "sp" | "cxnSp" | "pic")
}

/// Whether `root` (a slide, layout or master) has a shape with a look.
pub(crate) fn has_looks(root: &Element) -> bool {
    root.child_elements().any(|element| wears(element))
}

/// Whether `element` is a shape with a look, or holds one.
fn wears(element: &Element) -> bool {
    let name = local(element);
    (is_shape(name) && Worn::of(element).is_some())
        || ((name == "grpSp" || HOLDERS.contains(&name)) && has_looks(element))
}

fn without_picture(shape: &Element) -> Element {
    let mut shape = Owned::open(shape);
    if let Some(properties) = shape.child("spPr") {
        if let Some(at) = properties.place("blipFill") {
            properties.remove(at);
        }
    }
    shape.close()
}

/// The looks among `dressed` that shapes of `after`, members of groups too, have as `before`, the same
/// shape before it, had not: one for each.
pub(crate) fn taken(before: Option<&Element>, after: &Element, dressed: &[String]) -> Vec<String> {
    fn records(element: &Element, out: &mut Vec<Worn>) {
        out.extend(Worn::of(element));
        if local(element) == "grpSp" {
            element.child_elements().for_each(|member| records(member, out));
        }
    }
    let (mut had, mut has) = (Vec::new(), Vec::new());
    if let Some(before) = before {
        records(before, &mut had);
    }
    records(after, &mut has);
    let new = has.iter().filter(|worn| !had.contains(worn));
    new.filter_map(|worn| dressed.iter().find(|look| same_name(look, &worn.look)).cloned())
        .collect()
}

/// Whether two names are one look's.
fn same_name(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}
