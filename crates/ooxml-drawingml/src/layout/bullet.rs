//! Owns: a paragraph's bullet as the layout places it (ooxml-common's `textbody` bullet
//! functions, its numbering as PowerPoint draws it): its text -- a character, or an automatic
//! number in its scheme, counted in sequences as PowerPoint counts them ([`Counters`]) --
//! whether it is a picture, its size, how it is set ([`bullet_setting`]) and a picture's box
//! ([`PictureBox`]).
//!
//! Must not: choose the face that stands in for one the drawing lacks, or draw it (the painter does).

use crate::drawable::{Bullet, ParagraphProperties, RunProperties};
use crate::units::PX_PER_PT;
use ooxml_text::{DrawingMeasure, Faces, Setting, Style};
use std::collections::{BTreeMap, HashMap};

/// How automatic numbers are counted and written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AutoNumbers {
    /// 0.3.10's, Word's as docx2svg drew it: a count per scheme and level across the body,
    /// never restarted, and nine schemes (any other read as, or written, `arabicPeriod`), alphabetic
    /// numbers past z as a, b, ... z, aa, ab.
    Legacy,
    /// PowerPoint's ([`Counters`], [`format_auto_num`]).
    #[default]
    PowerPoint,
}

/// The schemes [`AutoNumbers::Legacy`] writes; any other is written `arabicPeriod`.
const LEGACY_SCHEMES: [&str; 9] = [
    "arabicPeriod",
    "arabicParenR",
    "arabicPlain",
    "romanUcPeriod",
    "romanLcPeriod",
    "alphaUcPeriod",
    "alphaLcPeriod",
    "alphaUcParenR",
    "alphaLcParenR",
];

/// The numbering sequences running in a body, by level: each its scheme, first number and
/// count. As PowerPoint counts (`powerpoint/observations/text-autonum-counting*.json`): a
/// numbered paragraph continues its level's sequence where it has the same scheme and start,
/// else starts one; any paragraph at a level ends every deeper level's sequence; one at the
/// level that is not numbered ends that level's; a paragraph without text takes no part.
#[derive(Debug, Clone, Default)]
pub struct Counters {
    rule: AutoNumbers,
    running: BTreeMap<i64, (String, i64, i64)>,
    /// [`AutoNumbers::Legacy`]'s counts, by scheme and level.
    legacy: HashMap<String, i64>,
}

impl Counters {
    /// No sequence running, counting by `rule`.
    pub fn new(rule: AutoNumbers) -> Counters {
        Counters {
            rule,
            ..Counters::default()
        }
    }

    /// An automatic number counted and written as [`AutoNumbers::Legacy`] does.
    fn legacy(&mut self, props: &ParagraphProperties, scheme: &str, start: i64) -> String {
        // the schemes the reader passes that 0.3.10's read as `arabicPeriod`; any other
        // (a scene's, as stated) counts under its own name, written `arabicPeriod`
        let scheme = if AUTO_NUMBER_SCHEMES.contains(&scheme) && !LEGACY_SCHEMES.contains(&scheme) {
            "arabicPeriod"
        } else {
            scheme
        };
        let count = self.legacy.entry(format!("{scheme}-{}", props.level)).or_insert(0);
        *count += 1;
        let index = start + *count - 1;
        match scheme {
            "alphaUcPeriod" => format!("{}.", alpha_bijective(index)),
            "alphaLcPeriod" => format!("{}.", alpha_bijective(index).to_lowercase()),
            "alphaUcParenR" => format!("{})", alpha_bijective(index)),
            "alphaLcParenR" => format!("{})", alpha_bijective(index).to_lowercase()),
            other => format_auto_num(other, index),
        }
    }

