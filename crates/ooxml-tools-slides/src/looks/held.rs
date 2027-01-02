//! Owns: how a shape stands to the deck's looks ([`Looks::stands`]): what it states of its fill,
//! line, corner and shadow ([`Has`]) compared as values ([`super::facts`]) with what each look says.
//!
//! - A shape has a look when it has all the look says of them and nothing of its own beside that.
//!   What it does not draw is nothing of its own, whether it says `none` or nothing; nor is what the
//!   template gives a new shape (`a:spDef`), or a tile behind an icon is made with, or its style. Its text is not compared.
//! - A shape with a record of a look is held against that one; another against all: it is like the one
//!   it differs from in one piece alone and shares most others with.
//! - A corner is compared on a rectangle alone, in points as it is shown. What a look does not say of
//!   a line (its width) is not compared, nor is a line's or a connector's anything but its line.
//!
//! Must not: change a shape, or word a reply (`crate::check::template`).

use super::facts::{shadow_of, shadow_says, Line, Paint, SOLID};
use super::follow::pieces::ROUND;
use super::follow::{bare, bare_of, made_of};
use super::wear::{corner_of, fill, outline, shadow, shown_size, ROUNDED, ROUNDEST, SQUARE};
use super::words::{colour_words, LookWords, Piece, Said};
use crate::args::Dash;
use crate::shapes::glued::drawingml_like;
use crate::shapes::look::{effects_of, written, Look};
use crate::shapes::outlined;
use ooxml_base::pyfmt::general;
use ooxml_drawingml::look_words;
use ooxml_drawingml::read::fill::{effects, fill_element, line as read_line};
use ooxml_drawingml::shape_props::fill_of;
use ooxml_schema::a;
use ooxml_slides::default_text::Made;
use ooxml_slides::looks::{KeptLook, Worn};
use ooxml_slides::new_look::NewLook;
use ooxml_slides::EMU_PER_POINT;
use ooxml_tools::ArgEnum;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};

/// The pieces that make a shape one to hold against the looks.
const DRAWN: [Piece; 3] = [Piece::Fill, Piece::Line, Piece::Shadow];
/// The width of a line that states none, EMU.
const THIN: i64 = 9_525;
/// 1/60000 degree, as an angle is stated.
const PER_DEGREE: f64 = 60_000.0;
/// How far a corner may be off, points: one is told, and made a look of, in whole points.
const CORNER: f64 = 0.5;

/// What a new shape of each kind states in one theme: the template's default.
pub(crate) struct Defaults([Element; 3]);

impl Defaults {
    /// Those of `theme` (an `a:theme`): the template's own where the deck's look `default` is written
    /// over them, as a shape that has that look has it of a look.
    pub(crate) fn of(theme: Option<&Element>, default: Option<&KeptLook>) -> Defaults {
        let given = |made| NewLook::of_template(theme, made, default).given_to(&bare(made));
        Defaults([Made::Shape, Made::TextBox, Made::Line].map(given))
    }

    fn properties(&self, made: Made) -> Option<&Element> {
        let [shape, text, line] = &self.0;
        let of = match made {
            Made::Shape => shape,
            Made::TextBox => text,
            Made::Line => line,
        };
        child(of, "spPr")
    }
}

/// A piece as a shape has it.
#[derive(Debug)]
struct State<T> {
    /// What it states, where that is drawn.
    value: Option<T>,
    /// Whether that is its own: not the template's default.
    own: bool,
    /// Whether it states nothing, and its style gives it something.
    styled: bool,
}

/// What a shape has of the pieces of a look.
#[derive(Debug)]
pub(crate) struct Has<'a> {
    properties: &'a Element,
    made: Made,
    worn: Option<Worn>,
    fill: State<Paint>,
    line: State<Line>,
    shadow: State<(String, String)>,
    /// A rectangle's: its adjustment, and its shorter side as shown, points.
    corner: Option<(i64, f64)>,
    /// Whether its fill is its value's, by a scale: nothing to hold against a look.
    scaled: bool,
}

