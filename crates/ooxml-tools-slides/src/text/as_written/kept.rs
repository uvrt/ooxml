//! Owns: what a reply says of a text beside its formats: whether it has words, whether they are all of
//! it ([`Said::plain`]), and what it has that its form has no word for ([`Said::kept`]).
//!
//! Must not: read a text (its module does), or write a reply.

use super::{Line, Piece, Said};
use crate::args::Format;
use ooxml_drawingml::text_edit::EQUATION;

/// So many places of one property are named each; the rest are counted.
const NAMED: usize = 4;
/// So many characters of the words that have it.
const WORDS: usize = 30;

impl Piece {
    /// Whether anything of it shows.
    fn shows(&self) -> bool {
        !self.text.trim().is_empty()
    }
}

impl Said {
    /// Whether it holds an equation, which is no text.
    pub(crate) fn has_equation(&self) -> bool {
        self.lines
            .iter()
            .flat_map(|line| &line.kept)
            .any(|kept| kept == EQUATION)
    }

    /// Whether it has words or symbols.
    pub(crate) fn shows(&self) -> bool {
        self.lines.iter().flat_map(|line| &line.pieces).any(Piece::shows)
    }

    /// Its text where nothing of it states a format, so that the text alone says all of it.
    pub(crate) fn plain(&self) -> Option<String> {
        let none = Format::default();
        let bare = |line: &Line| line.format == none && line.pieces.iter().all(|piece| piece.format == none);
        let text = |line: &Line| line.pieces.iter().map(|piece| piece.text.as_str()).collect::<String>();
        let all = self.lines.iter().all(bare);
        all.then(|| self.lines.iter().map(text).collect::<Vec<_>>().join("\n"))
    }

    /// What it has that its form has no word for: once where all its text has it, else with the
    /// words or the paragraph (`p1`, from 0) that do.
    pub(crate) fn kept(&self) -> Vec<String> {
        let shown = |line: &Line| line.pieces.iter().any(Piece::shows);
        let lines = self.lines.iter().enumerate().filter(|(_, line)| shown(line));
        let paragraphs: Vec<(String, &[String])> = lines.map(|(n, l)| (format!("p{n}"), &l.kept[..])).collect();
        let pieces = self.lines.iter().flat_map(|line| &line.pieces).filter(|p| p.shows());
        let words: Vec<(String, &[String])> = pieces.map(|p| (quoted(&p.text), &p.kept[..])).collect();
        let mut out = named(&words);
        out.extend(named(&paragraphs));
        out
    }
}

/// Each property the `places` have, said once where all have it.
fn named(places: &[(String, &[String])]) -> Vec<String> {
    let mut properties: Vec<&String> = Vec::new();
    for property in places.iter().flat_map(|(_, kept)| *kept) {
        if !properties.contains(&property) {
            properties.push(property);
        }
    }
    let mut out = Vec::new();
    for property in properties {
        let having: Vec<&String> = places
            .iter()
            .filter(|(_, k)| k.contains(property))
            .map(|(p, _)| p)
            .collect();
        if having.len() == places.len() {
            out.push(property.clone());
            continue;
        }
        out.extend(having.iter().take(NAMED).map(|place| format!("{place} {property}")));
        if having.len() > NAMED {
            out.push(format!("{} more {property}", having.len() - NAMED));
        }
    }
    out
}

fn quoted(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= WORDS {
        return format!("'{text}'");
    }
    format!("'{}...'", text.chars().take(WORDS).collect::<String>().trim_end())
}
