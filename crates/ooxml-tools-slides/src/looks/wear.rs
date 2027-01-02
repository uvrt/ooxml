//! Owns: a shape given one of the deck's looks ([`DeckLook`]): found by its name in the one place
//! the deck keeps them, the first master's theme ([`DeckLook::named`]), and written on the shape
//! ([`DeckLook::worn`]) over the template's default look and under what the call states:
//!
//! - its fill, line and shadow as a call's; its corner in points as the shape's adjustment, on a
//!   rectangle, whatever its size, and again once its height is known ([`corner_again`]);
//! - its text in the shape's own list style: text put there later has it, and a run that states
//!   something of its own keeps that, as PowerPoint reads both;
//! - and the record of it (`ooxml_slides::looks::Worn`): what the look gave, and which pieces are the
//!   call's.
//!
//! A line, a connector or an open path takes a look's line and shadow alone.
//!
//! Must not: read a look's words ([`super::words`]), or choose which look a shape has.

use super::follow::scale;
use super::words::{
    colour_words, Colours, IconWords, LineWords, LookWords, Piece, Said, ShadowWords, TextWords, ANGLE,
};
use crate::args::look::Shadow as ShadowArg;
use crate::args::Line as LineArg;
use crate::edit::Working;
use crate::shapes::glued::drawingml_like;
use crate::shapes::look::{effects_of, looked, Look};
use crate::shapes::{change_shape, element_now, emu, outlined};
use crate::text::Found;
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::shape_props::{set_adjustments, set_preset, Dash, Fill, Gradient, Outline, OutlineColour, Rings};
use ooxml_drawingml::svg_design::{Dress, DressIcon, DressText};
use ooxml_drawingml::text_format::{colour_element, py_round};
use ooxml_drawingml::transform::rotation_of;
use ooxml_schema::orders::local::{PARAGRAPH_PROPERTIES, RUN_PROPERTIES};
use ooxml_slides::looks::{home, kept, with_worn, KeptLook, Worn};
use ooxml_slides::reshape::shape_at;
use ooxml_slides::SlidesError;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::owned::{Order, Owned};
use ooxml_xml::view::{attr, child, children};
use ooxml_xml::{Element, Name};
use serde_json::Value;

const WHERE: &str = "tools-slides:wear";
/// The preset with a corner of its own, and the one it is made of.
pub(crate) const ROUNDED: &str = "roundRect";
pub(crate) const SQUARE: &str = "rect";
/// The largest corner: half the shorter side, 100,000ths of it.
pub(super) const ROUNDEST: i64 = 50_000;
/// The levels of a list style, each of which a paragraph may have.
pub(super) const LEVELS: [&str; 9] = [
    "lvl1pPr", "lvl2pPr", "lvl3pPr", "lvl4pPr", "lvl5pPr", "lvl6pPr", "lvl7pPr", "lvl8pPr", "lvl9pPr",
];
const LIST_STYLE: Order = &[
    &["defPPr"],
    &["lvl1pPr"],
    &["lvl2pPr"],
    &["lvl3pPr"],
    &["lvl4pPr"],
    &["lvl5pPr"],
    &["lvl6pPr"],
    &["lvl7pPr"],
    &["lvl8pPr"],
    &["lvl9pPr"],
    &["extLst"],
];

/// One of the deck's looks.
#[derive(Debug, Clone)]
pub(crate) struct DeckLook {
    name: String,
    words: LookWords,
    /// Whether nobody named it: new shapes get it.
    default: bool,
}

/// The shape a look is given to.
pub(crate) struct Wearer<'a> {
    /// It.
    pub found: &'a Found,
    /// Its width and height, EMU.
    pub size: (i64, i64),
    /// Whether it is made as a line.
    pub line: bool,
    /// What the call states of it.
    pub own: &'a [Piece],
    /// What it is.
    pub of: Wears,
}

/// What a shape that is given a look is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Wears {
    /// A shape of its own, which what the call states is written on afterwards.
    Shape,
    /// A shape of a drawing, which has what the drawing states already.
    Drawn,
    /// A text of a drawing: it has the look's text alone.
    Text,
    /// The tile behind an icon: all but the text.
    Tile,
    /// A picture that is no icon: the line, the corner and the shadow.
    Picture,
    /// A placeholder: what lies under the look is its layout's. One `placed` by the slide itself takes the
    /// corner too.
    Placeholder { placed: bool },
}

