//! Owns: the one order and the one equality of texts, case aside, that formulas and an
//! AutoFilter's criteria share ([`order`], [`equal`]), and what a pattern takes ([`like`]).
//! Measured in Excel for Mac 16.106 (crates/ooxml-oracle/excel/observations/
//! text-order-excel.json, replayed by `tests/collate.rs`): marks come before digits before
//! letters; letters are compared without their accents first, and only texts alike so far by
//! them, the one without first. Excel's own sort puts texts in this order too.
//!
//! Where Excel for Windows is known to order texts another way the answer is a [`Doubt`]: it
//! passes over `-` and `'`, orders marks and accents among themselves otherwise, and has
//! accented letters in places of their own in some languages ([`Letters::Own`]).
//!
//! Must not: know a cell or a workbook.

use ooxml_base::pystr::casefold;
use std::cmp::Ordering;
use std::sync::Arc;

/// Why two texts are not compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// Excel was not measured with this character, or takes it for another.
    Character(char),
    /// They first differ in two marks (`a.b`, `a/b`), which Windows orders otherwise.
    Marks,
    /// A hyphen, a dash or an apostrophe decides, which Windows passes over.
    Hyphen,
    /// Only the accents of their letters decide (`côte`, `coté`), or do in a language
    /// whose alphabet may have the letter (or `aa`) elsewhere.
    Accents,
    /// They are alike but for `æ` and `ae`, `þ` and `th`, `å` and `aa`, or a no-break space and a space.
    Alike,
}

/// Where a language's alphabet has its accented letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Letters {
    /// With the plain ones, as measured.
    Plain,
    /// Some in places of their own (`ö` after `z`), or not measured: none is ordered.
    Own,
    /// So, and `aa` is one of them: Danish (measured) and Norwegian.
    OwnAa,
}

/// The languages measured whose accented letters Windows has with the plain ones too.
const PLAIN: [&str; 6] = ["en", "nl", "de", "fr", "it", "pt"];

impl Letters {
    /// Those of a language, by its primary subtag (`nl`).
    #[must_use]
    pub fn of(language: &str) -> Letters {
        match language {
            _ if PLAIN.contains(&language) => Letters::Plain,
            "da" | "nb" | "nn" | "no" => Letters::OwnAa,
            _ => Letters::Own,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Mark,
    Digit,
    Letter,
}

/// A character, or a half of one that stands for two letters.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Unit {
    kind: Kind,
    /// Without its accent, small.
    base: char,
    /// What it is beside that: an accented letter, `æ`, a no-break space.
    more: Option<char>,
}

/// The marks measured beside those of ASCII.
const MARKS: &str = "¡¢£¤¥¦§¨©«¬®¯°±´¶·¸»¿×÷–—‘’“”„…•€\t\n";
/// The accented letters measured, after the letter each stands with.
const ACCENTED: [(char, &str); 19] = [
    ('a', "àáâãäåāăą"),
    ('c', "çćĉċč"),
    ('d', "ðďđ"),
    ('e', "èéêëēĕėęě"),
    ('g', "ĝğġģ"),
    ('h', "ĥħ"),
    ('i', "ìíîïĩīĭį"),
    ('j', "ĵ"),
    ('k', "ķ"),
    ('l', "ĺļľł"),
    ('n', "ñńņň"),
    ('o', "òóôõöøōŏő"),
    ('r', "ŕŗř"),
    ('s', "śŝşšș"),
    ('t', "ţťț"),
    ('u', "ùúûüũūŭůűų"),
    ('w', "ŵ"),
    ('y', "ýÿŷ"),
    ('z', "źżž"),
];
/// The marks Windows passes over.
const PASSED: [char; 4] = ['-', '\'', '–', '—'];

/// What a character is compared as: one unit, or two for a letter that stands for two.
fn units(c: char) -> Result<[Option<Unit>; 2], Doubt> {
    let unit = |kind, base, more| Some(Unit { kind, base, more });
    let letter = |base, more| unit(Kind::Letter, base, more);
    if c.is_ascii_alphabetic() {
        return Ok([letter(c.to_ascii_lowercase(), None), None]);
    }
    if c.is_ascii_digit() {
        return Ok([unit(Kind::Digit, c, None), None]);
    }
    if (' '..='~').contains(&c) || MARKS.contains(c) {
        return Ok([unit(Kind::Mark, c, None), None]);
    }
    let small = lower(c);
    Ok(match small {
        '\u{a0}' => [unit(Kind::Mark, ' ', Some(small)), None],
        'ß' => [letter('s', None), letter('s', None)],
        'æ' => [letter('a', Some(small)), letter('e', None)],
        'œ' => [letter('o', Some(small)), letter('e', None)],
        _ => match ACCENTED.iter().find(|(_, accented)| accented.contains(small)) {
            Some((base, _)) => [letter(*base, Some(small)), None],
            None => return Err(Doubt::Character(c)),
        },
    })
}

fn read(text: &str) -> impl Iterator<Item = Result<Unit, Doubt>> + '_ {
    let each = |c| match units(c) {
        Ok(units) => units.map(|unit| unit.map(Ok)),
        Err(doubt) => [Some(Err(doubt)), None],
    };
    text.chars().flat_map(each).flatten()
}

