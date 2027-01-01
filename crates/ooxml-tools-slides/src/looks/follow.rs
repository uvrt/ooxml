//! Owns: the shapes that have a look following it when it changes ([`follow`]), on slides, layouts and
//! masters, in groups too, piece by piece (fill, line, corner, shadow, text):
//!
//! - a piece follows where the shape's record does not say it was the call's own, and the shape still
//!   has what the record says the look gave, compared as values ([`super::facts`]); else it is the
//!   shape's own from then on, whole, and stays;
//! - a piece the look says for the first time is given where the shape has nothing of its own there
//!   (its style's and the template's default are not its own); one it no longer says goes back to the
//!   template's default, as a new shape gets it;
//! - a text's colour is chosen for the fill behind it: a shape that keeps a fill of its own keeps its
//!   text's colour too;
//! - a shape pasted with its source's formatting follows nothing ([`pasted`]);
//! - a text of a drawing follows its look's text alone, a shape of one has SVG's black and no line where
//!   nothing said them;
//! - a record that is not read here (a later version's) leaves its shape alone.
//!
//! A look taken away leaves each shape its formatting and takes its record.
//!
//! Must not: read or keep the deck's looks, or word a reply (`crate::slides::looks`).

use super::facts::{fixed, run_colours, run_says, shadow_of, shadow_says, Line, Paint, OF_RUNS, SOLID};
use super::wear::{corner_of, fill, listed, outline, rounded, shadow, shown_size, LEVELS, ROUNDED, SQUARE};
use super::words::{LookWords, Piece, Said, TextWords};
use crate::edit::Working;
use crate::place::Host;
use crate::shapes::glued::drawingml_like;
use crate::shapes::look::{effects_of, written, Look, Style};
use crate::shapes::new_look::{begun, theme_part};
use crate::shapes::outlined;
use ooxml_colour::spec::ColourSpec;
use ooxml_drawingml::shape_effects::{EffectsChange, ShadowChange};
use ooxml_drawingml::shape_props::{
    fill_of, line_fill, preset_geometry, put_fill, put_line_fill, set_fill, set_preset,
};
use ooxml_drawingml::shape_props::{Fill, Transform};
use ooxml_schema::orders::local::{LINE, RUN_PROPERTIES};
use ooxml_slides::default_text::Made;
use ooxml_slides::looks::{may_have_worn, with_worn, Worn};
use ooxml_slides::new_look::NewLook;
use ooxml_slides::new_shapes::{drawn_by, is_line, text_box, Autofit, Look as Drawn, NewShape};
use ooxml_slides::reshape::shape_at;
use ooxml_slides::{Deck, LedgerKey, Sheet};
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::{Element, Name};
use std::sync::Arc;

const WHERE: &str = "tools-slides:follow";
/// What PowerPoint rounds a rectangle's corners by where nothing says, 100,000ths of its shorter side.
const ROUND: i64 = 16_667;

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

