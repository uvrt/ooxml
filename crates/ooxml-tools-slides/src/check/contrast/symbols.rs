//! Owns: which runs of a text are symbols and no words ([`reads`]), as contrast weighs them: a
//! coloured square, a check mark, an arrow is a graphic, held to WCAG 1.4.11's 3:1 and not to a
//! text's ratio ([`crate::minimum::MinContrast::graphic`]); how an entry names them ([`Symbol`]);
//! the words an entry quotes ([`words_of`], [`beside`]); and a slide's alike ones as one entry
//! ([`grouped`]).
//!
//! - A symbol is a private-use character, a character of a symbol face, typed or inserted, or an
//!   arrow, a geometric shape, a dingbat or a bullet of Unicode's. One that stands for a letter
//!   or a digit (Symbol's `a` is α, ①) is text, and so is one written in the run of a word.
//! - An emoji is drawn in its own colours, not in the text's: it is not weighed.
//!
//! Must not: weigh a run, or decide what a symbol face's code shows (`ooxml_fonts::symbols`).

use super::Contrast;
use crate::minimum::MinContrast;
use crate::read::compact::Drawn;
use crate::text::symbol::alias_of;
use ooxml_base::pyfmt::fixed6_trimmed;
use ooxml_fonts::fallback::{fallback_cluster, FallbackScript};
use ooxml_fonts::symbols::{symbol_face, to_unicode};
use ooxml_text::script::{clusters, is_private_use};
use serde_json::{Map, Value};

/// The different symbols of one run an entry names.
const NAMED: usize = 4;

/// What a run is to its reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reads {
    /// Text: any of it is a letter, a digit or a sign.
    Words,
    /// Symbols and nothing else: a graphic.
    Symbols,
    /// Emoji and nothing else.
    Emoji,
}

/// The symbols a run shows, as an entry names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Symbol {
    /// A symbol face and its codes, as the writing tools take one (`Wingdings F06E`), or the
    /// characters themselves (`✓`).
    pub name: String,
    /// What the face shows for its codes, in Unicode; empty where the name says it.
    pub shows: String,
}

impl Symbol {
    /// Of `run`, whose text is symbols.
    fn of(run: &Drawn<'_>) -> Symbol {
        let (mut face, mut codes, mut plain, mut shows) = (None, Vec::new(), String::new(), String::new());
        let mut seen: Vec<&str> = Vec::new();
        for cluster in clusters(run.text).filter(|c| !c.trim().is_empty()) {
            if seen.contains(&cluster) || seen.len() == NAMED {
                continue;
            }
            seen.push(cluster);
            let Some(ch) = cluster.chars().next() else { continue };
            let drawn = coded(run, ch);
            if drawn.is_none() && !is_private_use(ch) {
                plain.push_str(cluster);
                continue;
            }
            face = face.or(drawn);
            codes.push(format!("{:04X}", u32::from(alias_of(ch).unwrap_or(ch))));
            if let Some(shown) = drawn.and_then(|f| to_unicode(symbol_face(f)?, ch)) {
                shows.push_str(&shown);
            }
        }
        let codes = codes.join(" ");
        let coded = match face {
            _ if codes.is_empty() => String::new(),
            Some(face) => format!("{face} {codes}"),
            None => format!("U+{codes}"),
        };
        let name = [coded, plain].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>();
        Symbol {
            name: name.join(" "),
            shows,
        }
    }

    /// Its names in an entry.
    pub fn tell(&self, out: &mut Map<String, Value>) {
        out.insert("symbol".into(), Value::from(self.name.as_str()));
        if !self.shows.is_empty() {
            out.insert("as".into(), Value::from(self.shows.as_str()));
        }
    }
}

/// The face `ch` of `run` is a code of: a private-use character its symbol face's, else its Latin
/// face's; a plain one its Latin face's where that is a symbol face, whatever `a:sym` says
/// (`powerpoint/observations/symbol-font.json`, `latin-w1-sym-w2-ascii`). `None`: of none.
fn coded<'e>(run: &Drawn<'e>, ch: char) -> Option<&'e str> {
    if is_private_use(ch) {
        return run.symbol.or(run.latin);
    }
    let latin = run.latin.filter(|f| symbol_face(f).is_some())?;
    alias_of(ch).map(|_| latin)
}

/// Whether Unicode's `ch` is a drawing and no sign of a text's: an arrow, a technical or geometric
/// symbol, a dingbat, a bullet; not a circled digit or letter, a mathematical sign or a bracket.
fn is_graphic(ch: char) -> bool {
    let drawn = matches!(u32::from(ch),
        0x2022 | 0x2023 | 0x2043 | 0x2190..=0x21FF | 0x2300..=0x2307 | 0x230C..=0x2328 | 0x232B..=0x23FF
        | 0x2500..=0x2767 | 0x2776..=0x27BF | 0x27F0..=0x297F | 0x2B00..=0x2BFF);
    drawn && !ch.is_alphanumeric()
}

/// Whether the code `ch` of the face `face` is a symbol: not where the face shows a letter or a
/// digit for it, nor where Symbol, a face of Greek and mathematics, shows a sign.
fn is_symbol_code(face: &str, ch: char) -> bool {
    let Some(known) = symbol_face(face) else {
        return true;
    };
    match to_unicode(known, ch) {
        None => true,
        Some(shown) if known == "symbol" => shown.chars().all(is_graphic),
        Some(shown) => !shown.chars().any(char::is_alphanumeric),
    }
}

