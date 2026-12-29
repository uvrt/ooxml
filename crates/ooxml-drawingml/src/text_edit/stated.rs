//! Owns: a text read as a spec states it ([`stated`]), the counterpart of `spec`: each run and
//! paragraph with every property it has of its own, on or off, also where the place gives the same,
//! since what a spec leaves out it can take of the text around it. A new piece begins where anything
//! changes, also what a spec has no word for: that is named beside the piece (`kept`).
//!
//! What it cannot give, though the text has it: the place of a break without a format of its own
//! (it is as the text before it), and a link within the deck, a gradient and the like, which words
//! that stay keep (`spec`).
//!
//! Must not: say what the place gives, or where a link goes (its relationship is the caller's).

use super::look::LINK;
use super::{a_child, is_a, run_text, Inline, LINE_BREAK};
use crate::text_format::{BulletFormat, ParagraphFormat, RunFormat, SymbolFace, BULLETS, FILLS, R_NS};
use ooxml_colour::spec::{parse, ColourSpec, DECK_SCHEMES};
use ooxml_text::script::is_private_use;
use ooxml_xml::view::local;
use ooxml_xml::Element;

/// What a paragraph with an equation has besides its text.
pub const EQUATION: &str = "an equation";
/// The sizes, the space beside a paragraph (points) and the line spacing (times single) a spec takes.
const SIZES: (f64, f64) = (1.0, 400.0);
const SPACES: (f64, f64) = (0.0, 1000.0);
const LINES: (f64, f64) = (0.1, 10.0);
/// From here on a text has letters a run's East Asian or complex-script face draws.
const FIRST_OTHER: char = '\u{590}';

/// A paragraph as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stated {
    /// Its text in one format after another; of a paragraph without text, one empty piece.
    pub pieces: Vec<StatedPiece>,
    /// What it states itself.
    pub format: ParagraphFormat,
    /// What else it has: `the bullet –`, `tab stops`.
    pub kept: Vec<String>,
}

/// Text in one format.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatedPiece {
    /// Its words, a line break as `\v`; a symbol's private-use characters, all the same one.
    pub text: String,
    /// What it states itself; a link by its relationship's id.
    pub format: RunFormat,
    /// What else it has: `raised`, `a field`.
    pub kept: Vec<String>,
    /// Whether it is a field, which stays one while its text does, so never part of another piece.
    pub field: bool,
}

/// The paragraphs of `body`.
#[must_use]
pub fn stated(body: &Element) -> Vec<Stated> {
    let paragraphs = body.child_elements().filter(|e| is_a(e, "p"));
    paragraphs.map(|p| paragraph(p)).collect()
}

fn paragraph(paragraph: &Element) -> Stated {
    let mut out = Stated::default();
    if let Some(properties) = a_child(paragraph, "pPr") {
        paragraph_format(properties, &mut out);
    }
    let line = Inline::read(paragraph);
    if line
        .others
        .iter()
        .any(|(_, e)| matches!(local(e), "AlternateContent" | "m"))
    {
        out.kept.push(EQUATION.to_owned());
    }
    for item in &line.items {
        let properties = a_child(item.element, "rPr");
        let is_break = is_a(item.element, "br");
        let text = if is_break {
            LINE_BREAK.to_string()
        } else {
            run_text(item.element)
        };
        let (mut format, mut kept) = run_format(properties.map(|p| &**p), &text);
        if is_break {
            (format.hyperlink, format.symbol) = (None, None);
            kept.clear();
            // (one that states nothing takes what the text before it has)
            if let Some(last) = out.pieces.last().filter(|_| format.is_empty()) {
                format = RunFormat {
                    hyperlink: None,
                    symbol: None,
                    ..last.format.clone()
                };
            }
        }
        let field = is_a(item.element, "fld");
        if field {
            kept.push("a field".to_owned());
        }
        let symbol = format.symbol.take();
        for text in stretches(&text, symbol.is_some()) {
            let symbol = symbol.clone().filter(|_| text.starts_with(is_symbol));
            let format = RunFormat {
                symbol,
                ..format.clone()
            };
            put(
                &mut out.pieces,
                StatedPiece {
                    text,
                    format,
                    kept: kept.clone(),
                    field,
                },
            );
        }
    }
    if out.pieces.is_empty() {
        let end = a_child(paragraph, "endParaRPr").map(|p| &**p);
        let format = RunFormat {
            hyperlink: None,
            symbol: None,
            ..run_format(end, "").0
        };
        out.pieces.push(StatedPiece {
            format,
            ..StatedPiece::default()
        });
    }
    out
}