/// The shapes that have a look of `changes` made to follow it.
///
/// # Errors
/// A part that cannot be read.
pub(crate) fn follow(working: &mut Working, changes: &[Change<'_>]) -> Result<Reach, ToolError> {
    let deck = working.deck().clone();
    let mut reach = Reach::default();
    let mut defaults = Defaults::default();
    for host in hosts(&deck)? {
        // (a shape given the look meanwhile is a member more)
        working.reads_members(&host.part);
        if !may_have_worn(&deck, &host.part).map_err(|e| internal(&e))? {
            continue;
        }
        let tree = working.tree(&host.part)?;
        let index = working.index(&tree);
        let theme = theme_part(working, &host.part);
        let before = reach.shapes;
        for one in index.shapes() {
            let Some(shape) = shape_at(tree.root(), &one.path) else {
                continue;
            };
            let worn = Worn::of(shape);
            let change = worn.as_ref().and_then(|worn| {
                let same = |change: &&Change<'_>| change.name.to_lowercase() == worn.look.to_lowercase();
                changes.iter().find(same)
            });
            let (Some(worn), Some(change)) = (worn, change) else {
                continue;
            };
            let Some(is) = &change.is else {
                working.change_shape(&host.part, &one.local, |shape| Some((with_worn(shape, None)?, ())))?;
                reach.freed += 1;
                continue;
            };
            let made = made_of(shape);
            let goes_back = is.fill.is_none() && worn.gave.contains(Piece::Fill.name());
            let base = defaults.of(working, (&host.part, theme.as_deref()), made, goes_back)?;
            let style = match (&theme, styled(shape)) {
                (Some(theme), true) => Style::stated_by(shape, working.tree(theme)?.root()),
                _ => None,
            };
            let under = Under {
                made,
                base: &base,
                from: &base,
                style: style.as_ref(),
                scale: scale(tree.root(), &one.path),
            };
            let came = working.change_shape(&host.part, &one.local, |shape| {
                followed(shape, &worn, (&change.was, is), &under)
            })?;
            match came {
                None => reach.unread += 1,
                Some(came) => {
                    reach.shapes += usize::from(came.followed);
                    if came.kept {
                        reach.kept.push(host.address(&one.local));
                    }
                }
            }
        }
        if reach.shapes > before {
            reach.sheets.push(host.place());
        }
    }
    Ok(reach)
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
                let look = NewLook::of(tree.as_ref().map(|tree| &**tree.root()), made);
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

/// How much larger the groups around the shape at `path` show it, across and down.
pub(super) fn scale(root: &Element, path: &[usize]) -> (f64, f64) {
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

/// What became of a piece.
enum Step {
    Followed,
    /// It is the shape's own.
    Own,
    /// A shape of its kind has none.
    NotHere,
}

/// What became of a shape: whether a piece followed, and whether it keeps one of its own where the look
/// changed.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Came {
    pub followed: bool,
    pub kept: bool,
}

/// What a shape whose record is `of` such a kind has of a look; `None` for a kind not known here.
fn pieces(of: &str, made: Made) -> Option<&'static [Piece]> {
    Some(match (of, made) {
        (Worn::TEXT, _) => &[Piece::Text],
        ("" | Worn::DRAWN, Made::Line) => &[Piece::Line, Piece::Shadow],
        ("" | Worn::DRAWN, _) => &[Piece::Fill, Piece::Line, Piece::Corner, Piece::Shadow, Piece::Text],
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
    let pieces = pieces(&worn.of, under.made)?;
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
    if under.made != Made::Line && (own.contains(&Piece::Fill) || !behind) {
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

/// A shape's properties as they were, and all its look comes to.
struct Following<'a> {
    shape: &'a Element,
    /// A new shape's, in the template's default.
    base: &'a Element,
    /// One's in the default it was made in.
    from: &'a Element,
    a: &'a Name,
    gave: &'a LookWords,
    is: &'a LookWords,
    under: &'a Under<'a>,
    /// Whether it was drawn as SVG, which has no line and a black fill where nothing says one.
    drawn: bool,
}

impl Following<'_> {
    /// A shape's properties as `write` makes them on one that states nothing but its geometry and size.
    fn stating(&self, write: impl FnOnce(&mut Owned)) -> Element {
        let mut properties = Owned::like(self.a, "spPr");
        for name in ["xfrm", "prstGeom"] {
            if let Some(of) = child(self.shape, name) {
                properties.push(Owned::open(of));
            }
        }
        write(&mut properties);
        properties.close()
    }

    fn effects(words: &LookWords) -> Option<EffectsChange> {
        effects_of(words.shadow.as_ref().map(shadow).as_ref(), None).ok()
    }

    /// The fill, line and shadow the look gave, on properties that state nothing else.
    fn given(&self) -> Option<Element> {
        let effects = Following::effects(self.gave)?;
        Some(self.stating(|properties| {
            if let Some(words) = &self.gave.line {
                outlined(properties, self.a, &outline(words));
            }
            let look = Look {
                fill: self.gave.fill.as_ref().map(fill),
                effects,
            };
            // (a list of effects is never a graph here)
            let _ = written(properties, self.a, &look, None);
        }))
    }

    /// Whether `shape` was pasted with its source's formatting: every theme colour the look gave, of the
    /// pieces it still has, is a fixed colour in it, and it has no style, which PowerPoint takes away
    /// then (measured; its text's colour it puts on the runs). A person's or a call's fixed colour leaves
    /// the style there, and as a rule other theme colours.
    fn pasted(&self, shape: &Element) -> bool {
        if child(shape, "style").is_some() {
            return false;
        }
        let Some(given) = self.given() else { return false };
        let paint =
            |of: &Element| [Paint::filling(of), Line::of(of).paint].map(|p| p.map(Paint::colours).unwrap_or_default());
        let shadow = |of: &Element| -> Vec<String> {
            let shadow = shadow_of(of).flatten();
            shadow.map(|shadow| shadow_says(shadow).1).into_iter().collect()
        };
        let [_, _, _, text] = self.says(&self.gave.text);
        let runs = match (&text, child(shape, "txBody")) {
            (Some(text), Some(body)) => run_colours(body, text),
            _ => Vec::new(),
        };
        let text: Vec<String> = text.into_iter().cycle().take(runs.len()).collect();
        let ([fill, line], [fill_now, line_now]) = (paint(&given), paint(self.shape));
        let told = [
            fixed(&fill, &fill_now),
            fixed(&line, &line_now),
            fixed(&shadow(&given), &shadow(self.shape)),
            fixed(&text, &runs),
        ];
        told.contains(&Some(true)) && !told.contains(&Some(false))
    }

    /// Whether the shape's fill is what the look gave, or, where it gave none, not its own.
    fn has_its_fill(&self) -> bool {
        let now = Paint::filling(self.shape);
        match &self.gave.fill {
            Some(gave) => now == Paint::filling(&self.stating(|p| set_fill(p, self.a, &fill(gave)))),
            None => now.is_none() || now == Paint::filling(self.from) || self.drawn && Self::as_svg(now.as_ref()),
        }
    }

    /// Whether `fill` is what an SVG has where nothing says one: black, which is the text's colour where
    /// that is black, and none behind a group.
    fn as_svg(fill: Option<&Paint>) -> bool {
        let black = |fill: &Paint| ["#000000", "theme tx1"].iter().any(|c| fill.is(c));
        fill.is_some_and(|fill| fill.way == "none" || black(fill))
    }

    fn fill(&self, out: &mut Owned) -> Step {
        if !self.has_its_fill() {
            return Step::Own;
        }
        match (&self.is.fill, fill_of(self.base)) {
            (Some(is), _) => set_fill(out, self.a, &fill(is)),
            (None, Some(base)) => put_fill(out, Owned::open(base)),
            (None, None) => set_fill(out, self.a, &Fill::Inherit),
        }
        Step::Followed
    }

    /// The line: what the look says of its colour, width and dash, each by itself; what it does not say
    /// of them stays as it is, also where a person made it so.
    fn line(&self, out: &mut Owned) -> Step {
        let says = |words: &Option<Said<_>>| match words {
            None => [false; 3],
            Some(Said::None) => [true, false, false],
            Some(Said::Is(line)) => {
                let line: &super::words::LineWords = line;
                [line.colour.is_some(), line.width.is_some(), line.dash.is_some()]
            }
        };
        let (had, has) = (says(&self.gave.line), says(&self.is.line));
        let gave = match &self.gave.line {
            Some(words) => Line::of(&self.stating(|p| outlined(p, self.a, &outline(words)))),
            None => Line::default(),
        };
        let (now, from) = (Line::of(self.shape), Line::of(self.from));
        // (a gradient along a line turns with its size)
        let along = self.under.made == Made::Line;
        let painted = |one: &Option<Paint>, other: &Option<Paint>| match (one, other) {
            (Some(one), Some(other)) if along => {
                one.stops == other.stops && (one.way == "none") == (other.way == "none")
            }
            _ => one == other,
        };
        let dashed = |dash: &Option<String>| dash.clone().unwrap_or_else(|| SOLID.to_owned());
        let kept = [
            painted(&now.paint, &gave.paint),
            now.width == gave.width,
            dashed(&now.dash) == dashed(&gave.dash),
        ];
        let hidden = now.paint.as_ref().is_some_and(|paint| paint.way == "none");
        let free = [
            now.paint.is_none() || painted(&now.paint, &from.paint) || self.drawn && hidden,
            now.width.is_none() || now.width == from.width,
            now.dash.is_none() || dashed(&now.dash) == dashed(&from.dash),
        ];
        for ((had, has), (kept, free)) in had.into_iter().zip(has).zip(kept.into_iter().zip(free)) {
            if had && !kept || !had && has && !free {
                return Step::Own;
            }
        }
        let gone: Vec<bool> = had.into_iter().zip(has).map(|(had, has)| had && !has).collect();
        if let (Some(line), true) = (out.child("ln"), gone.contains(&true)) {
            unlined(line, child(self.base, "ln"), &gone);
        }
        if let Some(words) = &self.is.line {
            outlined(out, self.a, &outline(words));
        }
        let empty = |line: &Element| line.attributes().is_empty() && line.children().is_empty();
        if let Some(at) = out
            .place("ln")
            .filter(|at| out.read(*at).is_some_and(|line| empty(&line)))
        {
            out.remove(at);
        }
        Step::Followed
    }

    /// `None` where the shadow's words cannot be written.
    fn shadow(&self, out: &mut Owned) -> Option<Step> {
        if child(self.shape, "effectDag").is_some() {
            return Some(Step::Own);
        }
        let given = self.given()?;
        let value = |of: Option<Option<&Element>>| of.map(|shadow| shadow.map(shadow_says));
        let (now, gave) = (value(shadow_of(self.shape)), value(shadow_of(&given)));
        let (base, from) = (shadow_of(self.base), shadow_of(self.from));
        let same = match &self.gave.shadow {
            Some(Said::Is(_)) => now == gave,
            Some(Said::None) => matches!(now, None | Some(None)),
            // (effects without a shadow hide its style's, where that has one)
            None if now == Some(None) => from == Some(None) || !self.hides_one(),
            None => now.is_none() || now == value(from),
        };
        if !same {
            return Some(Step::Own);
        }
        let effects = match (&self.is.shadow, base) {
            (Some(_), _) => Following::effects(self.is)?,
            (None, base) => EffectsChange {
                shadow: Some(match base {
                    Some(Some(shadow)) => ShadowChange::Stated(shadow.clone()),
                    Some(None) => ShadowChange::None,
                    None => ShadowChange::Inherit,
                }),
                soft_edge: None,
            },
        };
        let look = Look { fill: None, effects };
        written(out, self.a, &look, self.under.style).ok()?;
        Some(Step::Followed)
    }

    fn hides_one(&self) -> bool {
        self.under.style.is_some_and(Style::drops_shadow)
    }

    fn corner(&self, shape: &Element, out: &mut Owned, worn: &Worn, corner: &mut Option<i64>) -> Step {
        let preset = preset_of(self.shape);
        let now = corner_of(shape);
        let same = match self.gave.corner {
            Some(_) => now.is_some() && now == *corner,
            None if preset == Some(ROUNDED) => now.is_none_or(|now| now == ROUND),
            None if preset == Some(SQUARE) => true,
            None => return Step::NotHere,
        };
        if !same {
            return Step::Own;
        }
        let Some(points) = self.is.corner else {
            if let Some(properties) = out.child("spPr") {
                // (by way of the other: its adjustment goes)
                set_preset(properties, self.a, SQUARE);
                if worn.round {
                    set_preset(properties, self.a, ROUNDED);
                }
            }
            return Step::Followed;
        };
        let Some(size) = shown_size(self.shape, self.under.scale) else {
            return Step::NotHere;
        };
        *corner = rounded(out, self.a, points, size);
        Step::Followed
    }

    /// The text, in the shape's list style. A run keeps what it states, but for what the template's
    /// default put there and the look now says; what the look no longer says it has of that again.
    fn text(&self, body: Option<&Element>, out: &mut Owned) -> Step {
        let Some(body) = body else { return Step::NotHere };
        let (had, has) = (self.says(&self.gave.text), self.says(&self.is.text));
        let styles = child(body, "lstStyle");
        for level in LEVELS {
            let run = styles
                .and_then(|s| child(s, level))
                .and_then(|level| child(level, "defRPr"));
            for (name, (had, has)) in OF_RUNS.into_iter().zip(had.iter().zip(&has)) {
                let now = run.and_then(|run| run_says(run, name));
                if had.is_some() && now != *had || had.is_none() && has.is_some() && now.is_some() {
                    return Step::Own;
                }
            }
        }
        let run = |of: &'_ Element| child(child(child(of, "txBody")?, "p")?, "endParaRPr").cloned();
        let defaults = (run(self.under.base), run(self.under.from));
        let Some(body) = out.child("txBody") else {
            return Step::NotHere;
        };
        let change = |on: fn(&Option<String>, &Option<String>) -> bool| -> Vec<&'static str> {
            let pieces = OF_RUNS.into_iter().zip(had.iter().zip(&has));
            pieces
                .filter_map(|(name, (had, has))| on(had, has).then_some(name))
                .collect()
        };
        let gone = change(|had, has| had.is_some() && has.is_none());
        let new = change(|had, has| had.is_none() && has.is_some());
        if let Some(styles) = body.child("lstStyle").filter(|_| !gone.is_empty()) {
            unlisted(styles, &gone);
        }
        if let Some(words) = &self.is.text {
            listed(body, self.a, words);
        }
        if let (Some(default), Some(from)) = &defaults {
            for place in body.places("p") {
                if let Some(paragraph) = body.at(place) {
                    runs(paragraph, self.a, (default, from), (&gone, &new));
                }
            }
        }
        Step::Followed
    }

    /// What `text` says, as [`run_says`] reads it.
    fn says(&self, text: &Option<TextWords>) -> [Option<String>; 4] {
        let Some(text) = text else { return [const { None }; 4] };
        let mut body = Owned::like(self.a, "txBody");
        listed(&mut body, self.a, text);
        let body = body.close();
        let level = child(&body, "lstStyle").and_then(|styles| styles.child_elements().next().cloned());
        let run = level.as_ref().and_then(|level| child(level, "defRPr"));
        OF_RUNS.map(|name| run_says(run?, name))
    }
}

/// `line` with each part that is `gone` (its colour, width, dash) as `base` states it.
fn unlined(line: &mut Owned, base: Option<&Element>, gone: &[bool]) {
    let out = |line: &mut Owned, names: &[&str]| {
        for name in names {
            if let Some(at) = line.place(name) {
                line.remove(at);
            }
        }
    };
    if gone.first() == Some(&true) {
        match base.and_then(line_fill) {
            Some(fill) => put_line_fill(line, Owned::open(fill)),
            None => out(line, &["noFill", "solidFill", "gradFill", "pattFill"]),
        }
    }
    if gone.get(1) == Some(&true) {
        match base.and_then(|base| attr(base, "w")) {
            Some(width) => line.set_attr("w", width),
            None => line.remove_attr("w"),
        }
    }
    if gone.get(2) == Some(&true) {
        out(line, &["prstDash", "custDash"]);
        let dash = base.and_then(|base| child(base, "prstDash").or_else(|| child(base, "custDash")));
        if let Some(dash) = dash {
            line.insert_ordered(Some(LINE), Owned::open(dash));
        }
    }
}

/// `styles` (a list style) without what the look no longer says, and the levels that then say nothing.
fn unlisted(styles: &mut Owned, gone: &[&str]) {
    let empty = |element: &Element| element.attributes().is_empty() && element.children().is_empty();
    for level in LEVELS {
        let Some(at) = styles.place(level) else { continue };
        let Some(paragraph) = styles.at(at) else { continue };
        if let Some(run) = paragraph.child("defRPr") {
            for name in gone {
                without(run, name);
            }
        }
        if let Some(run) = paragraph.place("defRPr") {
            if paragraph.read(run).is_some_and(|run| empty(&run)) {
                paragraph.remove(run);
            }
        }
        if styles.read(at).is_some_and(|level| empty(&level)) {
            styles.remove(at);
        }
    }
}

fn without(run: &mut Owned, name: &str) {
    run.remove_attr(name);
    if let Some(at) = run.place(name) {
        run.remove(at);
    }
}

/// The runs of `paragraph` without what of `new` they have as `from` states it, which would hide
/// the look's, and with `default`'s of `gone`, which the look no longer says, where they state none.
fn runs(paragraph: &mut Owned, a: &Name, (default, from): (&Element, &Element), (gone, new): (&[&str], &[&str])) {
    for (place, name) in paragraph.elements() {
        let Some(piece) = paragraph.at(place) else { continue };
        let run = match name.as_str() {
            "endParaRPr" => piece,
            "r" | "br" | "fld" if !gone.is_empty() => piece.child_or_put("rPr", || Owned::like(a, "rPr"), |_| 0),
            "r" | "br" | "fld" => match piece.child("rPr") {
                Some(run) => run,
                None => continue,
            },
            _ => continue,
        };
        let now = run.clone().close();
        for name in new {
            let stated = run_says(&now, name);
            if stated.is_some() && stated == run_says(from, name) {
                without(run, name);
            }
        }
        for name in gone.iter().filter(|name| run_says(&now, name).is_none()) {
            if let Some(value) = attr(default, name) {
                run.set_attr(name, value);
            }
            if let Some(fill) = child(default, name) {
                run.insert_ordered(Some(RUN_PROPERTIES), Owned::open(fill));
            }
        }
    }
}

fn internal(e: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(e.to_string(), WHERE)
}
