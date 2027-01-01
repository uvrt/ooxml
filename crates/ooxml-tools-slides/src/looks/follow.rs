//! Owns: the shapes that have a look following it when it changes ([`follow`]), on slides, layouts and
//! masters, in groups too, piece by piece (fill, line, corner, shadow, text):
//!
//! - a piece follows where the shape's record does not say it was the call's own, and the shape still
//!   has what the record says the look gave, compared as values ([`pieces`]); else it is the
//!   shape's own from then on, whole, and stays;
//! - a piece the look says for the first time is given where the shape has nothing of its own there
//!   (its style's and the template's default are not its own); one it no longer says goes back to the
//!   template's default, as a new shape gets it;
//! - a text's colour is chosen for the fill behind it: a shape that keeps a fill of its own keeps its
//!   text's colour too;
//! - a shape pasted with its source's formatting follows nothing ([`Following::pasted`]);
//! - a text of a drawing follows its look's text alone, a shape of one has SVG's black and no line where
//!   nothing said them; the tile behind an icon has a tile's default ([`bare_of`]) and no text, a picture
//!   its line, corner and shadow; an icon, and a tile's size, follow by [`super::icons`];
//! - a record that is not read here (a later version's) leaves its shape alone.
//!
//! A look taken away leaves each shape its formatting and takes its record.
//!
//! Must not: read or keep the deck's looks, or word a reply (`crate::slides::looks`).

use super::defined::by_default;
use super::icons::{Icons, Turn};
use super::wear::{DeckLook, ROUNDED, SQUARE};
use super::words::{LookWords, Piece, TextWords};
use crate::edit::Working;
use crate::place::Host;
use crate::shapes::glued::drawingml_like;
use crate::shapes::icon::bare_tile;
use crate::shapes::look::Style;
use crate::shapes::new_look::{begun, theme_part};
use ooxml_colour::spec::ColourSpec;
use ooxml_drawingml::shape_props::{preset_geometry, Transform};
use ooxml_slides::default_text::Made;
use ooxml_slides::looks::{may_have_worn, with_worn, Worn};
use ooxml_slides::new_look::NewLook;
use ooxml_slides::new_shapes::{drawn_by, is_line, text_box, Autofit, Look as Drawn, NewShape};
use ooxml_slides::reshape::shape_at;
use ooxml_slides::{Deck, LedgerKey, Sheet};
use ooxml_tools::ToolError;
use ooxml_tools_pictures::PictureInputs;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::Element;
use pieces::{Following, Step};
use std::collections::BTreeSet;
use std::sync::Arc;

const WHERE: &str = "tools-slides:follow";

/// A look changed, made or taken away.
pub(crate) struct Change<'a> {
    pub name: &'a str,
    /// What it said.
    pub was: LookWords,
    /// What it says; `None` where it is taken away.
    pub is: Option<LookWords>,
}

/// What a change came to.
#[derive(Debug, Default)]
pub(crate) struct Reach {
    /// How many shapes changed with their look, and the sheets they are on (`s:256`, `L2`).
    pub shapes: usize,
    pub sheets: Vec<String>,
    /// The shapes that keep a piece of their own where the look changed it.
    pub kept: Vec<String>,
    /// How many shapes lost the record of a look taken away.
    pub freed: usize,
    /// How many have a record that is not read here.
    pub unread: usize,
}