/// What `run` is to its reader; [`Reads::Words`] for one that shows nothing.
pub(super) fn reads(run: &Drawn<'_>) -> Reads {
    let (mut symbols, mut emoji) = (false, false);
    for cluster in clusters(run.text).filter(|c| !c.trim().is_empty()) {
        let Some(ch) = cluster.chars().next() else { continue };
        if let Some(face) = coded(run, ch) {
            if !is_symbol_code(face, ch) {
                return Reads::Words;
            }
            symbols = true;
        } else if matches!(
            fallback_cluster(cluster),
            Some(FallbackScript::Emoji | FallbackScript::EmojiSequence | FallbackScript::EmojiFlag)
        ) {
            emoji = true;
        } else if is_graphic(ch) || is_private_use(ch) {
            symbols = true;
        } else {
            return Reads::Words;
        }
    }
    match (symbols, emoji) {
        (true, _) => Reads::Symbols,
        (false, true) => Reads::Emoji,
        (false, false) => Reads::Words,
    }
}

/// The words of those of `runs` that `wanted` takes: a space between two of them kept, a
/// paragraph's end a new line, and `…` where runs it does not take stand between them.
pub(super) fn words_of(runs: &[Drawn<'_>], wanted: impl Fn(&Drawn<'_>) -> bool) -> String {
    let (mut out, mut blank) = (String::new(), String::new());
    let (mut last, mut apart) = (None, false);
    for run in runs {
        if run.weight == 0 {
            blank.push_str(run.text);
            continue;
        }
        let between = std::mem::take(&mut blank);
        if !wanted(run) {
            apart = true;
            continue;
        }
        match last {
            None => {}
            Some(_) if apart => out.push_str(" … "),
            Some(paragraph) if paragraph != run.paragraph => out.push('\n'),
            Some(_) => out.push_str(&between),
        }
        out.push_str(run.text);
        (last, apart) = (Some(run.paragraph), false);
    }
    out
}

/// Whether `run` shows words.
pub(super) fn is_words(run: &Drawn<'_>) -> bool {
    run.weight > 0 && reads(run) == Reads::Words
}

/// The words beside the symbol `runs[at]`: those after it in its paragraph up to the next symbol,
/// else all its shape's or cell's; none where it stands alone.
fn beside(runs: &[Drawn<'_>], at: usize) -> String {
    let own = runs.get(at).map(|r| r.paragraph);
    let after = runs.get(at + 1..).unwrap_or_default();
    let count = after
        .iter()
        .take_while(|r| Some(r.paragraph) == own && (r.weight == 0 || is_words(r)))
        .count();
    let after = words_of(after.get(..count).unwrap_or_default(), is_words);
    let words = if after.is_empty() {
        words_of(runs, is_words)
    } else {
        after
    };
    words.trim().to_owned()
}

/// The symbols of one shape or cell drawn in low contrast, as they are found.
#[derive(Default)]
pub(super) struct Marks(Vec<Contrast>);

impl Marks {
    /// `runs[at]`, symbols, found as `low`: one entry for alike ones, and one for all that are
    /// not measured.
    pub fn add(&mut self, runs: &[Drawn<'_>], at: usize, low: Contrast) {
        let Some(run) = runs.get(at) else { return };
        let mark = Contrast {
            text: beside(runs, at),
            symbol: Some(Symbol::of(run)),
            large: false,
            count: 1,
            ..low
        };
        let alike = |m: &&mut Contrast| {
            m.ratio.is_none() && mark.ratio.is_none()
                || (m.symbol == mark.symbol && m.colour == mark.colour && m.behind == mark.behind)
        };
        match self.0.iter_mut().find(alike) {
            Some(first) => first.count += 1,
            None => self.0.push(mark),
        }
    }

    /// The entries of the shape or cell: its `words`, then its symbols; those not measured only
    /// where its words are not told.
    pub fn with(self, words: Option<Contrast>) -> Vec<Contrast> {
        let told = words.is_some();
        let marks = self.0.into_iter().filter(|m| m.ratio.is_some() || !told);
        words.into_iter().chain(marks).collect()
    }
}

/// Whether `other` is the same symbol as `one`, in the same colour on the same ground, both beside
/// words or both alone; on one slide, or on any where the call that is told of was `wide`.
pub(crate) fn alike(one: &Contrast, other: &Contrast, wide: bool) -> bool {
    let slide = |c: &Contrast| c.shape.split('.').next().unwrap_or_default().to_owned();
    one.symbol.is_some()
        && one.symbol == other.symbol
        && one.scope.is_none()
        && other.scope.is_none()
        && one.text.is_empty() == other.text.is_empty()
        && (&one.colour, &one.behind, one.ratio) == (&other.colour, &other.behind, other.ratio)
        && (one.ratio.is_some() || one.over == other.over)
        && (wide || slide(one) == slide(other))
}

/// A slide's texts `found` with its alike symbols as one entry each, the first, which counts the
/// others.
pub(super) fn grouped(found: Vec<Contrast>) -> Vec<Contrast> {
    let mut out: Vec<Contrast> = Vec::with_capacity(found.len());
    for contrast in found {
        match out.iter_mut().find(|first| alike(first, &contrast, false)) {
            Some(first) => first.count += contrast.count,
            None => out.push(contrast),
        }
    }
    out
}

/// What a note says of the symbols among the `listed` entries; nothing where there is none.
pub(crate) fn note<'c>(listed: impl IntoIterator<Item = &'c Contrast>, minimum: MinContrast) -> String {
    let (mut any, mut worded) = (false, false);
    for contrast in listed.into_iter().filter(|c| c.symbol.is_some()) {
        any = true;
        worded |= !contrast.text.is_empty();
    }
    if !any {
        return String::new();
    }
    format!(
        "; symbol (as: what it shows): a graphic, no text, held to {}:1; more: alike ones{}",
        fixed6_trimmed(minimum.graphic()),
        if worded {
            "; one beside words may stay where they say the same"
        } else {
            ""
        }
    )
}

#[cfg(test)]
mod tests;