    /// Paragraph `props` (with text) counted: its number, where it is numbered.
    fn count(&mut self, props: &ParagraphProperties) -> Option<(String, i64)> {
        let level = props.level;
        self.running.retain(|l, _| *l <= level);
        let Some(Bullet::AutoNumber { scheme, start }) = props.bullet.as_ref() else {
            self.running.remove(&level);
            return None;
        };
        let count = match self.running.get(&level) {
            Some((s, f, n)) if s == scheme && f == start => n + 1,
            _ => 1,
        };
        self.running.insert(level, (scheme.clone(), *start, count));
        Some((scheme.clone(), start + count - 1))
    }
}

/// Whether the paragraph's bullet is a picture.
pub fn is_picture(props: &ParagraphProperties) -> bool {
    matches!(props.bullet, Some(Bullet::Picture { .. }))
}

/// The bullet's text of a paragraph with text, counting it; `None` for none or a picture.
pub fn bullet_text(props: &ParagraphProperties, counters: &mut Counters) -> Option<String> {
    if counters.rule == AutoNumbers::Legacy {
        return match props.bullet.as_ref()? {
            Bullet::Char(c) => Some(c.clone()),
            Bullet::AutoNumber { scheme, start } => Some(counters.legacy(props, scheme, *start)),
            Bullet::None | Bullet::Picture { .. } => None,
        };
    }
    let numbered = counters.count(props);
    match props.bullet.as_ref()? {
        Bullet::Char(c) => Some(c.clone()),
        Bullet::AutoNumber { .. } => numbered.map(|(scheme, number)| format_auto_num(&scheme, number)),
        Bullet::None | Bullet::Picture { .. } => None,
    }
}

/// The automatic number schemes [`format_auto_num`] writes as PowerPoint draws them
/// (`powerpoint/observations/text-autonum-all.json`); any other is written `arabicPeriod`.
pub const AUTO_NUMBER_SCHEMES: [&str; 19] = [
    "alphaLcParenBoth",
    "alphaUcParenBoth",
    "alphaLcParenR",
    "alphaUcParenR",
    "alphaLcPeriod",
    "alphaUcPeriod",
    "arabicParenBoth",
    "arabicParenR",
    "arabicPeriod",
    "arabicPlain",
    "romanLcParenBoth",
    "romanUcParenBoth",
    "romanLcParenR",
    "romanUcParenR",
    "romanLcPeriod",
    "romanUcPeriod",
    "circleNumDbPlain",
    "arabicDbPeriod",
    "arabicDbPlain",
];

/// An automatic number as its scheme writes it: the number in letters (`a`..`z`, then
/// `aa`, `bb`: the letter repeated), roman numerals (past 3999 with more `M`s), circled
/// digits (to 20, then plain), full-width digits or Arabic digits, with `(n)`, `n)`, `n.`
/// or nothing around it.
pub fn format_auto_num(scheme: &str, index: i64) -> String {
    let (body, wrap) = match scheme {
        "alphaLcParenBoth" | "alphaLcParenR" | "alphaLcPeriod" => (alpha(index).to_lowercase(), &scheme[7..]),
        "alphaUcParenBoth" | "alphaUcParenR" | "alphaUcPeriod" => (alpha(index), &scheme[7..]),
        "romanLcParenBoth" | "romanLcParenR" | "romanLcPeriod" => (roman(index).to_lowercase(), &scheme[7..]),
        "romanUcParenBoth" | "romanUcParenR" | "romanUcPeriod" => (roman(index), &scheme[7..]),
        "arabicParenBoth" | "arabicParenR" | "arabicPlain" => (index.to_string(), &scheme[6..]),
        "circleNumDbPlain" => return circled(index),
        "arabicDbPeriod" => return format!("{}\u{ff0e}", full_width(index)),
        "arabicDbPlain" => return full_width(index),
        _ => (index.to_string(), "Period"),
    };
    match wrap {
        "ParenBoth" => format!("({body})"),
        "ParenR" => format!("{body})"),
        "Plain" => body,
        _ => format!("{body}."),
    }
}