impl<'a> Has<'a> {
    /// What `shape`, shown `scale` times as large as it says, has over `defaults`; `None` where it has
    /// nothing of its own to compare.
    pub(crate) fn of(shape: &'a Element, defaults: &Defaults, scale: (f64, f64)) -> Option<Has<'a>> {
        let properties = child(shape, "spPr")?;
        let (made, worn) = (made_of(shape), Worn::of(shape));
        let own_kind = worn.as_ref().and_then(|worn| bare_of(&worn.of));
        let base = match &own_kind {
            Some(bare) => child(bare, "spPr"),
            None => defaults.properties(made),
        };
        let styled = |name: &str| {
            let reference = child(shape, "style").and_then(|style| child(style, name));
            reference.and_then(|r| attr(r, "idx")).is_some_and(|index| index != "0")
        };
        let drawn = worn.as_ref().is_some_and(|worn| worn.of == Worn::DRAWN);

        let now = Paint::filling(properties);
        let none = |paint: &Option<Paint>| paint.as_ref().is_some_and(|paint| paint.way == "none");
        // (an SVG's shape is black where nothing says otherwise)
        let unsaid = drawn && !worn.as_ref().is_some_and(|worn| worn.own.contains(Piece::Fill.name())) && {
            let black = |paint: &Paint| paint.is("#000000") || paint.is("theme tx1");
            now.as_ref().is_some_and(black)
        };
        let fill = State {
            own: now.is_some() && !none(&now) && !unsaid && now != base.and_then(Paint::filling),
            styled: now.is_none() && styled("fillRef"),
            value: now.filter(|paint| paint.way != "none"),
        };

        let now = Line::of(properties);
        let (hidden, by_style) = (none(&now.paint), now.paint.is_none() && styled("lnRef"));
        let stated = now.paint.is_some() || by_style && now != Line::default();
        let line = State {
            own: stated && !hidden && !same_line(&now, &base.map(Line::of).unwrap_or_default()),
            styled: by_style,
            value: (stated && !hidden).then_some(now),
        };

        let says = |of: &Element| shadow_of(of).flatten().map(shadow_says);
        let value = says(properties);
        let shadow = State {
            own: value.is_some() && value != base.and_then(says),
            styled: false,
            value,
        };
        if !(fill.own && made != Made::Line || line.own || shadow.own && made != Made::Line) {
            return None;
        }
        Some(Has {
            properties,
            made,
            worn,
            fill,
            line,
            shadow,
            corner: corner_shown(shape, properties, scale),
            scaled: false,
        })
    }

    /// Whether it is drawn by a path of its own.
    pub(crate) fn is_freeform(&self) -> bool {
        child(self.properties, "custGeom").is_some()
    }

    /// This with a fill that says its value by a scale: no look is asked for it.
    pub(crate) fn coloured_by_scale(mut self) -> Has<'a> {
        self.scaled = true;
        self
    }

    /// Whether its fill says its value by a scale.
    pub(crate) fn is_scaled(&self) -> bool {
        self.scaled
    }

    /// Whether it has the record of a look.
    pub(crate) fn has_record(&self) -> bool {
        self.worn.is_some()
    }

    pub(crate) fn is_line(&self) -> bool {
        self.made == Made::Line
    }

    fn own(&self, piece: Piece) -> bool {
        match piece {
            Piece::Fill => self.fill.own && !self.is_line() && !self.scaled,
            Piece::Line => self.line.own,
            Piece::Shadow => self.shadow.own && !self.is_line(),
            _ => false,
        }
    }

    /// The fixed colour `piece` (a fill or a line) is, alone and as it is: `#1F4E79`.
    pub(crate) fn fixed(&self, piece: Piece) -> Option<&str> {
        let paint = match piece {
            Piece::Fill => self.fill.value.as_ref(),
            Piece::Line => self.line.value.as_ref().and_then(|line| line.paint.as_ref()),
            _ => None,
        }?;
        let [(_, colour)] = paint.stops.as_slice() else {
            return None;
        };
        (paint.way.is_empty() && colour.starts_with('#') && !colour.contains(' ')).then_some(colour)
    }

