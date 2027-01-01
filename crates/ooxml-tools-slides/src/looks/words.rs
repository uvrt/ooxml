//! Owns: the words a look is said in, one spelling for an argument, for the deck that keeps it
//! and for a reply: pieces apart by `;`, each its name and what it is.
//!
//! ```text
//! fill bg1; line #DDE5DF 0.75 dash; corner 6; shadow #000000 alpha=16% blur 10 distance 3 angle 90;
//! text tx1 32 bold; icon bg1 20 tile 30; fill accent1 > accent2 75% > accent3 90
//! ```
//!
//! - A colour is what every tool takes; several with `>` between them are a gradient, spread
//!   evenly but for those followed by where they stand (`75%`), its angle after them, or `circle`,
//!   `rect` or `shape` (a line's width after that) for one from the middle outwards. A theme colour stays one: its hex is
//!   never written for it.
//! - `none` for a piece: not there, whatever lies under it. `inherit`: the look says nothing of it.
//! - A change says only what it changes ([`LookWords::changed`]): `text 28` keeps the colour.
//! - What a file's look is described in (`ooxml_drawingml::look_words`) reads here as the same.
//! - Six digits alone are a colour, a shorter number is a size.
//!
//! Must not: keep a look, or give one to a shape.

use crate::text::spec::deck_colour;
use ooxml_base::pyfmt::repr_str;
use ooxml_colour::spec::ColourSpec;
use ooxml_drawingml::look_words::{joined, PERCENT};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::Value;
use std::fmt::Write;

/// A look that would do, for a refusal.
pub(crate) const EXAMPLE: &str = "fill bg1; line #DDE5DF 0.75; corner 6; shadow #000000 alpha=16% blur 10 distance 3 \
                                  angle 90; text tx1 14";
/// The dashes a line has (`a:prstDash`): those `Line.dash` names, and the rest a file may state.
const DASHES: [&str; 11] = [
    "solid",
    "dash",
    "dot",
    "dashDot",
    "lgDash",
    "sysDash",
    "sysDot",
    "lgDashDot",
    "lgDashDotDot",
    "sysDashDot",
    "sysDashDotDot",
];
/// What a file's fill or line may be, said so where one is described, and no look's.
const NOT_IN_A_LOOK: [&str; 4] = ["picture", "pattern", "group", "theme"];
/// What text takes, for a refusal.
const TEXT_TAKES: &str = "a colour, a size, bold, italic, not bold and not italic";
/// The angle of a gradient that says none: from the top down.
pub(crate) const ANGLE: f64 = 90.0;
/// The kinds of gradient that go from the middle outwards.
const RINGS: [&str; 3] = ["circle", "rect", "shape"];

/// What a look says of one piece.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Said<T> {
    /// Not there.
    None,
    /// As this says.
    Is(T),
}

/// The colours of a fill or a line: one, or a gradient's.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Colours {
    /// Each, and where it stands (0-100), where that is said.
    pub stops: Vec<(ColourSpec, Option<f64>)>,
    /// Degrees.
    pub angle: Option<f64>,
    /// `circle`, `rect` or `shape`.
    pub rings: Option<&'static str>,
}

/// A line: what is `None` is left to what lies under the look.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LineWords {
    pub colour: Option<Colours>,
    /// Points.
    pub width: Option<f64>,
    pub dash: Option<&'static str>,
}

/// A shadow, in points and degrees; what is `None` is as `ppt_add_shape` has it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct ShadowWords {
    pub colour: Option<ColourSpec>,
    pub blur: Option<f64>,
    pub distance: Option<f64>,
    pub angle: Option<f64>,
}

/// Text's look.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TextWords {
    pub colour: Option<ColourSpec>,
    /// Points.
    pub size: Option<f64>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
}

/// An icon's: its colour, its longer side and the side of the tile behind it in points.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct IconWords {
    pub colour: Option<ColourSpec>,
    pub size: Option<f64>,
    pub tile: Option<f64>,
}