/// The shapes that have a look of `changes` made to follow it; an icon's PNG drawn with `pictures`.
///
/// # Errors
/// A part that cannot be read.
pub(crate) fn follow(
    working: &mut Working,
    changes: &[Change<'_>],
    pictures: PictureInputs<'_>,
) -> Result<Reach, ToolError> {
    let deck = working.deck().clone();
    let mut reach = Reach::default();
    let mut defaults = Defaults::default();
    let mut icons = Icons::new(pictures, false);
    for host in hosts(&deck)? {
        // (a shape given the look meanwhile is a member more)
        working.reads_members(&host.part);
        if !may_have_worn(&deck, &host.part).map_err(|e| internal(&e))? {
            continue;
        }
        let tree = working.tree(&host.part)?;
        let index = working.index(&tree);
        let theme = theme_part(working, &host.part);
        let (mut followed_here, mut kept_here) = (BTreeSet::new(), BTreeSet::new());
        for one in index.shapes() {
            let Some(shape) = shape_at(tree.root(), &one.path) else {
                continue;
            };
            let worn = Worn::of(shape);
            let change = worn.as_ref().and_then(|worn| change_of(changes, worn));
            let (Some(worn), Some(change)) = (worn, change) else {
                continue;
            };
            let Some(is) = &change.is else {
                working.change_shape(&host.part, &one.local, |shape| Some((with_worn(shape, None)?, ())))?;
                reach.freed += 1;
                continue;
            };
            if worn.of == Worn::ICON {
                continue;
            }
            let sheet = (host.part.as_str(), theme.as_deref());
            let came = turned(working, &mut defaults, sheet, &one.local, (&worn, (&change.was, is)))?;
            match came {
                None => reach.unread += 1,
                Some(came) => {
                    followed_here.extend(came.followed.then(|| one.local.clone()));
                    kept_here.extend(came.kept.then(|| one.local.clone()));
                }
            }
        }
        for (local, came) in icons.follow(working, &host.part, |worn| turn_of(changes, worn))? {
            // (a tile that is not read here is counted already)
            reach.unread += usize::from(came.unread && !followed_here.contains(&local));
            followed_here.extend(came.followed.then(|| local.clone()));
            kept_here.extend(came.kept.then_some(local));
        }
        reach.shapes += followed_here.len();
        let order = index.shapes().iter().filter(|one| kept_here.contains(&one.local));
        reach.kept.extend(order.map(|one| host.address(&one.local)));
        if !followed_here.is_empty() {
            reach.sheets.push(host.place());
        }
    }
    Ok(reach)
}

/// The shape `local` of the sheet `part`, drawn with `theme`, whose record is `worn` and whose look said
/// `was`, made to follow what that `is`; `None` where its record is not read here, or it is gone.
fn turned(
    working: &mut Working,
    defaults: &mut Defaults,
    (part, theme): (&str, Option<&str>),
    local: &str,
    (worn, (was, is)): (&Worn, (&LookWords, &LookWords)),
) -> Result<Option<Came>, ToolError> {
    let tree = working.tree(part)?;
    let index = working.index(&tree);
    let Some(path) = index.find(local).map(|one| &one.path) else {
        return Ok(None);
    };
    let Some(shape) = shape_at(tree.root(), path) else {
        return Ok(None);
    };
    let made = made_of(shape);
    let goes_back = is.fill.is_none() && worn.gave.contains(Piece::Fill.name());
    let base = match bare_of(&worn.of) {
        Some(bare) => Arc::new(bare),
        None => defaults.of(working, (part, theme), made, goes_back)?,
    };
    let style = match (theme, styled(shape)) {
        (Some(theme), true) => Style::stated_by(shape, working.tree(theme)?.root()),
        _ => None,
    };
    let under = Under {
        made,
        base: &base,
        from: &base,
        style: style.as_ref(),
        scale: scale(tree.root(), path),
    };
    working.change_shape(part, local, |shape| followed(shape, worn, (was, is), &under))
}

/// What the look the shape `local` of `part` has gave it and `look` says nothing of, given back: the
/// template's default, as where a look no longer says it.
///
/// # Errors
/// The part.
pub(super) fn given_back(working: &mut Working, (part, local): (&str, &str), look: &DeckLook) -> Result<(), ToolError> {
    let tree = working.tree(part)?;
    let path = working.index(&tree).find(local).map(|one| one.path.clone());
    let worn = path.and_then(|path| Worn::of(shape_at(tree.root(), &path)?));
    let Some((gave, worn)) = worn.and_then(|worn| Some((LookWords::kept(&worn.gave)?, worn))) else {
        return Ok(());
    };
    let stays = look.of_it(&gave);
    if stays == gave || worn.of == Worn::ICON {
        return Ok(());
    }
    let theme = theme_part(working, part);
    let sheet = (part, theme.as_deref());
    turned(
        working,
        &mut Defaults::default(),
        sheet,
        local,
        (&worn, (&gave, &stays)),
    )?;
    Ok(())
}

/// The one of `changes` that is of the look `worn` has.
fn change_of<'c, 'a>(changes: &'c [Change<'a>], worn: &Worn) -> Option<&'c Change<'a>> {
    let name = worn.look.to_lowercase();
    changes.iter().find(|change| change.name.to_lowercase() == name)
}