impl Wears {
    /// What a record says of it.
    fn recorded(self) -> &'static str {
        match self {
            Wears::Shape => "",
            Wears::Drawn => Worn::DRAWN,
            Wears::Text => Worn::TEXT,
            Wears::Tile => Worn::TILE,
            Wears::Picture => Worn::PICTURE,
            Wears::Placeholder { .. } => Worn::PLACEHOLDER,
        }
    }

    /// Whether it was made with a line of its own, which the look's is not put under.
    fn lined(self) -> bool {
        matches!(self, Wears::Drawn | Wears::Tile)
    }
}

impl DeckLook {
    /// The deck's look `name`, asked for by the argument `at`; `None` for `none`.
    ///
    /// # Errors
    /// A name of none, with those there are; a look whose words are not read here.
    pub(crate) fn named(working: &mut Working, name: &str, at: &str) -> Result<Option<DeckLook>, ToolError> {
        let name = name.trim();
        let internal = |e: &SlidesError| ToolError::internal(e.to_string(), WHERE);
        if let Some(theme) = home(working.deck()).map_err(|e| internal(&e))? {
            working.depends_on(&theme);
        }
        let looks = kept(working.deck()).map_err(|e| internal(&e))?;
        let same = looks.iter().find(|look| look.name == name);
        let found = same.or_else(|| {
            looks
                .iter()
                .find(|look| look.name.to_lowercase() == name.to_lowercase())
        });
        let Some(found) = found else {
            if name.eq_ignore_ascii_case("none") {
                return Ok(None);
            }
            let message = match looks.is_empty() {
                true => format!(
                    "this deck has no looks, so none named {}; ppt_set_theme looks makes one",
                    repr_str(name)
                ),
                false => format!("no look {} in this deck", repr_str(name)),
            };
            let names = looks.into_iter().map(|look| look.name);
            let way_out = WayOut::names(names).unwrap_or_else(|| WayOut::one(Value::from("ppt_set_theme")));
            return Err(ToolError::refusal(Refusal::NotFound, message, way_out).at(at));
        };
        let words = LookWords::kept(&found.words).ok_or_else(|| {
            let message = format!(
                "the look {} says {}, which is not read here; ppt_set_theme looks says it anew",
                repr_str(&found.name),
                repr_str(&found.words)
            );
            ToolError::refusal(Refusal::Refused, message, WayOut::one(Value::from("ppt_set_theme"))).at(at)
        })?;
        Ok(Some(DeckLook {
            name: found.name.clone(),
            words,
            default: false,
        }))
    }

    /// The look a new shape is given that names none; `None` where its words are not read here.
    pub(crate) fn by_default(look: &KeptLook) -> Option<DeckLook> {
        Some(DeckLook {
            name: look.name.clone(),
            words: LookWords::kept(&look.words)?,
            default: true,
        })
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// Whether it says anything of `piece`.
    pub(super) fn says(&self, piece: Piece) -> bool {
        self.words.said(piece).is_some()
    }

    /// Of `gave`, what another look gave, what this one says too.
    pub(super) fn of_it(&self, gave: &LookWords) -> LookWords {
        gave.within(&self.words)
    }

    /// This look without the parts of its line that `line`, a call's, says.
    pub(crate) fn under_line(mut self, line: &LineArg) -> DeckLook {
        if let Some(Said::Is(words)) = &mut self.words.line {
            if line.color.is_some() {
                words.colour = None;
            }
            words.width = words.width.filter(|_| line.width.is_none());
            words.dash = words.dash.filter(|_| line.dash.is_none());
        }
        self
    }

    /// What it says.
    pub(super) fn words(&self) -> &LookWords {
        &self.words
    }

    /// What it says of an icon.
    pub(crate) fn icon(&self) -> IconWords {
        self.words.icon.clone().unwrap_or_default()
    }

    /// Whether an icon in it stands on a tile.
    pub(crate) fn has_tile(&self) -> bool {
        matches!(self.words.fill, Some(Said::Is(_)))
            || matches!(self.words.line, Some(Said::Is(_)))
            || self.icon().tile.is_some()
    }

    /// It as a drawing needs it.
    pub(crate) fn dress(&self) -> Dress {
        let first = |said: &Said<Colours>| match said {
            Said::None => Some("none".to_owned()),
            Said::Is(colours) => colours.stops.first().map(|(colour, _)| colour_words(colour)),
        };
        let line = match &self.words.line {
            Some(Said::Is(line)) => line.clone(),
            _ => LineWords::default(),
        };
        Dress {
            name: self.name.clone(),
            fill: self.words.fill.as_ref().and_then(first),
            line: match &self.words.line {
                Some(Said::None) => Some("none".to_owned()),
                // (one it gives no colour is the text's)
                Some(Said::Is(_)) => Some(
                    line.colour
                        .map_or_else(|| "tx1".to_owned(), |c| first(&Said::Is(c)).unwrap_or_default()),
                ),
                None => None,
            },
            width: line.width,
            dash: line.dash,
            corner: self.words.corner,
            icon: self.words.icon.as_ref().map(|icon| DressIcon {
                colour: icon.colour.as_ref().map(colour_words),
                size: icon.size,
                tile: icon.tile,
            }),
            text: self.words.text.as_ref().map(|text| DressText {
                colour: text.colour.as_ref().map(colour_words),
                size: text.size,
                bold: text.bold,
                italic: text.italic,
            }),
        }
    }

    /// What it says of a run's text, as a run's properties name it: the template's default gives none
    /// of these on the runs, which would hide it.
    pub(crate) fn of_runs(&self) -> Vec<&'static str> {
        let Some(text) = &self.words.text else {
            return Vec::new();
        };
        let said = [
            ("sz", text.size.is_some()),
            ("b", text.bold.is_some()),
            ("i", text.italic.is_some()),
            ("solidFill", text.colour.is_some()),
            ("gradFill", text.colour.is_some()),
        ];
        said.into_iter().filter_map(|(name, on)| on.then_some(name)).collect()
    }