/// A look: each piece `None` where it says nothing of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LookWords {
    pub fill: Option<Said<Colours>>,
    pub line: Option<Said<LineWords>>,
    /// Points; 0 is square.
    pub corner: Option<f64>,
    pub shadow: Option<Said<ShadowWords>>,
    pub text: Option<TextWords>,
    pub icon: Option<IconWords>,
}

/// A piece of a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Piece {
    Fill,
    Line,
    Corner,
    Shadow,
    Text,
    Icon,
}

impl Piece {
    /// Every piece, in the order they are written.
    pub const ALL: [Piece; 6] = [
        Piece::Fill,
        Piece::Line,
        Piece::Corner,
        Piece::Shadow,
        Piece::Text,
        Piece::Icon,
    ];

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            Piece::Fill => "fill",
            Piece::Line => "line",
            Piece::Corner => "corner",
            Piece::Shadow => "shadow",
            Piece::Text => "text",
            Piece::Icon => "icon",
        }
    }

    pub fn named(name: &str) -> Option<Piece> {
        Piece::ALL.into_iter().find(|piece| piece.name() == name)
    }
}

/// What a change of a look says: a piece named and not said is taken out of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct LookChange {
    /// What it says.
    pub says: LookWords,
    /// The pieces it takes out (`inherit`).
    pub without: Vec<Piece>,
}

impl LookChange {
    /// `given` read.
    ///
    /// # Errors
    /// Nothing said; a piece that is none or is said twice; a word a piece does not take; a colour
    /// that is not one.
    pub(crate) fn read(given: &str) -> Result<LookChange, ToolError> {
        let mut change = LookChange::default();
        let mut seen: Vec<Piece> = Vec::new();
        for said in given.split([';', '\n']).map(str::trim).filter(|said| !said.is_empty()) {
            let (name, rest) = said.split_once([' ', ':']).unwrap_or((said, ""));
            let rest = rest.trim_start_matches([' ', ':']).trim();
            let Some(piece) = Piece::named(&name.to_lowercase()) else {
                not_in_a_look(name)?;
                let names = Piece::ALL.map(Piece::name);
                return Err(refused(format!(
                    "a look says {}, with ; between them, not {}",
                    names.join(", "),
                    repr_str(said)
                )));
            };
            if seen.contains(&piece) {
                return Err(refused(format!("{} is said twice; say each piece once", piece.name())));
            }
            seen.push(piece);
            change.piece(piece, rest).map_err(|error| {
                let mended = (piece == Piece::Line).then(|| width_added(rest)).flatten();
                match mended {
                    Some(line) => error.with_way_out(WayOut::one(Value::from(given.replacen(said, &line, 1)))),
                    None => error,
                }
            })?;
        }
        if seen.is_empty() {
            return Err(refused("say what the look is".to_owned()));
        }
        Ok(change)
    }

    fn piece(&mut self, piece: Piece, rest: &str) -> Result<(), ToolError> {
        if matches!(piece, Piece::Fill | Piece::Line) {
            not_in_a_look(rest.split_whitespace().next().unwrap_or_default())?;
        }
        let says = &mut self.says;
        let none = match rest.to_lowercase().as_str() {
            "" => return Err(refused(format!("{} says nothing", piece.name()))),
            "inherit" => {
                self.without.push(piece);
                return Ok(());
            }
            word => word == "none",
        };
        match piece {
            Piece::Fill if none => says.fill = Some(Said::None),
            Piece::Line if none => says.line = Some(Said::None),
            Piece::Shadow if none => says.shadow = Some(Said::None),
            Piece::Corner if none => says.corner = Some(0.0),
            Piece::Text | Piece::Icon if none => {
                let name = piece.name();
                return Err(refused(format!(
                    "{name} has no none; {name} inherit leaves it out of the look"
                )));
            }
            Piece::Fill => says.fill = Some(Said::Is(fill(rest)?)),
            Piece::Line => says.line = Some(Said::Is(line(rest)?)),
            Piece::Corner => says.corner = Some(corner(rest)?),
            Piece::Shadow => says.shadow = Some(Said::Is(shadow(rest)?)),
            Piece::Text => says.text = Some(text(rest)?),
            Piece::Icon => says.icon = Some(icon(rest)?),
        }
        Ok(())
    }
}