/// What the look `worn` has said before `changes` and says now.
fn turn_of<'c>(changes: &'c [Change<'_>], worn: &Worn) -> Option<Turn<'c>> {
    let change = change_of(changes, worn)?;
    Some((Some(&change.was), change.is.as_ref()?))
}

/// A new shape of each kind in the template's default, by its theme's part.
#[derive(Default)]
struct Defaults {
    made: Vec<(Option<String>, Made, Arc<Element>, bool)>,
}

impl Defaults {
    /// A new shape `made` for `part`, drawn with `theme`; where its `filling` is given back and is a
    /// picture, related from `part`.
    fn of(
        &mut self,
        working: &mut Working,
        (part, theme): (&str, Option<&str>),
        made: Made,
        filling: bool,
    ) -> Result<Arc<Element>, ToolError> {
        let known = self
            .made
            .iter()
            .find(|(of, kind, ..)| of.as_deref() == theme && *kind == made);
        let (base, related) = match known {
            Some((.., base, related)) => (Arc::clone(base), *related),
            None => {
                let tree = theme.map(|theme| working.tree(theme)).transpose()?;
                let default = by_default(working, theme)?;
                let look = NewLook::of_template(tree.as_ref().map(|tree| &**tree.root()), made, default.as_ref());
                let (base, related) = (Arc::new(look.given_to(&bare(made))), look.is_related());
                self.made
                    .push((theme.map(str::to_owned), made, Arc::clone(&base), related));
                (base, related)
            }
        };
        match related && filling {
            true => Ok(Arc::new(begun(working, part, theme, made, &bare(made))?.0)),
            false => Ok(base),
        }
    }
}

/// Every slide, layout and master of `deck`.
fn hosts(deck: &Deck) -> Result<Vec<Host>, ToolError> {
    let slides = deck.slides().iter().map(|slide| Host {
        part: slide.part.clone(),
        sheet: Sheet::Slide(slide.id),
        key: LedgerKey::Slide(slide.id),
    });
    let (layouts, masters) = (deck.layouts(), deck.masters());
    let layouts = layouts.map_err(|e| internal(&e))?.into_iter();
    let above = layouts.chain(masters.map_err(|e| internal(&e))?).map(|template| Host {
        key: LedgerKey::Part(template.part.clone()),
        part: template.part,
        sheet: template.key,
    });
    Ok(slides.chain(above).collect())
}

/// Whether the theme gives `shape` effects by its style.
fn styled(shape: &Element) -> bool {
    let reference = child(shape, "style").and_then(|style| child(style, "effectRef"));
    reference.and_then(|r| attr(r, "idx")).is_some_and(|index| index != "0")
}

/// The preset `properties` (a shape's) have.
fn preset_of(properties: &Element) -> Option<&str> {
    attr(child(properties, "prstGeom")?, "prst")
}

/// Whose default in the template `shape` has.
pub(super) fn made_of(shape: &Element) -> Made {
    let about = child(shape, "nvSpPr").and_then(|about| child(about, "cNvSpPr"));
    if about
        .and_then(|about| attr(about, "txBox"))
        .is_some_and(|on| on == "1" || on == "true")
    {
        return Made::TextBox;
    }
    let properties = child(shape, "spPr");
    let preset = properties.and_then(preset_of);
    let open = properties.and_then(|p| child(p, "custGeom")).is_some_and(|geometry| {
        let mut paths = child(geometry, "pathLst")
            .into_iter()
            .flat_map(|list| children(list, "path"));
        !paths.any(|path| child(path, "close").is_some())
    });
    match local(shape) == "cxnSp" || open || preset.is_some_and(is_line) {
        true => Made::Line,
        false => Made::Shape,
    }
}

/// A new shape of its kind, before the template's default.
pub(super) fn bare(made: Made) -> Element {
    let shape = NewShape {
        id: 1,
        name: "",
        frame: Transform::default(),
        language: "",
    };
    match made {
        Made::TextBox => text_box(&shape, Autofit::None),
        Made::Shape => drawn_by(&shape, |a| preset_geometry(a, SQUARE, &[]), Drawn::Area),
        Made::Line => drawn_by(&shape, |a| preset_geometry(a, "line", &[]), Drawn::Line),
    }
}

/// What lies under the look of a shape whose record is `of` a kind that has not the template's default: a
/// tile's own, nothing for a picture or a placeholder.
pub(super) fn bare_of(of: &str) -> Option<Element> {
    match of {
        Worn::TILE => Some(bare_tile()),
        // (what states nothing of a fill, a line, a shadow or a text's format)
        Worn::PICTURE | Worn::PLACEHOLDER => Some(bare(Made::Shape)),
        _ => None,
    }
}

/// Whether `shape`, whose record is `worn`, was pasted with its source's formatting ([`Following::pasted`]).
pub(super) fn is_pasted(shape: &Element, worn: &Worn) -> bool {
    let (Some(gave), Some(properties)) = (LookWords::kept(&worn.gave), child(shape, "spPr")) else {
        return false;
    };
    let under = Under {
        made: Made::Shape,
        base: shape,
        from: shape,
        style: None,
        scale: (1.0, 1.0),
    };
    let following = Following {
        shape: properties,
        base: properties,
        from: properties,
        a: &drawingml_like(shape),
        gave: &gave,
        is: &gave,
        under: &under,
        drawn: false,
    };
    following.pasted(shape)
}

/// How much larger the groups around the shape at `path` show it, across and down.
pub(crate) fn scale(root: &Element, path: &[usize]) -> (f64, f64) {
    let groups = (1..path.len()).filter_map(|depth| shape_at(root, path.get(..depth)?));
    groups.fold((1.0, 1.0), within)
}

/// How much larger a member of `group` is shown, where the group itself is shown `scale` larger.
pub(super) fn within((across, down): (f64, f64), group: &Element) -> (f64, f64) {
    let own = || {
        let frame = child(child(group, "grpSpPr")?, "xfrm")?;
        let of = |tag: &str, side: &str| attr(child(frame, tag)?, side)?.parse::<f64>().ok().filter(|n| *n > 0.0);
        Some((
            of("ext", "cx")? / of("chExt", "cx")?,
            of("ext", "cy")? / of("chExt", "cy")?,
        ))
    };
    let (x, y) = own().unwrap_or((1.0, 1.0));
    (across * x, down * y)
}

/// What lies under the look of a shape.
pub(super) struct Under<'a> {
    pub made: Made,
    /// A new shape of its kind in the template's default.
    pub base: &'a Element,
    /// One in the default of the template it was made in, by which what is not its own is told:
    /// another where it comes from another deck.
    pub from: &'a Element,
    /// The effects its style gives it.
    pub style: Option<&'a Style>,
    /// As [`scale`].
    pub scale: (f64, f64),
}