    /// `piece` in the words of a look: `inherit` where it is its style's.
    pub(crate) fn words(&self, piece: Piece) -> String {
        let name = piece.name();
        let unsaid = |styled: bool| format!("{name} {}", if styled { "inherit" } else { "none" });
        match piece {
            Piece::Fill if self.fill.value.is_some() => {
                let fill = fill_of(self.properties).and_then(|fill| fill_element(fill));
                fill.map_or_else(|| unsaid(false), |fill| look_words::fill(&fill))
            }
            Piece::Fill => unsaid(self.fill.styled),
            Piece::Line if self.line.value.is_some() => {
                let line = child(self.properties, "ln").and_then(|line| read_line(Some(a::Ln::new(line))));
                line.map_or_else(|| unsaid(false), |line| look_words::line(name, &line))
            }
            Piece::Line => unsaid(self.line.styled),
            Piece::Shadow if self.shadow.value.is_some() => self.shadow_words().unwrap_or_else(|| unsaid(false)),
            Piece::Corner => format!("{name} {}", general(self.corner_points().unwrap_or(0.0).round(), 6)),
            _ => unsaid(false),
        }
    }

    fn shadow_words(&self) -> Option<String> {
        let list = child(self.properties, "effectLst")?;
        let shadow = effects(Some(a::EffectList::new(list)))?.outer_shadow?;
        Some(format!(
            "shadow {} blur {} distance {} angle {}",
            look_words::colour(&shadow.colour),
            general(shadow.blur / EMU_PER_POINT, 4),
            general(shadow.distance / EMU_PER_POINT, 4),
            general(shadow.direction / PER_DEGREE, 6)
        ))
    }

    fn corner_points(&self) -> Option<f64> {
        #[allow(clippy::cast_precision_loss, reason = "it is at most 50,000")]
        self.corner
            .map(|(adjustment, side)| side * adjustment.clamp(0, ROUNDEST) as f64 / 100_000.0)
    }

    /// All of it in the words of a look, where a look can say it.
    pub(crate) fn as_look(&self) -> Option<String> {
        let mut said: Vec<String> = Vec::new();
        for (piece, styled) in [(Piece::Fill, self.fill.styled), (Piece::Line, self.line.styled)] {
            if !styled {
                said.push(self.words(piece));
            }
        }
        if self.corner_points().is_some_and(|points| points >= 0.5) {
            said.push(self.words(Piece::Corner));
        }
        if self.shadow.value.is_some() {
            said.push(self.words(Piece::Shadow));
        }
        let said = look_words::joined(&said);
        LookWords::kept(&said).map(|_| said)
    }
}

/// The corner of a rectangle `shape`: its adjustment, and its shorter side as shown, points.
fn corner_shown(shape: &Element, properties: &Element, scale: (f64, f64)) -> Option<(i64, f64)> {
    let preset = child(properties, "prstGeom").and_then(|geometry| attr(geometry, "prst"))?;
    if preset != ROUNDED && preset != SQUARE {
        return None;
    }
    let (width, height) = shown_size(properties, scale)?;
    #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
    let side = width.min(height) as f64 / EMU_PER_POINT;
    Some((corner_of(shape).unwrap_or(ROUND), side))
}

fn dash(line: &Line) -> &str {
    line.dash.as_deref().unwrap_or(SOLID)
}

fn same_line(one: &Line, other: &Line) -> bool {
    one.paint == other.paint && one.width == other.width && dash(one) == dash(other)
}

/// A look, and what it writes of each piece.
struct Held {
    name: String,
    words: LookWords,
    fill: Option<Paint>,
    line: Line,
    shadow: Option<(String, String)>,
}

impl Held {
    fn of(kept: KeptLook) -> Option<Held> {
        let words = LookWords::kept(&kept.words)?;
        let shape = bare(Made::Shape);
        let a = drawingml_like(&shape);
        let mut properties = Owned::like(&a, "spPr");
        if let Some(line) = &words.line {
            outlined(&mut properties, &a, &outline(line));
        }
        let look = Look {
            fill: words.fill.as_ref().map(fill),
            effects: effects_of(words.shadow.as_ref().map(shadow).as_ref(), None).ok()?,
        };
        written(&mut properties, &a, &look, None).ok()?;
        let properties = properties.close();
        Some(Held {
            fill: Paint::filling(&properties),
            line: Line::of(&properties),
            shadow: shadow_of(&properties).flatten().map(shadow_says),
            name: kept.name,
            words,
        })
    }