impl LookWords {
    /// `words`, as a deck keeps them, read; `None` where a later version, or a hand, wrote what is
    /// no look here.
    pub(crate) fn kept(words: &str) -> Option<LookWords> {
        LookChange::read(words).ok().map(|change| change.says)
    }

    /// Whether it says nothing.
    pub(crate) fn is_empty(&self) -> bool {
        *self == LookWords::default()
    }

    /// This look with `change` made: what it does not say stays, within a piece too.
    pub(crate) fn changed(mut self, change: &LookChange) -> LookWords {
        let says = change.says.clone();
        if let Some(fill) = says.fill {
            self.fill = Some(fill);
        }
        self.line = match (self.line, says.line) {
            (Some(Said::Is(own)), Some(Said::Is(new))) => Some(Said::Is(LineWords {
                colour: new.colour.or(own.colour),
                width: new.width.or(own.width),
                dash: new.dash.or(own.dash),
            })),
            (own, new) => new.or(own),
        };
        self.corner = says.corner.or(self.corner);
        self.shadow = match (self.shadow, says.shadow) {
            (Some(Said::Is(own)), Some(Said::Is(new))) => Some(Said::Is(ShadowWords {
                colour: new.colour.or(own.colour),
                blur: new.blur.or(own.blur),
                distance: new.distance.or(own.distance),
                angle: new.angle.or(own.angle),
            })),
            (own, new) => new.or(own),
        };
        self.text = match (self.text, says.text) {
            (Some(own), Some(new)) => Some(TextWords {
                colour: new.colour.or(own.colour),
                size: new.size.or(own.size),
                bold: new.bold.or(own.bold),
                italic: new.italic.or(own.italic),
            }),
            (own, new) => new.or(own),
        };
        self.icon = match (self.icon, says.icon) {
            (Some(own), Some(new)) => Some(IconWords {
                colour: new.colour.or(own.colour),
                size: new.size.or(own.size),
                tile: new.tile.or(own.tile),
            }),
            (own, new) => new.or(own),
        };
        for piece in &change.without {
            self.take_out(*piece);
        }
        self
    }

    /// This look without what `other` says nothing of, within a line and a text too.
    pub(crate) fn within(&self, other: &LookWords) -> LookWords {
        let mut out = self.clone();
        for piece in Piece::ALL {
            if other.said(piece).is_none() {
                out.take_out(piece);
            }
        }
        if let (Some(Said::Is(line)), Some(Said::Is(says))) = (&mut out.line, &other.line) {
            line.colour.take_if(|_| says.colour.is_none());
            line.width.take_if(|_| says.width.is_none());
            line.dash.take_if(|_| says.dash.is_none());
            out.line.take_if(|line| *line == Said::Is(LineWords::default()));
        }
        if let (Some(text), Some(says)) = (&mut out.text, &other.text) {
            text.colour.take_if(|_| says.colour.is_none());
            text.size.take_if(|_| says.size.is_none());
            text.bold.take_if(|_| says.bold.is_none());
            text.italic.take_if(|_| says.italic.is_none());
            out.text.take_if(|text| *text == TextWords::default());
        }
        out
    }

    /// This look with what `other` says of `piece`, or nothing where that says nothing.
    pub(crate) fn take_from(&mut self, other: &LookWords, piece: Piece) {
        match piece {
            Piece::Fill => self.fill.clone_from(&other.fill),
            Piece::Line => self.line.clone_from(&other.line),
            Piece::Corner => self.corner = other.corner,
            Piece::Shadow => self.shadow.clone_from(&other.shadow),
            Piece::Text => self.text.clone_from(&other.text),
            Piece::Icon => self.icon.clone_from(&other.icon),
        }
    }

    /// This look without `piece`.
    pub(crate) fn take_out(&mut self, piece: Piece) {
        match piece {
            Piece::Fill => self.fill = None,
            Piece::Line => self.line = None,
            Piece::Corner => self.corner = None,
            Piece::Shadow => self.shadow = None,
            Piece::Text => self.text = None,
            Piece::Icon => self.icon = None,
        }
    }