    /// `wearer`, new and without what the call states of it, given this look; `warnings` told what
    /// of it the shape does not take.
    ///
    /// # Errors
    /// The slide's part.
    pub(crate) fn worn(
        &self,
        working: &mut Working,
        wearer: &Wearer<'_>,
        (address, warnings): (&str, &mut Vec<String>),
    ) -> Result<(), ToolError> {
        let mut gives = self.words.clone();
        // (an icon's: `super::icons`)
        gives.take_out(Piece::Icon);
        if wearer.line {
            for piece in [Piece::Fill, Piece::Corner, Piece::Text] {
                gives.take_out(piece);
            }
            if gives.is_empty() {
                let look = repr_str(&self.name);
                warnings.push(format!(
                    "{address}: a line takes a look's line and shadow, and {look} says neither"
                ));
            }
        }
        let without: &[Piece] = match wearer.of {
            Wears::Text => &[Piece::Fill, Piece::Line, Piece::Corner, Piece::Shadow],
            Wears::Tile => &[Piece::Text],
            Wears::Picture => &[Piece::Fill, Piece::Text],
            Wears::Placeholder { placed: false } => &[Piece::Corner],
            Wears::Shape | Wears::Drawn | Wears::Placeholder { .. } => &[],
        };
        without.iter().for_each(|piece| gives.take_out(*piece));
        for piece in wearer.own {
            // (a line the call says in part has the rest of the look's under it)
            if *piece != Piece::Line || wearer.of.lined() {
                gives.take_out(*piece);
            }
        }
        let look = Look {
            fill: gives.fill.as_ref().map(fill),
            effects: effects_of(gives.shadow.as_ref().map(shadow).as_ref(), None)?,
        };
        looked(working, wearer.found, "spPr", &look)?;
        let part = (wearer.found.part.as_str(), wearer.found.local.as_str());
        let before = element_now(working, wearer.found)?.as_ref().and_then(Worn::of);
        let mut round = false;
        let corner = change_shape(working, part.0, part.1, |shape, a| {
            round = match &before {
                // (one that has a look's corner was round or not before that)
                Some(before) if before.corner.is_some() => before.round,
                _ => preset_of(shape.child("spPr")?).as_deref() == Some(ROUNDED),
            } && gives.corner.is_some();
            if let Some(line) = &gives.line {
                outlined(shape.child("spPr")?, a, &outline(line));
                // (the width SVG has where nothing says one is not the look's)
                if wearer.of.lined() && matches!(line, Said::Is(line) if line.width.is_none()) {
                    shape.child("spPr")?.child("ln")?.remove_attr("w");
                }
            }
            if let Some(text) = &gives.text {
                listed(shape.child("txBody")?, a, text);
            }
            let corner = gives.corner.map(|points| rounded(shape, a, points, wearer.size));
            Some(corner)
        })?
        .flatten();
        if corner == Some(None) {
            if !self.default {
                warnings.push(format!("{address}: only a rectangle takes the corner of a look"));
            }
            gives.take_out(Piece::Corner);
        }
        if wearer.own.contains(&Piece::Line) {
            gives.take_out(Piece::Line);
        }
        let own: Vec<&str> = wearer.own.iter().map(|piece| piece.name()).collect();
        let record = Worn {
            look: self.name.clone(),
            gave: gives.to_string(),
            own: own.join(" "),
            corner: corner.flatten(),
            round,
            of: wearer.of.recorded().to_owned(),
        };
        working.change_shape(part.0, part.1, |shape| Some((with_worn(shape, Some(&record))?, ())))?;
        Ok(())
    }
}