/// `piece` after `pieces`, in the last one where it is like it; a break is, whatever the link.
fn put(pieces: &mut Vec<StatedPiece>, piece: StatedPiece) {
    if piece.text.is_empty() {
        return;
    }
    let is_break = piece.text.chars().eq([LINE_BREAK]);
    let like = |last: &&mut StatedPiece| {
        let same = last.format == piece.format && last.kept == piece.kept;
        let unlinked = RunFormat {
            hyperlink: None,
            ..last.format.clone()
        };
        let one = last.format.symbol.is_none() || last.text.chars().next() == piece.text.chars().next();
        !last.field && !piece.field && one && (same || is_break && unlinked == piece.format)
    };
    match pieces.last_mut().filter(like) {
        Some(last) => last.text.push_str(&piece.text),
        None => pieces.push(piece),
    }
}

/// Whether `ch` is a code of a symbol font, as Insert Symbol writes one.
fn is_symbol(ch: char) -> bool {
    ('\u{f020}'..='\u{f0ff}').contains(&ch)
}

/// `text` whole, or (`symbols`) each stretch of one symbol, and of other characters, by itself.
fn stretches(text: &str, symbols: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for ch in text.chars() {
        let one = |last: &&mut String| {
            let before = last.chars().last();
            !symbols || before == Some(ch) || !(is_symbol(ch) || before.is_some_and(is_symbol))
        };
        match out.last_mut().filter(one) {
            Some(last) => last.push(ch),
            None => out.push(ch.to_string()),
        }
    }
    out
}

/// A number as DrawingML writes it, a percentage in thousandths too where it has its sign.
fn number(value: &str) -> Option<f64> {
    match value.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f64>().ok().map(|v| v * 1000.0),
        None => value.trim().parse().ok(),
    }
}

/// Whether a spec takes `value`.
fn within(value: f64, (least, most): (f64, f64)) -> bool {
    (least..=most).contains(&value)
}

fn on(value: &str) -> bool {
    matches!(value, "1" | "true" | "on")
}

/// What a run (or a paragraph's end) with these `properties` states, and what else it has; `text`
/// is its text.
fn run_format(properties: Option<&Element>, text: &str) -> (RunFormat, Vec<String>) {
    let (mut out, mut kept) = (RunFormat::default(), Vec::new());
    let Some(properties) = properties else {
        return (out, kept);
    };
    let mut keep = |what: &str| kept.push(what.to_owned());
    for attribute in properties.attributes() {
        let value = &*attribute.value;
        let amount = number(value).unwrap_or(0.0);
        match attribute.name.local() {
            "b" => out.bold = Some(on(value)),
            "i" => out.italic = Some(on(value)),
            "u" => match value {
                "none" => out.underline = Some(false),
                "sng" => out.underline = Some(true),
                _ => keep("underlined in another way"),
            },
            "sz" if within(amount / 100.0, SIZES) => out.size = Some(amount / 100.0),
            "sz" => keep(&format!("{} pt", amount / 100.0)),
            "strike" if value != "noStrike" => keep("struck through"),
            "baseline" if amount > 0.0 => keep("raised"),
            "baseline" if amount < 0.0 => keep("lowered"),
            "cap" if value == "all" => keep("in capitals"),
            "cap" if value == "small" => keep("in small capitals"),
            "spc" if amount != 0.0 => keep(&format!("letters {} pt apart", amount / 100.0)),
            _ => {}
        }
    }
    let other = text.chars().any(|c| c >= FIRST_OTHER && !is_private_use(c));
    for child in properties.child_elements() {
        let face = child.attribute(None, "typeface").filter(|face| !face.is_empty());
        match local(child) {
            "solidFill" => match child.child_elements().next().and_then(|c| colour(c)) {
                Some(colour) => out.colour = Some(colour),
                None => keep("a colour of another kind"),
            },
            "gradFill" => keep("a gradient for its colour"),
            fill if FILLS.contains(&fill) => keep("another fill for its colour"),
            "latin" => out.font = face.map(str::to_owned),
            "ea" | "cs" if other && face.is_some_and(|f| !f.starts_with('+')) => {
                keep("a font for its script");
            }
            "sym" => {
                out.symbol = face.map(|face| SymbolFace {
                    typeface: face.to_owned(),
                    symbol_charset: child.attribute(None, "charset") == Some("2"),
                });
            }
            "highlight" => keep("highlighted"),
            "ln" if a_child(child, "noFill").is_none() => keep("an outline"),
            "effectLst" | "effectDag" if child.child_elements().next().is_some() => keep("an effect"),
            LINK => {
                let id = child.attribute(Some(R_NS), "id").filter(|id| !id.is_empty());
                match id.filter(|_| !within_deck(child)) {
                    Some(id) => {
                        out.hyperlink = Some(Some(id.to_owned()));
                        if child.attribute(None, "tooltip").is_some_and(|tip| !tip.is_empty()) {
                            keep("a tip on its link");
                        }
                    }
                    None => keep("a link within the deck"),
                }
            }
            _ => {}
        }
    }
    (out, kept)
}