/// What became of a shape: whether a piece followed, and whether it keeps one of its own where the look
/// changed.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Came {
    pub followed: bool,
    pub kept: bool,
}

/// What a shape whose record is `of` such a kind has of a look; `None` for a kind not known here.
fn pieces_of(of: &str, made: Made) -> Option<&'static [Piece]> {
    Some(match (of, made) {
        (Worn::TEXT, _) => &[Piece::Text],
        (Worn::TILE, _) => &[Piece::Fill, Piece::Line, Piece::Corner, Piece::Shadow],
        (Worn::PICTURE, _) => &[Piece::Line, Piece::Corner, Piece::Shadow],
        ("" | Worn::DRAWN, Made::Line) => &[Piece::Line, Piece::Shadow],
        ("" | Worn::DRAWN | Worn::PLACEHOLDER, _) => {
            &[Piece::Fill, Piece::Line, Piece::Corner, Piece::Shadow, Piece::Text]
        }
        _ => return None,
    })
}

/// `shape`, whose look said `was` and now `is`, following it, its record written anew. `None` where its record is not read here.
pub(super) fn followed(
    shape: &Element,
    worn: &Worn,
    (was, is): (&LookWords, &LookWords),
    under: &Under<'_>,
) -> Option<(Element, Came)> {
    let gave = match worn.gave.trim() {
        "" => LookWords::default(),
        words => LookWords::kept(words)?,
    };
    let mut own: Vec<Piece> = worn.own.split_whitespace().map(Piece::named).collect::<Option<_>>()?;
    let pieces = pieces_of(&worn.of, under.made)?;
    let told = |piece: &Piece| was.said(*piece) != is.said(*piece);
    let properties = child(shape, "spPr")?;
    let a = drawingml_like(shape);
    let wants;
    let mut following = Following {
        shape: properties,
        base: child(under.base, "spPr")?,
        from: child(under.from, "spPr")?,
        a: &a,
        gave: &gave,
        is,
        under,
        drawn: worn.of == Worn::DRAWN,
    };
    if following.pasted(shape) {
        let kept = pieces.iter().any(told);
        return Some((shape.clone(), Came { followed: false, kept }));
    }
    let (mut out, mut came) = (Owned::open(shape), Came::default());
    // (what is behind a text of a drawing is another shape's)
    let behind = worn.of == Worn::TEXT || following.has_its_fill();
    if pieces.contains(&Piece::Text) && (own.contains(&Piece::Fill) || !behind) {
        wants = LookWords {
            text: with_colour_of(is.text.as_ref(), gave.text.as_ref()),
            ..is.clone()
        };
        came.kept = text_colour(was) != text_colour(is);
        following.is = &wants;
    }
    let (mut next, mut corner) = (gave.clone(), worn.corner);
    for piece in pieces {
        if own.contains(piece) {
            came.kept |= told(piece);
            continue;
        }
        if gave.said(*piece) == following.is.said(*piece) {
            continue;
        }
        let step = match piece {
            Piece::Fill => following.fill(out.child("spPr")?),
            Piece::Line => following.line(out.child("spPr")?),
            Piece::Shadow => following.shadow(out.child("spPr")?)?,
            Piece::Corner => following.corner(shape, &mut out, worn, &mut corner),
            _ => following.text(child(shape, "txBody"), &mut out),
        };
        match step {
            Step::Followed => {
                next.take_from(following.is, *piece);
                came.followed = true;
            }
            Step::Own => {
                next.take_out(*piece);
                own.push(*piece);
                came.kept = true;
            }
            Step::NotHere => {}
        }
    }
    let own: Vec<&str> = own.into_iter().map(Piece::name).collect();
    let record = Worn {
        // (as the shape has it: a look's name is one in any letters)
        look: worn.look.clone(),
        gave: next.to_string(),
        own: own.join(" "),
        corner: corner.filter(|_| next.corner.is_some()),
        round: match (gave.corner, next.corner) {
            (None, Some(_)) => preset_of(properties) == Some(ROUNDED),
            _ => worn.round,
        },
        of: worn.of.clone(),
    };
    let after = out.close();
    match record == *worn {
        true => Some((after, came)),
        false => Some((with_worn(&after, Some(&record))?, came)),
    }
}

fn text_colour(look: &LookWords) -> Option<&ColourSpec> {
    look.text.as_ref()?.colour.as_ref()
}

/// What `is` says of a text, in the colour `gave` has.
fn with_colour_of(is: Option<&TextWords>, gave: Option<&TextWords>) -> Option<TextWords> {
    let text = TextWords {
        colour: gave.and_then(|gave| gave.colour.clone()),
        ..is.cloned().unwrap_or_default()
    };
    (text != TextWords::default()).then_some(text)
}

fn internal(e: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(e.to_string(), WHERE)
}

pub(super) mod pieces;