/// The corner their look gave the shape `local` of `part` and the members of it, a group, in points,
/// again for the size each is shown at now. Where one has another than the one it was given, that is its
/// own and stays.
///
/// # Errors
/// The part.
pub(crate) fn corner_again(working: &mut Working, part: &str, local: &str) -> Result<(), ToolError> {
    let tree = working.tree(part)?;
    let index = working.index(&tree);
    let Some(sized) = index.find(local) else {
        return Ok(());
    };
    let inside = index.shapes().iter().filter(|one| one.path.starts_with(&sized.path));
    let worn = inside.filter(|one| {
        let worn = shape_at(tree.root(), &one.path).and_then(Worn::of);
        worn.is_some_and(|worn| worn.corner.is_some())
    });
    for one in worn {
        let scale = scale(tree.root(), &one.path);
        working.change_shape(part, &one.local, |shape| cornered(shape, scale))?;
    }
    Ok(())
}

/// `shape`, shown `scale` larger than it says, with its look's corner for that size; `None` where it
/// stays as it is.
fn cornered(shape: &Element, scale: (f64, f64)) -> Option<(Element, ())> {
    let mut worn = Worn::of(shape)?;
    let given = worn.corner?;
    let points = LookWords::kept(&worn.gave)?.corner?;
    let size = shown_size(child(shape, "spPr")?, scale)?;
    if corner_of(shape) != Some(given) || adjustment(points, size) == given {
        return None;
    }
    let a = drawingml_like(shape);
    let mut owned = Owned::open(shape);
    worn.corner = Some(rounded(&mut owned, &a, points, size)?);
    Some((with_worn(&owned.close(), Some(&worn))?, ()))
}

/// The width and height `properties` (a shape's) state, shown `scale` larger.
pub(super) fn shown_size(properties: &Element, (across, down): (f64, f64)) -> Option<(i64, i64)> {
    let extent = child(child(properties, "xfrm")?, "ext")?;
    let side = |name: &str, scale: f64| {
        let side = attr(extent, name)?.parse::<f64>().ok()? * scale;
        #[allow(clippy::cast_possible_truncation, reason = "a slide's EMU are far below 2^52")]
        let side = side.round() as i64;
        Some(side)
    };
    Some((side("cx", across)?, side("cy", down)?))
}

/// `points` as a rounded rectangle of `size` has them.
pub(crate) fn adjustment(points: f64, size: (i64, i64)) -> i64 {
    let side = size.0.min(size.1).max(1);
    #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
    let share = py_round((emu(points) as f64 * 100_000.0 / side as f64).min(ROUNDEST as f64));
    share
}

/// The corner `shape` states, a rounded rectangle's adjustment; 0 for a plain rectangle.
pub(crate) fn corner_of(shape: &Element) -> Option<i64> {
    let geometry = child(child(shape, "spPr")?, "prstGeom")?;
    match attr(geometry, "prst")? {
        SQUARE => Some(0),
        ROUNDED => {
            let guide = children(child(geometry, "avLst")?, "gd").find(|guide| attr(guide, "name") == Some("adj"))?;
            attr(guide, "fmla")?.strip_prefix("val ")?.trim().parse().ok()
        }
        _ => None,
    }
}

/// `shape`, a rectangle of `size`, with a corner of `points`: its adjustment; `None` for another
/// shape, left as it is.
pub(super) fn rounded(shape: &mut Owned, a: &Name, points: f64, size: (i64, i64)) -> Option<i64> {
    let properties = shape.child("spPr")?;
    let preset = preset_of(properties)?;
    if preset != SQUARE && preset != ROUNDED {
        return None;
    }
    let corner = adjustment(points, size);
    if corner == 0 {
        set_preset(properties, a, SQUARE);
        return Some(0);
    }
    set_preset(properties, a, ROUNDED);
    set_adjustments(properties, a, ROUNDED, &[("adj".to_owned(), corner)]).ok()?;
    Some(corner)
}

/// The preset `properties` (a shape's) have.
fn preset_of(properties: &Owned) -> Option<String> {
    let geometry = properties.read_child("prstGeom")?;
    attr(&geometry, "prst").map(str::to_owned)
}