    /// Every colour it names.
    pub(crate) fn colours_mut(&mut self) -> impl Iterator<Item = &mut ColourSpec> {
        let fill = match &mut self.fill {
            Some(Said::Is(colours)) => Some(colours),
            _ => None,
        };
        let line = match &mut self.line {
            Some(Said::Is(line)) => line.colour.as_mut(),
            _ => None,
        };
        let shadow = match &mut self.shadow {
            Some(Said::Is(shadow)) => shadow.colour.as_mut(),
            _ => None,
        };
        let stops = fill
            .into_iter()
            .chain(line)
            .flat_map(|colours| colours.stops.iter_mut());
        let text = self.text.as_mut().and_then(|text| text.colour.as_mut());
        let icon = self.icon.as_mut().and_then(|icon| icon.colour.as_mut());
        stops.map(|(colour, _)| colour).chain(shadow).chain(text).chain(icon)
    }

    /// The words of `piece`, its name first; `None` where it says nothing of it.
    pub(crate) fn said(&self, piece: Piece) -> Option<String> {
        let mut out = piece.name().to_owned();
        match piece {
            Piece::Fill => match self.fill.as_ref()? {
                Said::None => out.push_str(" none"),
                Said::Is(colours) => put_colours(&mut out, colours),
            },
            Piece::Line => match self.line.as_ref()? {
                Said::None => out.push_str(" none"),
                Said::Is(line) => {
                    if let Some(colours) = &line.colour {
                        put_colours(&mut out, colours);
                        // (a gradient's width is read after its angle)
                        let turned = colours.angle.is_some() || colours.rings.is_some();
                        if colours.stops.len() > 1 && line.width.is_some() && !turned {
                            put(&mut out, "", Some(ANGLE));
                        }
                    }
                    put(&mut out, "", line.width);
                    if let Some(dash) = line.dash {
                        let _ = write!(out, " {dash}");
                    }
                }
            },
            Piece::Corner => put(&mut out, "", Some(self.corner?)),
            Piece::Shadow => match self.shadow.as_ref()? {
                Said::None => out.push_str(" none"),
                Said::Is(shadow) => {
                    put_colour(&mut out, shadow.colour.as_ref());
                    put(&mut out, "blur ", shadow.blur);
                    put(&mut out, "distance ", shadow.distance);
                    put(&mut out, "angle ", shadow.angle);
                }
            },
            Piece::Text => {
                let text = self.text.as_ref()?;
                put_colour(&mut out, text.colour.as_ref());
                put(&mut out, "", text.size);
                for (on, is, is_not) in [(text.bold, "bold", "not bold"), (text.italic, "italic", "not italic")] {
                    if let Some(on) = on {
                        let _ = write!(out, " {}", if on { is } else { is_not });
                    }
                }
            }
            Piece::Icon => {
                let icon = self.icon.as_ref()?;
                put_colour(&mut out, icon.colour.as_ref());
                put(&mut out, "", icon.size);
                put(&mut out, "tile ", icon.tile);
            }
        }
        Some(out)
    }
}

/// The look in its words, which [`LookChange::read`] reads as the same.
impl std::fmt::Display for LookWords {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let said: Vec<String> = Piece::ALL.into_iter().filter_map(|piece| self.said(piece)).collect();
        f.write_str(&joined(&said))
    }
}

fn put(out: &mut String, name: &str, number: Option<f64>) {
    if let Some(number) = number {
        let _ = write!(out, " {name}{number}");
    }
}

fn put_colour(out: &mut String, colour: Option<&ColourSpec>) {
    if let Some(colour) = colour {
        let _ = write!(out, " {}", colour_words(colour));
    }
}

fn put_colours(out: &mut String, colours: &Colours) {
    for (at, (colour, position)) in colours.stops.iter().enumerate() {
        out.push_str(if at == 0 { " " } else { " > " });
        out.push_str(&colour_words(colour));
        if let Some(position) = position {
            let _ = write!(out, " {position}%");
        }
    }
    put(out, "", colours.angle);
    if let Some(rings) = colours.rings {
        let _ = write!(out, " {rings}");
    }
}

