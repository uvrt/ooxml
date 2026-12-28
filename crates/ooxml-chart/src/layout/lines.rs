//! Owns: where the chart engine ends a line of a chart's text, as data ([`RULES`]), and the lines it
//! fills by it: names along an axis (level, turned or down the side), a radar's names and a
//! legend's entries. Measured in PowerPoint and Word for Mac, which do the same
//! (`powerpoint/observations/chart-name-spaces.json`, `word/observations/chart-name-spaces-word.json`,
//! chart-name-spaces-2026-12-28); Windows is not measured, and wins once it is.
//!
//! Must not: be used for a paragraph (`ooxml-text` fills those by other rules: a no-break space
//! holds there, and here it does not), or choose how names stand.

use super::consts::LABEL_ELLIPSIS;
use super::text::{ChartFont, Ruler};
use ooxml_base::pynum::py_max;
use ooxml_text::breaks::BREAK_AFTER;
use ooxml_text::script::{is_cjk, kinsoku_allows};

/// No text takes more lines than this (a font of no height would take any number).
pub(super) const MOST_LINES: usize = 200;

/// What a line does at a character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    /// It may end there; the character is dropped where it does.
    EndsAt,
    /// It may end after it.
    EndsAfter,
    /// It never ends there.
    Holds,
}

/// A group of characters, and what they do in a chart's text.
struct Group {
    chars: &'static [char],
    line: Line,
    /// Whether it parts the words whose widest decides if names stand level.
    parts: bool,
}

/// Every character with a rule of its own; any other is a letter of its word. The cases are those
/// of `chart-name-spaces.json`, `<kind>-<key>` of each kind.
const RULES: &[Group] = &[
    // keys space, two, three, tab, nbsp, en, em, ideographic
    Group {
        chars: &[' ', '\t', '\u{A0}', '\u{2002}', '\u{2003}', '\u{3000}'],
        line: Line::EndsAt,
        parts: true,
    },
    // not measured: the same as the en and the em space in Unicode, and what ends a line anyway
    Group {
        chars: &['\u{2000}', '\u{2001}', '\r', '\u{85}', '\u{2028}', '\u{2029}'],
        line: Line::EndsAt,
        parts: true,
    },
    // keys hyphen, dash, em-dash
    Group {
        chars: &BREAK_AFTER,
        line: Line::EndsAfter,
        parts: false,
    },
    // keys ogham, third, sixth, figure, punctuation, thin, hair, zero, narrow (U+2005 is not
    // measured, one of their kind)
    Group {
        chars: &[
            '\u{1680}', '\u{2004}', '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{200B}',
            '\u{202F}',
        ],
        line: Line::Holds,
        parts: true,
    },
    // (keys math, joiner, nb-hyphen, soft, slash, question, comma: letters of their word)
];

fn rule(c: char) -> (Line, bool) {
    let group = RULES.iter().find(|group| group.chars.contains(&c));
    group.map_or((Line::Holds, false), |group| (group.line, group.parts))
}

fn dropped(c: char) -> bool {
    rule(c).0 == Line::EndsAt
}

/// The widest of the words of `text` that decide whether names stand level, points.
pub(super) fn widest_part(ruler: &Ruler<'_>, text: &str) -> f64 {
    let words = text.split(|c| c == '\n' || rule(c).1);
    words.map(|word| ruler.width(word)).fold(0.0, py_max)
}

/// A piece of a text no line ends inside of its own accord: what is drawn of it, and the spaces
/// after it, which a line that ends there drops.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Piece<'t> {
    pub word: &'t str,
    pub gap: &'t str,
}

/// The pieces of one line of a file's text, its first spaces part of the first; `east_asian`:
/// a line may end on either side of an East Asian character too, where Japanese lets it.
pub(super) fn pieces(text: &str, east_asian: bool) -> impl Iterator<Item = Piece<'_>> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let start = rest.len() - rest.trim_start_matches(dropped).len();
        let mut chars = rest.char_indices().skip_while(|(at, _)| *at < start).peekable();
        let mut end = rest.len();
        while let Some((at, c)) = chars.next() {
            let Some(&(next, after)) = chars.peek() else { break };
            let ends = dropped(after)
                || (rule(c).0 == Line::EndsAfter && rule(after).0 != Line::EndsAfter)
                || (east_asian && (is_cjk(c) || is_cjk(after)) && kinsoku_allows(Some(c), Some(after)));
            if ends && next > at {
                end = next;
                break;
            }
        }
        let (word, after) = rest.split_at(end);
        let next = after.trim_start_matches(dropped);
        let (gap, _) = after.split_at(after.len() - next.len());
        rest = next;
        Some(Piece { word, gap })
    })
}

/// How a text is filled.
#[derive(Debug, Clone, Copy)]
pub(super) struct Filling {
    /// The most lines; what is left is cut in the last.
    pub most: usize,
    /// Whether a piece wider than the room is broken inside.
    pub inside: bool,
    /// Whether a line may end beside an East Asian character.
    pub east_asian: bool,
}

/// One line of a name beside an axis.
#[derive(Debug, Clone, PartialEq)]
pub struct NameLine {
    /// What is drawn.
    pub text: String,
    /// Its advance without the ellipsis of a cut one, points.
    pub width: f64,
    /// Whether the name was cut here.
    pub cut: bool,
    /// Whether it ends inside a word, which goes on in the next line.
    pub broken: bool,
}

impl NameLine {
    /// A line that is not cut.
    pub fn whole(text: String, font: &ChartFont) -> NameLine {
        NameLine {
            width: font.width(&text),
            text,
            cut: false,
            broken: false,
        }
    }
}