/// `body`'s list style saying `text`, on every level.
pub(super) fn listed(body: &mut Owned, a: &Name, text: &TextWords) {
    let styles = body.child_or_put(
        "lstStyle",
        || Owned::like(a, "lstStyle"),
        |body| body.place("bodyPr").map_or(0, |at| at + 1),
    );
    for level in LEVELS {
        let run = styles
            .sub(a, level, Some(LIST_STYLE))
            .sub(a, "defRPr", Some(PARAGRAPH_PROPERTIES));
        run_says(run, a, text);
    }
}

/// `run`, a run's properties, saying `text`.
pub(super) fn run_says(run: &mut Owned, a: &Name, text: &TextWords) {
    if let Some(size) = text.size {
        run.set_attr("sz", &format!("{:.0}", size * 100.0));
    }
    for (name, on) in [("b", text.bold), ("i", text.italic)] {
        if let Some(on) = on {
            run.set_attr(name, if on { "1" } else { "0" });
        }
    }
    if let Some(colour) = &text.colour {
        for fill in ["solidFill", "gradFill"] {
            if let Some(at) = run.place(fill) {
                run.remove(at);
            }
        }
        let fill = Owned::like(a, "solidFill").with(colour_element(a, colour));
        run.insert_ordered(Some(RUN_PROPERTIES), fill);
    }
}

pub(super) fn fill(said: &Said<Colours>) -> Fill {
    match said {
        Said::None => Fill::None,
        Said::Is(colours) => match colours.stops.as_slice() {
            [(colour, _)] => Fill::Solid(colour.clone()),
            _ => Fill::Gradient(gradient(colours)),
        },
    }
}

/// `colours` as a gradient: those not said to stand anywhere spread evenly between their
/// neighbours, the first at 0 and the last at 100.
fn gradient(colours: &Colours) -> Gradient {
    let last = colours.stops.len().saturating_sub(1);
    let mut at: Vec<Option<f64>> = colours.stops.iter().map(|(_, position)| *position).collect();
    for (end, position) in [(0, 0.0), (last, 100.0)] {
        if let Some(slot) = at.get_mut(end) {
            slot.get_or_insert(position);
        }
    }
    let known: Vec<(usize, f64)> = at.iter().enumerate().filter_map(|(k, p)| Some((k, (*p)?))).collect();
    let place = |k: usize| {
        let before = known.iter().rev().find(|(n, _)| *n <= k).copied().unwrap_or((0, 0.0));
        let after = known.iter().find(|(n, _)| *n >= k).copied().unwrap_or((last, 100.0));
        #[allow(clippy::cast_precision_loss, reason = "a handful of colours")]
        let share = (k - before.0) as f64 / (after.0 - before.0).max(1) as f64;
        before.1 + (after.1 - before.1) * share
    };
    let stops = colours.stops.iter().enumerate();
    let stops = stops.map(|(k, (colour, _))| (py_round(place(k) * 1000.0), colour.clone()));
    Gradient {
        stops: stops.collect(),
        angle: rotation_of(colours.angle.unwrap_or(ANGLE)),
        rings: colours.rings.map(|rings| match rings {
            "circle" => Rings::Circle,
            "rect" => Rings::Rect,
            _ => Rings::Shape,
        }),
    }
}

pub(super) fn outline(said: &Said<LineWords>) -> Outline {
    let Said::Is(line) = said else {
        return Outline {
            colour: Some(OutlineColour::Hidden),
            ..Outline::default()
        };
    };
    Outline {
        colour: line.colour.as_ref().map(|colours| match colours.stops.as_slice() {
            [(colour, _)] => OutlineColour::Solid(colour.clone()),
            _ => OutlineColour::Gradient(gradient(colours)),
        }),
        width: line.width.map(emu),
        dash: line.dash.map(|dash| Dash::Preset(dash.to_owned())),
        ..Outline::default()
    }
}

/// The shadow as a call's argument, whose defaults it has.
pub(super) fn shadow(said: &Said<ShadowWords>) -> ShadowArg {
    let none = ShadowArg {
        color: Some("none".to_owned()),
        blur: None,
        distance: None,
        angle: None,
    };
    match said {
        Said::None => none,
        Said::Is(shadow) => ShadowArg {
            color: shadow.colour.as_ref().map(colour_words),
            blur: shadow.blur,
            distance: shadow.distance,
            angle: shadow.angle,
        },
    }
}

#[cfg(test)]
mod tests;