    /// Whether it says what `piece` is, and that is what `has` states.
    fn shares(&self, has: &Has<'_>, piece: Piece) -> bool {
        match piece {
            Piece::Fill => !has.scaled && matches!(self.words.fill, Some(Said::Is(_))) && has.fill.value == self.fill,
            Piece::Shadow => matches!(self.words.shadow, Some(Said::Is(_))) && has.shadow.value == self.shadow,
            Piece::Line => {
                let (Some(Said::Is(says)), Some(now)) = (&self.words.line, &has.line.value) else {
                    return false;
                };
                // (a gradient along a line turns with its size)
                let painted = match (&now.paint, &self.line.paint) {
                    (Some(now), Some(said)) if has.is_line() => now.stops == said.stops,
                    (now, said) => now == said,
                };
                let wide = now.width == self.line.width
                    || now.width.is_none() && !has.line.styled && self.line.width == Some(THIN);
                (says.colour.is_none() || painted)
                    && (says.width.is_none() || wide)
                    && (says.dash.is_none() || dash(now) == dash(&self.line))
            }
            _ => false,
        }
    }

    /// Whether `has` has `piece` as this says it, or, where this says nothing of it, nothing of its own.
    fn agrees(&self, has: &Has<'_>, piece: Piece) -> bool {
        let nothing = |said_none: bool, is_none: bool, styled: bool| {
            if said_none {
                is_none && !styled
            } else {
                !has.own(piece)
            }
        };
        match piece {
            Piece::Fill if has.scaled => true,
            Piece::Fill if !matches!(self.words.fill, Some(Said::Is(_))) => {
                nothing(self.words.fill.is_some(), has.fill.value.is_none(), has.fill.styled)
            }
            Piece::Line if !matches!(self.words.line, Some(Said::Is(_))) => {
                nothing(self.words.line.is_some(), has.line.value.is_none(), has.line.styled)
            }
            Piece::Shadow if !matches!(self.words.shadow, Some(Said::Is(_))) => {
                nothing(self.words.shadow.is_some(), has.shadow.value.is_none(), false)
            }
            Piece::Corner => {
                let (Some(said), Some((adjustment, side)), Some(now)) =
                    (self.words.corner, has.corner, has.corner_points())
                else {
                    return true;
                };
                // (one resized since keeps its adjustment)
                let given = has.worn.as_ref().and_then(|worn| worn.corner) == Some(adjustment);
                given || (now - said.min(side / 2.0)).abs() <= CORNER
            }
            _ => self.shares(has, piece),
        }
    }

    /// Whether its `piece`, a fill or a line, is the theme colour `slot` alone.
    fn is_coloured(&self, piece: Piece, slot: &str) -> bool {
        let paint = match piece {
            Piece::Fill => self.fill.as_ref(),
            Piece::Line => self.line.paint.as_ref(),
            _ => None,
        };
        paint.is_some_and(|paint| paint.is(&format!("theme {slot}")))
    }

    /// The pieces `has` differs in.
    fn differs(&self, has: &Has<'_>) -> Vec<Piece> {
        let pieces: &[Piece] = match has.is_line() {
            true => &[Piece::Line],
            false => &[Piece::Fill, Piece::Line, Piece::Corner, Piece::Shadow],
        };
        pieces
            .iter()
            .copied()
            .filter(|piece| !self.agrees(has, *piece))
            .collect()
    }
}

/// How a shape stands to the looks.
#[derive(Debug, PartialEq)]
pub(crate) enum Stands {
    /// It has one.
    In,
    /// It is the look at this place but for these pieces.
    But(usize, Vec<Piece>),
    /// It is like none: the first of its pieces that is in no look, or all it has of its own.
    Out(Vec<Piece>),
}

/// A deck's looks.
pub(crate) struct Looks(Vec<Held>);

