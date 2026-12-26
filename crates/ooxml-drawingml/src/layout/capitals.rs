//! Owns: a text body as drawn where runs are shown in capitals (`cap`): [`drawn`] makes the
//! letters of the text typed, once, before anything is measured, so that wrapping, autofit,
//! table rows, the painter and the checks see the same letters
//! (`powerpoint/observations/text-caps.json`, decision text-caps-2026-12-26). A run in small
//! capitals becomes parts, its lower-case letters apart from the rest
//! ([`RunProperties::small`](crate::drawable::RunProperties::small)): no line may end between
//! them for that, as between any two runs of a word.
//!
//! Each letter typed is one letter drawn, so what a line draws is told as typed by counting
//! ([`TextLayout::typed_lines`](super::TextLayout::typed_lines)).
//!
//! Must not: say which capital a letter has (`ooxml_text::capitals`), or change the body a
//! tool reads: its runs and its text stay as typed.

use super::{LaidLine, LineContent};
use crate::drawable::{Paragraph, TextBody, TextRun};
use crate::text::Capitals;
use ooxml_text::capitals::{capital, is_small, CapitalRules};
use ooxml_text::script::takes_no_space;
use ooxml_text::BrokenWord;
use std::borrow::Cow;

fn shown(run: &TextRun) -> bool {
    run.properties.capitals != Capitals::None && !run.text.is_empty()
}

/// `text` with the letters its runs in capitals are drawn in; itself where it has none.
pub(super) fn drawn(text: &TextBody) -> Cow<'_, TextBody> {
    if !text.paragraphs.iter().flat_map(|p| &p.runs).any(shown) {
        return Cow::Borrowed(text);
    }
    let mut out = text.clone();
    for paragraph in &mut out.paragraphs {
        if paragraph.runs.iter().any(shown) {
            paragraph.runs = paragraph.runs.iter().flat_map(parts).collect();
        }
    }
    Cow::Owned(out)
}

/// `run` as it is drawn: one part, or for small capitals one where the letters' size changes.
fn parts(run: &TextRun) -> Vec<TextRun> {
    if !shown(run) {
        return vec![run.clone()];
    }
    let rules = CapitalRules::of_language(run.properties.lang.as_deref());
    let mut out: Vec<TextRun> = Vec::new();
    for ch in run.text.chars() {
        let small = run.properties.capitals == Capitals::Small && is_small(ch);
        let letter = capital(ch, rules);
        match out.last_mut() {
            // a mark is drawn with its letter
            Some(part) if part.properties.small == small || takes_no_space(ch) => part.text.push(letter),
            _ => {
                let mut part = TextRun {
                    text: letter.into(),
                    properties: run.properties.clone(),
                };
                part.properties.small = small;
                out.push(part);
            }
        }
    }
    out
}

/// The characters typed of paragraph `index`.
fn characters(of: &[Paragraph], index: usize) -> impl Iterator<Item = char> + '_ {
    let runs = of.get(index).map_or(&[][..], |p| &p.runs);
    runs.iter().flat_map(|r| r.text.chars())
}

/// `word`, of paragraph `index` as drawn, told as it is `typed`: as many characters from the
/// same place.
pub(super) fn type_word(typed: &[Paragraph], index: usize, word: &mut BrokenWord) {
    let length = word.word.chars().count();
    word.word = characters(typed, index).skip(word.place).take(length).collect();
}

/// The text typed that each of `lines` draws, white space at its end left out as the layout
/// leaves it out; `typed` and `drawn`: the paragraphs before and after [`drawn`].
pub(super) fn typed_lines<'l>(
    typed: &[Paragraph],
    drawn: &[Paragraph],
    lines: impl Iterator<Item = &'l LaidLine>,
) -> Vec<String> {
    let (mut paragraph, mut at) = (usize::MAX, 0);
    let (mut letters, mut source): (Vec<char>, Vec<char>) = (Vec::new(), Vec::new());
    let line = |line: &LaidLine| {
        let LineContent::Text { segments, .. } = &line.content else {
            return String::new();
        };
        if line.paragraph != paragraph {
            (paragraph, at) = (line.paragraph, 0);
            letters = characters(drawn, paragraph).collect();
            source = characters(typed, paragraph).collect();
        }
        let on_line: Vec<char> = segments.iter().flat_map(|s| s.text.chars()).collect();
        // the white space a line's end drops stands before the next line
        while letters.get(at..).is_some_and(|rest| !rest.starts_with(&on_line)) {
            at += 1;
        }
        let end = at + on_line.len();
        let found = source.get(at..end).map(|t| t.iter().collect());
        at = end;
        found.unwrap_or_else(|| on_line.iter().collect())
    };
    lines.map(line).collect()
}