/// How two different units are ordered; `None` where they differ in more than their base only.
fn apart(x: Unit, y: Unit) -> Option<Result<Ordering, Doubt>> {
    if x.base == y.base {
        return None;
    }
    // a space is the lowest mark, but for these
    let above = |unit: Unit| !matches!(unit.base, '\t' | '\n');
    Some(match (x.kind, y.kind) {
        (Kind::Mark, Kind::Mark) if x.base == ' ' && above(y) => Ok(Ordering::Less),
        (Kind::Mark, Kind::Mark) if y.base == ' ' && above(x) => Ok(Ordering::Greater),
        (Kind::Mark, Kind::Mark) => Err(Doubt::Marks),
        (one, other) if one == other => Ok(x.base.cmp(&y.base)),
        (one, other) => Ok(one.cmp(&other)),
    })
}

/// How two texts are ordered, with the marks Windows passes over or (`all` false) without.
fn walk(a: &str, b: &str, letters: Letters, all: bool) -> Result<Ordering, Doubt> {
    let kept = |unit: &Result<Unit, Doubt>| all || !unit.is_ok_and(|unit| PASSED.contains(&unit.base));
    let (mut a, mut b) = (read(a).filter(kept), read(b).filter(kept));
    let (mut less, mut greater, mut alike) = (false, false, false);
    loop {
        let (x, y) = match (a.next().transpose()?, b.next().transpose()?) {
            (Some(x), Some(y)) => (x, y),
            (Some(_), None) => return Ok(Ordering::Greater),
            (None, Some(_)) => return Ok(Ordering::Less),
            (None, None) => break,
        };
        let accented = x.more.is_some() || y.more.is_some();
        if x != y && accented && letters != Letters::Plain && x.kind == Kind::Letter && y.kind == Kind::Letter {
            return Err(Doubt::Accents);
        }
        if let Some(order) = apart(x, y) {
            return order;
        }
        match (x.more, y.more) {
            (one, other) if one == other => {}
            (Some('æ' | 'œ' | '\u{a0}'), None) | (None, Some('æ' | 'œ' | '\u{a0}')) => alike = true,
            (None, Some(_)) => less = true,
            (Some(_), None) => greater = true,
            _ => (less, greater) = (true, true),
        }
    }
    match (less, greater) {
        _ if alike => Err(Doubt::Alike),
        (true, true) => Err(Doubt::Accents),
        (true, false) => Ok(Ordering::Less),
        (false, true) => Ok(Ordering::Greater),
        (false, false) => Ok(Ordering::Equal),
    }
}

/// How two texts are ordered, case aside.
///
/// # Errors
/// [`Doubt`] where Excel was not measured, or Windows is known to answer otherwise.
pub fn order(a: &str, b: &str, letters: Letters) -> Result<Ordering, Doubt> {
    let has_aa = |text: &str| text.as_bytes().windows(2).any(|two| two.eq_ignore_ascii_case(b"aa"));
    if letters == Letters::OwnAa && !a.eq_ignore_ascii_case(b) && (has_aa(a) || has_aa(b)) {
        return Err(Doubt::Accents);
    }
    let passed = |text: &str| text.contains(PASSED);
    if a.is_ascii() && b.is_ascii() && !passed(a) && !passed(b) {
        let small = |b: u8| b.to_ascii_lowercase();
        match a.bytes().map(small).zip(b.bytes().map(small)).find(|(x, y)| x != y) {
            Some((x, y)) if x.is_ascii_alphanumeric() && y.is_ascii_alphanumeric() => return Ok(x.cmp(&y)),
            None if a.len() == b.len() => return Ok(Ordering::Equal),
            _ => {}
        }
    }
    let found = walk(a, b, letters, true)?;
    if (passed(a) || passed(b)) && found.is_ne() && walk(a, b, letters, false) != Ok(found) {
        return Err(Doubt::Hyphen);
    }
    Ok(found)
}

/// Whether two texts are equal, case aside: ASCII, the letters of Latin-1 and Latin
/// Extended-A, dashes, typographic quotes and the euro sign, each measured. Beyond them Excel
/// also takes some characters for others (`²` for 2).
///
/// # Errors
/// [`Doubt`] where Excel was not measured with a character, or [`Doubt::Alike`] holds.
pub fn equal(a: &str, b: &str) -> Result<bool, Doubt> {
    if a.eq_ignore_ascii_case(b) {
        return Ok(true);
    }
    if a.is_ascii() && b.is_ascii() {
        return Ok(false);
    }
    if let (Some(x), Some(y)) = (a.bytes().next(), b.bytes().next()) {
        // apart at once, whatever follows
        if x.is_ascii_alphanumeric() && y.is_ascii_alphanumeric() && !x.eq_ignore_ascii_case(&y) {
            return Ok(false);
        }
    }
    if let Some(c) = a.chars().chain(b.chars()).find(|c| !measured(*c) && *c != '\u{a0}') {
        return Err(Doubt::Character(c));
    }
    if spelt(a, false).eq(spelt(b, false)) {
        return Ok(true);
    }
    let loose = |text: &str| text.contains(['\u{a0}', 'þ', 'Þ', 'å', 'Å']);
    if (loose(a) || loose(b)) && spelt(a, true).eq(spelt(b, true)) {
        return Err(Doubt::Alike);
    }
    Ok(false)
}