/// Whether the link `link` (`a:hlinkClick`) goes to a slide or runs an action: a spec states an
/// address only.
pub(super) fn within_deck(link: &Element) -> bool {
    link.attribute(None, "action").is_some_and(|action| !action.is_empty())
}

/// The colour `element` (`a:schemeClr`, `a:srgbClr`) as a spec states it; `None` for one it cannot.
fn colour(element: &Element) -> Option<ColourSpec> {
    let value = element.attribute(None, "val")?;
    let mut said = match local(element) {
        "srgbClr" => format!("#{value}"),
        "schemeClr" => value.to_owned(),
        _ => return None,
    };
    for transform in element.child_elements() {
        said.push(' ');
        said.push_str(local(transform));
        if let Some(value) = transform.attribute(None, "val") {
            said.push('=');
            said.push_str(value);
        }
    }
    parse(&said, DECK_SCHEMES).ok()
}

/// What a paragraph with these `properties` states, and what else it has, put in `out`.
fn paragraph_format(properties: &Element, out: &mut Stated) {
    let mut keep = |what: &str| out.kept.push(what.to_owned());
    let format = &mut out.format;
    match properties.attribute(None, "algn") {
        Some("l") => format.align = Some("l"),
        Some("ctr") => format.align = Some("ctr"),
        Some("r") => format.align = Some("r"),
        Some("just") => format.align = Some("just"),
        Some(_) => keep("another alignment"),
        None => {}
    }
    format.level = properties.attribute(None, "lvl").and_then(|l| l.parse().ok());
    for child in properties.child_elements() {
        let name = local(child);
        match name {
            "spcBef" | "spcAft" | "lnSpc" => {
                let Some(space) = child.child_elements().next() else {
                    continue;
                };
                let Some(amount) = space.attribute(None, "val").and_then(number) else {
                    continue;
                };
                let percent = local(space) == "spcPct";
                let (value, range) = match name {
                    "lnSpc" => (amount / 100_000.0, LINES),
                    _ => (amount / 100.0, SPACES),
                };
                // (no space is none, in points or in lines)
                let said = within(value, range) && (percent == (name == "lnSpc") || amount == 0.0);
                match name {
                    "lnSpc" if said => format.line_spacing = Some(value),
                    "spcBef" if said => format.space_before = Some(value),
                    "spcAft" if said => format.space_after = Some(value),
                    "lnSpc" => keep("line spacing in points"),
                    _ => keep("space before or after in percent of a line"),
                }
            }
            "tabLst" if child.child_elements().next().is_some() => keep("tab stops"),
            _ if BULLETS.contains(&name) => {
                let of = |name: &str| child.attribute(None, name).unwrap_or_default();
                format.bullet = Some(match name {
                    "buNone" => BulletFormat::None,
                    "buAutoNum" => {
                        if of("type") != "arabicPeriod" {
                            keep(&format!("numbers of the kind {}", of("type")));
                        }
                        BulletFormat::Number
                    }
                    _ => {
                        if name == "buBlip" {
                            keep("a picture for its bullet");
                        } else if of("char") != "•" {
                            keep(&format!("the bullet {}", of("char")));
                        }
                        BulletFormat::Char { hanging: None }
                    }
                });
            }
            _ => {}
        }
    }
}