/// Where the longest start of `text` that is at most `room` wide ends, at least a character on.
fn start_in(text: &str, ruler: &Ruler<'_>, room: f64) -> usize {
    let (mut kept, mut width) = (0, 0.0);
    for (at, c) in text.char_indices() {
        width = ruler.widened(width, c.encode_utf8(&mut [0; 4]));
        if kept > 0 && width > room {
            break;
        }
        kept = at + c.len_utf8();
    }
    kept
}

/// The width of a line `width` wide with `more` after it, `None` past `room`: no more of it is
/// measured than the room holds.
fn within(width: f64, more: &str, ruler: &Ruler<'_>, room: f64) -> Option<f64> {
    more.chars().try_fold(width, |width, c| {
        let wider = ruler.widened(width, c.encode_utf8(&mut [0; 4]));
        (wider <= room).then_some(wider)
    })
}

/// The pieces of `text` that fit in `room`: where the last ends, and where what follows it starts
/// (its spaces dropped); `None` where not even the first fits.
fn fitting(text: &str, ruler: &Ruler<'_>, room: f64, east_asian: bool) -> Option<(usize, usize)> {
    let (mut width, mut found, mut at) = (0.0, None, 0);
    for piece in pieces(text, east_asian) {
        let Some(wider) = within(width, piece.word, ruler, room) else {
            break;
        };
        let end = at + piece.word.len();
        at = end + piece.gap.len();
        found = Some((end, at));
        width = ruler.widened(wider, piece.gap);
    }
    found
}

/// `text` cut to `room` with an ellipsis: after the last piece that fits, else in the first.
fn cut_name(text: &str, font: &ChartFont, room: f64, east_asian: bool) -> NameLine {
    let (ruler, room) = (font.ruler(), room - font.width(LABEL_ELLIPSIS));
    let end = fitting(text, &ruler, room, east_asian).map_or_else(|| start_in(text, &ruler, room), |(end, _)| end);
    let kept = text.get(..end).unwrap_or(text);
    NameLine {
        width: ruler.width(kept),
        text: format!("{kept}{LABEL_ELLIPSIS}"),
        cut: true,
        broken: false,
    }
}

/// `text` in lines of `room`, at its own line breaks and where a line may end. Spaces are kept as
/// written, but for those a line ends at.
pub(super) fn fill(text: &str, font: &ChartFont, room: f64, how: Filling) -> Vec<NameLine> {
    let ruler = font.ruler();
    let mut lines = Vec::new();
    let mut parts = text.split('\n').filter(|p| !p.is_empty()).peekable();
    while let Some(part) = parts.next() {
        let last = parts.peek().is_none();
        // (what ends a text counts in its width; what ends another line of it is dropped)
        let mut rest = if last { part } else { part.trim_end_matches(dropped) };
        while !rest.is_empty() {
            let full = lines.len() + 1 >= how.most;
            let found = fitting(rest, &ruler, room, how.east_asian);
            if found.is_some_and(|(_, next)| next == rest.len()) {
                if full && !last {
                    // (what follows its own line break is what is cut)
                    lines.push(cut_name(rest, font, room, how.east_asian));
                    return lines;
                }
                lines.push(NameLine::whole(rest.to_owned(), font));
                break;
            }
            if full {
                lines.push(cut_name(rest, font, room, how.east_asian));
                return lines;
            }
            let (end, next) = found.unwrap_or_else(|| {
                if how.inside {
                    let end = start_in(rest, &ruler, room);
                    return (end, end);
                }
                let first = pieces(rest, how.east_asian).next();
                first.map_or((rest.len(), rest.len()), |p| (p.word.len(), p.word.len() + p.gap.len()))
            });
            // (a piece left whole that ends the text keeps its spaces)
            let end = if next == rest.len() { next } else { end };
            let (line, _) = rest.split_at(end);
            lines.push(NameLine {
                broken: found.is_none() && how.inside,
                ..NameLine::whole(line.to_owned(), font)
            });
            rest = rest.get(next..).unwrap_or("");
        }
    }
    lines
}

/// A name in at most `most` lines of `room`, a word wider than the room broken inside.
pub fn fill_name(text: &str, font: &ChartFont, room: f64, most: usize) -> Vec<NameLine> {
    let how = Filling {
        most,
        inside: true,
        east_asian: false,
    };
    fill(text, font, room, how)
}

/// A level name broken to its band, every piece whole.
pub fn level_name(text: &str, font: &ChartFont, band: f64) -> Vec<NameLine> {
    let how = Filling {
        most: usize::MAX,
        inside: false,
        east_asian: false,
    };
    fill(text, font, if band > 0.0 { band } else { f64::INFINITY }, how)
}

/// A radar's name broken to `room`, every piece whole; an empty one is one empty line. (Office breaks
/// a wider piece inside and cuts the name, by the lines its place holds: not followed.)
pub fn radar_name(text: &str, font: &ChartFont, room: f64) -> Vec<String> {
    let lines = level_name(text, font, room);
    if lines.is_empty() {
        return vec![String::new()];
    }
    lines.into_iter().map(|line| line.text).collect()
}

/// A legend's entry broken to `column`; an empty one is one empty line.
pub fn wrapped(text: &str, font: &ChartFont, column: f64) -> Vec<String> {
    let how = Filling {
        most: MOST_LINES,
        inside: true,
        east_asian: true,
    };
    let room = if column > 0.0 { column } else { f64::INFINITY };
    let lines = fill(text, font, room, how);
    if lines.is_empty() {
        return vec![String::new()];
    }
    lines.into_iter().map(|line| line.text).collect()
}