/// `colour` as a colour argument says it.
pub(crate) fn colour_words(colour: &ColourSpec) -> String {
    use ooxml_colour::spec::SpecKind;
    let mut out = match colour.kind() {
        SpecKind::Scheme => colour.value().to_owned(),
        SpecKind::Rgb => format!("#{}", colour.value()),
    };
    for (name, value) in colour.modifiers() {
        #[allow(clippy::cast_precision_loss, reason = "a modifier is far below 2^52")]
        let _ = match value {
            Some(value) if PERCENT.contains(name) => write!(out, " {name}={}%", *value as f64 / 1000.0),
            // (an angle, in 60,000ths of a degree)
            Some(value) => write!(out, " {name}={value}"),
            None => write!(out, " {name}"),
        };
    }
    out
}

/// A piece's words, a colour's taken from its front.
struct Words<'w> {
    piece: Piece,
    left: std::iter::Peekable<std::str::SplitWhitespace<'w>>,
}

impl<'w> Words<'w> {
    fn of(piece: Piece, said: &'w str) -> Words<'w> {
        Words {
            piece,
            left: said.split_whitespace().peekable(),
        }
    }

    /// The colour at the front, with its modifiers: `None` where a number or one of `own` stands
    /// there.
    fn colour(&mut self, own: &[&str]) -> Result<Option<ColourSpec>, ToolError> {
        let starts = self.left.peek().is_some_and(|word| {
            let digits = word.len() == 6 && word.bytes().all(|b| b.is_ascii_digit());
            digits || (number(word).is_none() && !own.iter().any(|name| name.eq_ignore_ascii_case(word)))
        });
        if !starts {
            return Ok(None);
        }
        let mut given = self.left.next().unwrap_or_default().to_owned();
        // (`accent 1`, as Office writes it)
        if let Some(digit) = self.left.peek().filter(|word| word.len() == 1) {
            let joined = format!("{given}{digit}");
            if deck_colour(&given).is_err() && deck_colour(&joined).is_ok() {
                given = joined;
                self.left.next();
            }
        }
        while let Some(word) = self
            .left
            .next_if(|word| word.contains('=') || matches!(*word, "comp" | "inv" | "gray" | "gamma" | "invGamma"))
        {
            given.push(' ');
            given.push_str(word);
        }
        let colour = deck_colour(&given).map_err(|error| refused(format!("{}: {}", self.piece.name(), error.0)))?;
        Ok(Some(colour))
    }

    /// The number the next word is, `most` at most.
    fn number(&mut self, what: &str, most: f64) -> Result<f64, ToolError> {
        let word = self.left.next().unwrap_or_default();
        let read = number(word).filter(|n| (0.0..=most).contains(n));
        read.ok_or_else(|| {
            let name = self.piece.name();
            refused(format!(
                "{name}: {what} is a number from 0 to {most}, not {}",
                repr_str(word)
            ))
        })
    }

    fn unknown(&self, word: &str, takes: &str) -> ToolError {
        refused(format!("{} takes {takes}, not {}", self.piece.name(), repr_str(word)))
    }
}

/// A finite number, `pt` after it or not.
fn number(word: &str) -> Option<f64> {
    let digits = word.strip_suffix("pt").unwrap_or(word);
    let plain = digits.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    digits.parse::<f64>().ok().filter(|n| plain && n.is_finite())
}

/// `said`'s colours, those with `>` between them, and its words after the last.
fn colours<'w>(piece: Piece, said: &'w str, own: &[&str]) -> Result<(Option<Colours>, Words<'w>), ToolError> {
    let parts: Vec<&str> = said.split('>').collect();
    let many = parts.len() > 1;
    let mut stops = Vec::new();
    let mut words = Words::of(piece, "");
    for (at, part) in parts.iter().enumerate() {
        words = Words::of(piece, part);
        let Some(colour) = words.colour(own)? else {
            if many {
                return Err(refused(format!("{}: a colour on each side of >", piece.name())));
            }
            return Ok((None, words));
        };
        let position = words.left.peek().and_then(|word| number(word.strip_suffix('%')?));
        if let Some(position) = position.filter(|_| many) {
            if position > 100.0 {
                return Err(refused(format!("{}: a colour stands at 0% to 100%", piece.name())));
            }
            words.left.next();
        }
        stops.push((colour, position.filter(|_| many)));
        if at + 1 < parts.len() {
            if let Some(word) = words.left.next() {
                return Err(words.unknown(word, "a colour, and where it stands (40%), before >"));
            }
        }
    }
    let colours = Colours {
        stops,
        angle: None,
        rings: None,
    };
    Ok((Some(colours), words))
}