impl Looks {
    /// Of `kept`, those whose words are read here.
    pub(crate) fn of(kept: Vec<KeptLook>) -> Looks {
        Looks(kept.into_iter().filter_map(Held::of).collect())
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The name of the look at `at`.
    pub(crate) fn name(&self, at: usize) -> &str {
        self.0.get(at).map_or("", |look| &look.name)
    }

    /// What the look at `at` says of `pieces`; `inherit` of one it does not say.
    pub(crate) fn says(&self, at: usize, pieces: &[Piece]) -> String {
        let said = |piece: &Piece| {
            let said = self.0.get(at).and_then(|look| look.words.said(*piece));
            said.unwrap_or_else(|| format!("{} inherit", piece.name()))
        };
        look_words::joined(&pieces.iter().map(said).collect::<Vec<_>>())
    }

    /// Whether the look at `at` says all of `pieces`: a shape given it has them so.
    pub(crate) fn gives(&self, at: usize, pieces: &[Piece]) -> bool {
        let look = self.0.get(at);
        look.is_some_and(|look| pieces.iter().all(|piece| look.words.said(*piece).is_some()))
    }

    /// How `has` stands to them; `slot` is the theme colour a fixed one is today.
    pub(crate) fn stands<'s>(&self, has: &Has<'_>, slot: impl Fn(&str) -> Option<&'s str>) -> Stands {
        let of_record = |worn: &Worn| {
            let same = |look: &Held| look.name.to_lowercase() == worn.look.to_lowercase();
            self.0.iter().position(same).filter(|_| worn.of != Worn::TEXT)
        };
        if let Some(at) = has.worn.as_ref().and_then(of_record) {
            let differs = self.0.get(at).map(|look| look.differs(has)).unwrap_or_default();
            return match differs.is_empty() {
                true => Stands::In,
                false => Stands::But(at, differs),
            };
        }
        // (the look it shares most with, and how many pieces)
        let mut near: Option<(usize, Stands)> = None;
        for (at, look) in self.0.iter().enumerate() {
            let differs = look.differs(has);
            if differs.is_empty() {
                return Stands::In;
            }
            let [piece] = differs.as_slice() else { continue };
            // (the look's own colour, but fixed, is like it as well)
            let fixed = has
                .fixed(*piece)
                .and_then(&slot)
                .is_some_and(|slot| look.is_coloured(*piece, slot));
            let shared = usize::from(fixed) + DRAWN.iter().filter(|piece| look.shares(has, **piece)).count();
            if shared > near.as_ref().map_or(0, |(most, _)| *most) {
                near = Some((shared, Stands::But(at, differs)));
            }
        }
        near.map(|(_, stands)| stands).unwrap_or_else(|| {
            let own: Vec<Piece> = DRAWN.into_iter().filter(|piece| has.own(*piece)).collect();
            let in_none = |piece: &&Piece| !self.0.iter().any(|look| look.shares(has, **piece));
            match own.iter().find(in_none) {
                _ if has.scaled && own.is_empty() => Stands::In,
                Some(piece) => Stands::Out(vec![*piece]),
                None => Stands::Out(own),
            }
        })
    }

    /// What `ppt_set_shape` takes to give a shape `piece` as the look at `at` says it; `None` where it
    /// takes more than one shape's own numbers, or cannot say it.
    pub(crate) fn mend(&self, at: usize, piece: Piece) -> Option<(&'static str, Value)> {
        let words = &self.0.get(at)?.words;
        let number = |value: Option<f64>, name: &str, out: &mut Map<String, Value>| {
            if let Some(value) = value {
                out.insert(name.to_owned(), json!(value));
            }
        };
        Some(match piece {
            Piece::Fill => match words.fill.as_ref()? {
                Said::None => ("fill", json!("none")),
                Said::Is(colours) => match colours.stops.as_slice() {
                    [(colour, _)] => ("fill", json!(colour_words(colour))),
                    _ => return None,
                },
            },
            Piece::Line => match &words.line {
                None | Some(Said::None) => ("line", json!({"color": "none"})),
                Some(Said::Is(line)) => {
                    let mut out = Map::new();
                    match line.colour.as_ref().map(|colours| colours.stops.as_slice()) {
                        Some([(colour, _)]) => {
                            out.insert("color".to_owned(), json!(colour_words(colour)));
                        }
                        Some(_) => return None,
                        None => {}
                    }
                    number(line.width, "width", &mut out);
                    if let Some(dash) = line.dash {
                        <Dash as ArgEnum>::from_str_value(dash)?;
                        out.insert("dash".to_owned(), json!(dash));
                    }
                    ("line", Value::Object(out))
                }
            },
            Piece::Shadow => match &words.shadow {
                None | Some(Said::None) => ("shadow", json!({"color": "none"})),
                Some(says) => {
                    let shadow = shadow(says);
                    let mut out = Map::new();
                    if let Some(colour) = shadow.color {
                        out.insert("color".to_owned(), json!(colour));
                    }
                    number(shadow.blur, "blur", &mut out);
                    number(shadow.distance, "distance", &mut out);
                    number(shadow.angle, "angle", &mut out);
                    ("shadow", Value::Object(out))
                }
            },
            _ => return None,
        })
    }
}