/// The small letters of a text, `ß` as `ss`; where `loose` a no-break space as a space, and `þ` as
/// `th` and `å` as `aa` (measured in Danish).
fn spelt(text: &str, loose: bool) -> impl Iterator<Item = char> + '_ {
    text.chars().flat_map(move |c| match lower(c) {
        'ß' => ['s', 's'].into_iter().take(2),
        'å' if loose => ['a', 'a'].into_iter().take(2),
        'þ' if loose => ['t', 'h'].into_iter().take(2),
        '\u{a0}' if loose => [' ', ' '].into_iter().take(1),
        c => [c, c].into_iter().take(1),
    })
}

/// Whether [`equal`] was measured with a character.
fn measured(c: char) -> bool {
    if c.is_ascii() {
        return true;
    }
    // these letters stand for other letters, not all measured
    let apart = matches!(c, '×' | '÷' | 'İ' | 'ı' | 'Ĳ' | 'ĳ' | 'Ŀ' | 'ŀ' | 'ŉ' | 'ſ');
    (('À'..='ž').contains(&c) && !apart) || "–—‘’“”€".contains(c)
}

/// Whether a text holds characters [`equal`] was not measured with.
pub(crate) fn strange(text: &str) -> bool {
    !text.is_ascii() && !text.chars().all(measured)
}

/// The text two that are [`equal`] share.
pub(crate) fn folded(text: &Arc<str>) -> Arc<str> {
    if text.is_ascii() || strange(text) {
        if text.bytes().any(|b| b.is_ascii_uppercase()) {
            text.to_ascii_lowercase().into()
        } else {
            Arc::clone(text)
        }
    } else {
        casefold(text).into()
    }
}

fn lower(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut small = c.to_lowercase();
    match (small.next(), small.next()) {
        (Some(one), None) => one,
        _ => c, // `İ`, small a letter and a mark
    }
}

/// Whether a text is like a pattern, case aside: `*` any characters, `?` one, `~` the next
/// one as it is. `steps` grows by the characters compared: up to one of the pattern's for
/// each of the text's, where the pattern begins again at each. A letter is one character here:
/// `?` takes `ß`, which `ss` does not find.
///
/// # Errors
/// [`Doubt`] where Excel was not measured with a character.
pub fn like(pattern: &str, text: &str, steps: &mut usize) -> Result<bool, Doubt> {
    let any = !pattern.is_empty() && pattern.bytes().all(|b| b == b'*');
    if any || (!pattern.contains('~') && pattern.eq_ignore_ascii_case(text)) {
        return Ok(true);
    }
    let strange = |text: &str| (!text.is_ascii()).then_some(text)?.chars().find(|c| !measured(*c));
    match strange(pattern).or_else(|| strange(text)) {
        Some(c) => Err(Doubt::Character(c)),
        None => Ok(fits(pattern, text, steps)),
    }
}

/// [`like`] for whatever characters, each only itself, case aside.
#[must_use]
pub fn fits(pattern: &str, text: &str, steps: &mut usize) -> bool {
    enum Piece {
        Any,
        One,
        Is(char),
    }
    let mut pieces = Vec::with_capacity(pattern.len());
    let mut chars = pattern.chars();
    while let Some(c) = chars.next() {
        pieces.extend(match c {
            '*' => Some(Piece::Any),
            '?' => Some(Piece::One),
            '~' => chars.next().map(|c| Piece::Is(lower(c))),
            c => Some(Piece::Is(lower(c))),
        });
    }
    let text: Vec<char> = text.chars().map(lower).collect();
    let (mut at, mut next, mut back) = (0, 0, None);
    while let Some(c) = text.get(at) {
        *steps += 1;
        match pieces.get(next) {
            Some(Piece::Any) => {
                back = Some((next, at));
                next += 1;
                continue;
            }
            Some(Piece::One) => {}
            Some(Piece::Is(p)) if p == c => {}
            _ => match &mut back {
                Some((any, from)) => {
                    // the last `*` takes one more
                    *from += 1;
                    (at, next) = (*from, *any + 1);
                    continue;
                }
                None => return false,
            },
        }
        (at, next) = (at + 1, next + 1);
    }
    let left = pieces.get(next..).unwrap_or_default();
    left.iter().all(|p| matches!(p, Piece::Any))
}