/// `①`..`⑳`, then the plain number.
fn circled(index: i64) -> String {
    match u32::try_from(index) {
        Ok(n @ 1..=20) => char::from_u32(0x2460 + n - 1).map_or_else(|| index.to_string(), String::from),
        _ => index.to_string(),
    }
}

/// The number in full-width digits.
fn full_width(index: i64) -> String {
    index
        .to_string()
        .chars()
        .map(|c| c.to_digit(10).and_then(|d| char::from_u32(0xff10 + d)).unwrap_or(c))
        .collect()
}

fn roman(number: i64) -> String {
    const NUMERALS: [(i64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    let mut remaining = number;
    for (value, symbol) in NUMERALS {
        while remaining >= value {
            out.push_str(symbol);
            remaining -= value;
        }
    }
    out
}

/// `A`..`Z`, then `AA`..`ZZ`, `AAA`...: the letter repeated once more each time round.
fn alpha(number: i64) -> String {
    if number < 1 {
        return number.to_string();
    }
    let letter = char::from(b'A' + u8::try_from((number - 1).rem_euclid(26)).unwrap_or(0));
    let times = usize::try_from((number - 1).div_euclid(26) + 1).unwrap_or(1);
    std::iter::repeat_n(letter, times).collect()
}

/// `number` in letters as 0.3.10 wrote it: A to Z, then AA, AB, ...
fn alpha_bijective(number: i64) -> String {
    let mut out = Vec::new();
    let mut remaining = number;
    while remaining > 0 {
        remaining -= 1;
        out.push(char::from(b'A' + u8::try_from(remaining.rem_euclid(26)).unwrap_or(0)));
        remaining = remaining.div_euclid(26);
    }
    out.iter().rev().collect()
}

/// The bullet's size, points, for text of `text_size` points.
pub fn bullet_size_pt(props: &ParagraphProperties, text_size: f64) -> f64 {
    if let Some(points) = props.bullet_size_points {
        return points;
    }
    if let Some(percent) = props.bullet_size_percent {
        return text_size * (percent / 100_000.0);
    }
    text_size
}

/// A picture bullet's box on its line, px.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PictureBox {
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
    /// How far its foot is above the baseline.
    pub raised: f64,
}

/// How high PowerPoint draws a picture bullet, of the bullet's size.
const PICTURE_HEIGHT: f64 = 0.7;

impl PictureBox {
    /// As high as the bullet is large, as wide, its foot on the baseline: a bullet of `size` points
    /// (0.3.10's).
    pub(super) fn square(size: f64) -> PictureBox {
        let side = size * PX_PER_PT;
        PictureBox {
            width: side,
            height: side,
            raised: 0.0,
        }
    }

    /// As PowerPoint for Windows draws one of `props`, its text of `text_size` points and beginning
    /// with the run `first` (`powerpoint/observations/windows/bullets.json`): 0.7 times the bullet's
    /// size high, as wide as the picture's own proportion makes it, its middle as far above the
    /// baseline as the middle of what the upright of the bullet's face reaches up and down, also
    /// before bold or italic text (`windows/cuts.json`).
    pub(super) fn measured(
        props: &ParagraphProperties,
        text_size: f64,
        first: &RunProperties,
        m: &dyn DrawingMeasure,
    ) -> PictureBox {
        let set = bullet_setting(props, text_size, first, "");
        let size = set.size * PX_PER_PT;
        let height = PICTURE_HEIGHT * size;
        let proportion = match props.bullet {
            Some(Bullet::Picture { proportion, .. }) => proportion,
            _ => 1.0,
        };
        let middle = |(up, down): (f64, f64)| (up - down) / 2.0 * size;
        PictureBox {
            width: height * proportion,
            height,
            raised: m
                .reach(set.faces, set.style)
                .map_or(0.0, |reach| middle(reach) - height / 2.0),
        }
    }
}

/// How the bullet `text` of a paragraph is set, its text of `text_size` points and beginning with
/// the run `first`, whose face a bullet takes that has no `buFont` or a theme's (`+mj-lt`, as the
/// numbers PowerPoint makes have: Windows draws them in the text's face).
pub fn bullet_setting<'a>(
    props: &'a ParagraphProperties,
    text_size: f64,
    first: &'a RunProperties,
    text: &str,
) -> Setting<'a> {
    // a number of more than one character takes the first run's spacing (text-spacing.json,
    // bullet-short@600)
    let several = text.chars().nth(1).is_some();
    let own = props.bullet_font.as_deref().filter(|face| !face.starts_with('+'));
    Setting {
        size: bullet_size_pt(props, text_size),
        style: Style::REGULAR,
        faces: Faces {
            latin: own.or(first.font_family.as_deref()),
            east_asian: first.font_family_ea.as_deref(),
            complex: first.font_family_cs.as_deref(),
            symbol: None,
        },
        spacing: if several { first.letter_spacing() } else { 0.0 },
        advances: first.kern.advances(text_size),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_powerpoint_draws_them() {
        let drawn = |scheme: &str, from: i64| (from..from + 3).map(|n| format_auto_num(scheme, n)).collect::<Vec<_>>();
        assert_eq!(drawn("alphaLcParenBoth", 8), ["(h)", "(i)", "(j)"]);
        assert_eq!(drawn("alphaUcPeriod", 25), ["Y.", "Z.", "AA."]);
        assert_eq!(drawn("alphaLcPeriod", 26), ["z.", "aa.", "bb."]);
        assert_eq!(drawn("romanLcParenBoth", 8), ["(viii)", "(ix)", "(x)"]);
        assert_eq!(drawn("romanUcParenR", 3999), ["MMMCMXCIX)", "MMMM)", "MMMMI)"]);
        assert_eq!(drawn("arabicParenBoth", 8), ["(8)", "(9)", "(10)"]);
        assert_eq!(drawn("arabicPlain", 98), ["98", "99", "100"]);
        assert_eq!(drawn("circleNumDbPlain", 19), ["\u{2472}", "\u{2473}", "21"]);
        assert_eq!(drawn("arabicDbPeriod", 9)[1], "\u{ff11}\u{ff10}\u{ff0e}");
        assert_eq!(drawn("arabicDbPlain", 8)[0], "\u{ff18}");
        assert_eq!(drawn("thaiNumPeriod", 8)[0], "8.");
    }

    fn numbered(level: i64, scheme: &str, start: i64) -> ParagraphProperties {
        ParagraphProperties {
            level,
            bullet: Some(Bullet::AutoNumber {
                scheme: scheme.into(),
                start,
            }),
            ..ParagraphProperties::default()
        }
    }

    #[test]
    fn sequences_as_powerpoint_counts_them() {
        let plain = |level: i64, bullet: Bullet| ParagraphProperties {
            level,
            bullet: Some(bullet),
            ..ParagraphProperties::default()
        };
        let a = numbered(0, "arabicPeriod", 1);
        let paragraphs = [
            a.clone(),
            a.clone(),
            numbered(0, "alphaLcPeriod", 1),
            a.clone(),
            plain(0, Bullet::None),
            a.clone(),
            numbered(1, "arabicPeriod", 1),
            numbered(1, "arabicPeriod", 1),
            a.clone(),
            plain(1, Bullet::Char("\u{2022}".into())),
            a.clone(),
            numbered(1, "arabicPeriod", 1),
            numbered(0, "arabicPeriod", 5),
            a.clone(),
        ];
        let mut counters = Counters::new(AutoNumbers::PowerPoint);
        let drawn: Vec<String> = paragraphs
            .iter()
            .map(|p| bullet_text(p, &mut counters).unwrap_or_default())
            .collect();
        assert_eq!(
            drawn,
            ["1.", "2.", "a.", "1.", "", "1.", "1.", "2.", "2.", "\u{2022}", "3.", "1.", "5.", "1."]
        );
    }
}