/// The gradient from the middle outwards that `word` names; `radial`, as a file's is said whose rings
/// are not told apart, a circle's.
fn rings(word: &str) -> Option<&'static str> {
    let word = if word.eq_ignore_ascii_case("radial") {
        "circle"
    } else {
        word
    };
    RINGS.into_iter().find(|known| word.eq_ignore_ascii_case(known))
}

fn fill(said: &str) -> Result<Colours, ToolError> {
    let takes = "a colour, or colours with > between them, then an angle, circle, rect or shape";
    let (found, mut words) = colours(Piece::Fill, said, &[])?;
    let Some(mut fill) = found else {
        return Err(words.unknown(said, takes));
    };
    let gradient = fill.stops.len() > 1;
    while let Some(word) = words.left.peek().copied() {
        if !gradient || fill.angle.is_some() || fill.rings.is_some() {
            return Err(words.unknown(word, takes));
        }
        if let Some(rings) = rings(word) {
            fill.rings = Some(rings);
            words.left.next();
        } else if number(word).is_some() {
            fill.angle = Some(words.number("the angle", 360.0)?);
        } else {
            return Err(words.unknown(word, takes));
        }
    }
    Ok(fill)
}

fn line(said: &str) -> Result<LineWords, ToolError> {
    let (mut colour, mut words) = colours(Piece::Line, said, &DASHES)?;
    if let Some(gradient) = colour.as_mut().filter(|colours| colours.stops.len() > 1) {
        gradient.rings = words.left.peek().and_then(|word| rings(word));
        if gradient.rings.is_some() {
            words.left.next();
        } else {
            // (one number could be either: never guessed)
            match words.left.clone().take(2).filter(|word| number(word).is_some()).count() {
                0 => {}
                2 => gradient.angle = Some(words.number("the angle", 360.0)?),
                _ => {
                    return Err(refused(
                        "line: colours with > between them take an angle, then the width: 90 0.75".to_owned(),
                    ))
                }
            }
        }
    }
    let mut line = LineWords {
        colour,
        ..LineWords::default()
    };
    while let Some(word) = words.left.peek().copied() {
        let dash = DASHES.iter().find(|dash| word.eq_ignore_ascii_case(dash));
        if let (Some(dash), None) = (dash, line.dash) {
            line.dash = Some(dash);
            words.left.next();
        } else if line.width.is_none() && number(word).is_some() {
            line.width = Some(words.number("the width", 1000.0)?);
        } else {
            return Err(words.unknown(word, "a colour, a width in points and a dash"));
        }
    }
    Ok(line)
}

/// `said`, a line of several colours with one number, which could be its angle or its width, as the
/// piece that says both: a number a line is as wide as its width, another its angle. `None` for
/// another line, or one wrong beyond that.
fn width_added(said: &str) -> Option<String> {
    const WIDEST: f64 = 20.0;
    let (colour, words) = colours(Piece::Line, said, &DASHES).ok()?;
    let mut colour = colour.filter(|colours| colours.stops.len() > 1)?;
    let rest: Vec<&str> = words.left.collect();
    let (first, dash) = rest.split_first()?;
    let (angle, width) = match number(first)? {
        width if width > 0.0 && width <= WIDEST => (ANGLE, width),
        angle => (angle, 0.75),
    };
    colour.angle = Some(angle);
    let mut said = String::new();
    put_colours(&mut said, &colour);
    let said = format!("{said} {width} {}", dash.join(" "));
    // (read by [`line`] alone: [`LookChange::read`] asks here)
    let line = line(&said).ok()?;
    let look = LookWords {
        line: Some(Said::Is(line)),
        ..LookWords::default()
    };
    Some(look.to_string())
}

