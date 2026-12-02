//! Owns: a paragraph's bullet as the layout places it (ooxml-common's `textbody` bullet
//! functions, its numbering as PowerPoint draws it): its text -- a character, or an automatic
//! number in its scheme, counted in sequences as PowerPoint counts them ([`Counters`]) --
//! whether it is a picture, and its size.
//!
//! Must not: choose the face a bullet is drawn in, or draw it (the painter does).

use crate::drawable::{Bullet, ParagraphProperties};
use std::collections::BTreeMap;

/// The numbering sequences running in a body, by level: each its scheme, first number and
/// count. As PowerPoint counts (`powerpoint/observations/text-autonum-counting*.json`): a
/// numbered paragraph continues its level's sequence where it has the same scheme and start,
/// else starts one; any paragraph at a level ends every deeper level's sequence; one at the
/// level that is not numbered ends that level's; a paragraph without text takes no part.
#[derive(Debug, Clone, Default)]
pub struct Counters {
    running: BTreeMap<i64, (String, i64, i64)>,
}

impl Counters {
    /// No sequence running.
    pub fn new() -> Counters {
        Counters::default()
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
        let mut counters = Counters::new();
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