fn corner(said: &str) -> Result<f64, ToolError> {
    let mut words = Words::of(Piece::Corner, said);
    let corner = words.number("points", 1000.0)?;
    match words.left.next() {
        Some(word) => Err(words.unknown(word, "one number of points")),
        None => Ok(corner),
    }
}

fn shadow(said: &str) -> Result<ShadowWords, ToolError> {
    let mut words = Words::of(Piece::Shadow, said);
    let mut shadow = ShadowWords {
        colour: words.colour(&["blur", "distance", "angle"])?,
        ..ShadowWords::default()
    };
    while let Some(word) = words.left.next() {
        let (slot, most) = match word.to_lowercase().as_str() {
            "blur" => (&mut shadow.blur, 1000.0),
            "distance" => (&mut shadow.distance, 1000.0),
            "angle" => (&mut shadow.angle, 360.0),
            _ => return Err(words.unknown(word, "a colour, then blur, distance and angle, each with its number")),
        };
        *slot = Some(words.number(word, most)?);
    }
    Ok(shadow)
}

fn text(said: &str) -> Result<TextWords, ToolError> {
    let own = ["bold", "not_bold", "italic", "not_italic", "not", "size"];
    let mut words = Words::of(Piece::Text, said);
    let mut text = TextWords {
        colour: words.colour(&own)?,
        ..TextWords::default()
    };
    while let Some(word) = words.left.peek().copied() {
        match word.to_lowercase().as_str() {
            "bold" => text.bold = Some(true),
            "not_bold" => text.bold = Some(false),
            "italic" => text.italic = Some(true),
            "not" => {
                words.left.next();
                match words.left.peek().map(|word| word.to_lowercase()).as_deref() {
                    Some("bold") => text.bold = Some(false),
                    Some("italic") => text.italic = Some(false),
                    _ => return Err(words.unknown(word, TEXT_TAKES)),
                }
            }
            "not_italic" => text.italic = Some(false),
            // (`size 14`, as the arguments of other tools say it)
            "size" => {}
            _ if text.size.is_none() && number(word).is_some() => {
                let size = words.number("the size", 400.0)?;
                if size < 1.0 {
                    return Err(refused("text: the size is 1 to 400 points".to_owned()));
                }
                text.size = Some(size);
                continue;
            }
            _ => return Err(words.unknown(word, TEXT_TAKES)),
        }
        words.left.next();
    }
    if text == TextWords::default() {
        return Err(words.unknown(said, TEXT_TAKES));
    }
    Ok(text)
}

fn icon(said: &str) -> Result<IconWords, ToolError> {
    let takes = "a colour, a size in points and tile with its side";
    let mut words = Words::of(Piece::Icon, said);
    let mut icon = IconWords {
        colour: words.colour(&["size", "tile"])?,
        ..IconWords::default()
    };
    while let Some(word) = words.left.peek().copied() {
        let (slot, what) = match word.to_lowercase().as_str() {
            "tile" => (&mut icon.tile, "the tile's side"),
            _ => (&mut icon.size, "the size"),
        };
        if slot.is_some() {
            return Err(words.unknown(word, takes));
        }
        // (`size 20`, as the arguments of other tools say it)
        if ["tile", "size"].iter().any(|name| word.eq_ignore_ascii_case(name)) {
            words.left.next();
        } else if number(word).is_none() {
            return Err(words.unknown(word, takes));
        }
        let side = words.number(what, 4000.0)?;
        if side < 1.0 {
            return Err(refused(format!("icon: {what} is 1 to 4000 points")));
        }
        *slot = Some(side);
    }
    if icon == IconWords::default() {
        return Err(words.unknown(said, takes));
    }
    Ok(icon)
}

/// Refuses `word` where it is one of [`NOT_IN_A_LOOK`].
fn not_in_a_look(word: &str) -> Result<(), ToolError> {
    if !NOT_IN_A_LOOK.iter().any(|name| name.eq_ignore_ascii_case(word)) {
        return Ok(());
    }
    let names = NOT_IN_A_LOOK.join(", ");
    Err(refused(format!(
        "a look has none of {names}: its fill and line are a colour, or colours with > between them"
    )))
}

fn refused(message: String) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from(EXAMPLE)))
}

#[cfg(test)]
mod tests;
