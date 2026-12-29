//! Owns: diffs at word boundaries ([`by_words`]): the texts cut into tokens by a
//! [`Tokenizer`], the tokens diffed by [`super::opcodes`] (its work bound included), and white
//! space alone between two changes folded into them; offsets are characters. The one home of
//! this fold: Word's tracked replacements ([`Tokenizer::PyWords`]), the marked-up slide text and a
//! slide's text written over another ([`Tokenizer::ByScript`]) call it. And the words a reader
//! counts ([`whole_words`]).
//!
//! Must not: know what the texts belong to (a run, a paragraph, a shape).

use std::ops::Range;

use super::{folded, opcodes, Opcode};
use crate::pystr::{is_mark, py_space};

/// How a text is cut into tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tokenizer {
    /// docx-agent's `\w+|\s+|[^\w\s]`: a word (letters, numbers, `_`), a stretch of white
    /// space, or one other character. Word's tracked replacements keep it, unchanged.
    PyWords,
    /// As [`Tokenizer::PyWords`], but the scripts written without spaces between words
    /// (Han, Hiragana, Katakana, Thai, Lao, Khmer, Myanmar, Tibetan) one token per character,
    /// its combining marks with it; Hangul, Arabic, Hebrew and the other scripts by words,
    /// combining marks part of their word. Thai, Lao, Khmer and Myanmar have no dictionary
    /// here: a changed word in them is marked character by character.
    ByScript,
}

/// What a character is to a tokenizer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Word,
    Space,
    /// A token of its own: punctuation, a symbol, or a character of a script without spaces
    /// (which takes its combining marks along).
    Single,
}

/// Python's `\w` (`str.isalnum()` or `_`), as near as the standard library tells: letters
/// and numbers.
fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `c` belongs to a script written without spaces between words.
fn unspaced(c: char) -> bool {
    matches!(u32::from(c),
        // Han: radicals, ideographic marks and numbers, the unified and compatibility ideographs
        0x2E80..=0x2FDF | 0x3005..=0x3007 | 0x3021..=0x3029 | 0x3038..=0x303B
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x323AF
        // Hiragana, Katakana (with its extension and the halfwidth forms)
        | 0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9F
        // Thai, Lao, Tibetan, Myanmar (and its extensions), Khmer (and its symbols)
        | 0x0E00..=0x0EFF | 0x0F00..=0x0FFF | 0x1000..=0x109F | 0xA9E0..=0xA9FF
        | 0xAA60..=0xAA7F | 0x1780..=0x17FF | 0x19E0..=0x19FF)
}

/// [`Tokenizer::PyWords`]'s class of `c`.
fn py_class(c: char) -> Class {
    if word_char(c) {
        Class::Word
    } else if py_space(c) {
        Class::Space
    } else {
        Class::Single
    }
}

/// The tokens of `text` by `by`: ranges of character indexes, in order, covering it.
#[must_use]
pub fn tokens(text: &[char], by: Tokenizer) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(&c) = text.get(at) {
        let mut end = at + 1;
        match by {
            Tokenizer::PyWords => {
                let kind = py_class(c);
                if kind != Class::Single {
                    while text.get(end).is_some_and(|x| py_class(*x) == kind) {
                        end += 1;
                    }
                }
            }
            Tokenizer::ByScript => {
                let in_word = |x: char| (word_char(x) || is_mark(x)) && !unspaced(x);
                if unspaced(c) {
                    while text.get(end).is_some_and(|x| is_mark(*x)) {
                        end += 1;
                    }
                } else if in_word(c) {
                    while text.get(end).is_some_and(|x| in_word(*x)) {
                        end += 1;
                    }
                } else if py_space(c) {
                    while text.get(end).is_some_and(|x| py_space(*x)) {
                        end += 1;
                    }
                }
            }
        }
        out.push(at..end);
        at = end;
    }
    out
}

/// `text`'s words as a reader counts them: its stretches without white space (`e-mail`, `0–3` and
/// `Q1/Q2` are one each), and in a script written without spaces each character with its
/// combining marks. Ranges of character indexes, in order.
#[must_use]
pub fn whole_words(text: &[char]) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut goes_on = false;
    for token in tokens(text, Tokenizer::ByScript) {
        let first = text.get(token.start).copied().unwrap_or(' ');
        let joins = !py_space(first) && !unspaced(first);
        match out.last_mut().filter(|_| goes_on && joins) {
            Some(last) => last.end = token.end,
            None if py_space(first) => {}
            None => out.push(token),
        }
        goes_on = joins;
    }
    out
}

/// `text`'s tokens by `by`, as slices.
fn pieces(text: &[char], by: Tokenizer) -> Vec<&[char]> {
    tokens(text, by).into_iter().filter_map(|r| text.get(r)).collect()
}

/// docx-agent's `word_opcodes`: [`super::coarse`] at word boundaries -- whole tokens deleted
/// and inserted, unchanged tokens kept; white space alone between two changed tokens is part
/// of the change. Offsets are characters.
#[must_use]
pub fn by_words(old: &[char], new: &[char], by: Tokenizer) -> Vec<Opcode> {
    let (a, b) = (pieces(old, by), pieces(new, by));
    let offsets = |t: &[&[char]]| {
        let mut at = vec![0];
        for token in t {
            at.push(at.last().copied().unwrap_or(0) + token.len());
        }
        at
    };
    let (at_a, at_b) = (offsets(&a), offsets(&b));
    let raw = opcodes(&a, &b);
    let all_space = |op: &Opcode| {
        a.get(op.i1..op.i2)
            .is_some_and(|t| t.iter().all(|token| token.iter().all(|c| py_space(*c))))
    };
    folded(
        &raw,
        all_space,
        |i| at_a.get(i).copied().unwrap_or(0),
        |j| at_b.get(j).copied().unwrap_or(0),
    )
}

#[cfg(test)]
mod tests {
    use super::super::Tag;
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    fn cut(s: &str, by: Tokenizer) -> Vec<String> {
        let text = chars(s);
        tokens(&text, by)
            .into_iter()
            .map(|r| text.get(r).unwrap_or_default().iter().collect())
            .collect()
    }

    fn changes(old: &str, new: &str, by: Tokenizer) -> Vec<(String, String)> {
        let (a, b) = (chars(old), chars(new));
        by_words(&a, &b, by)
            .into_iter()
            .filter(|o| o.tag == Tag::Change)
            .map(|o| {
                (
                    a.get(o.i1..o.i2).unwrap_or_default().iter().collect(),
                    b.get(o.j1..o.j2).unwrap_or_default().iter().collect(),
                )
            })
            .collect()
    }

    #[test]
    fn latin_and_punctuation_by_both() {
        for by in [Tokenizer::PyWords, Tokenizer::ByScript] {
            assert_eq!(
                cut("Net sales, up 12%!", by),
                ["Net", " ", "sales", ",", " ", "up", " ", "12", "%", "!"]
            );
        }
        assert_eq!(
            changes("Quarterly report", "Half-yearly report", Tokenizer::ByScript),
            [("Quarterly".to_owned(), "Half-yearly".to_owned())]
        );
    }

    #[test]
    fn scripts_without_spaces_go_by_character() {
        assert_eq!(
            cut("売上高は増加", Tokenizer::ByScript),
            ["売", "上", "高", "は", "増", "加"]
        );
        assert_eq!(cut("売上高は増加", Tokenizer::PyWords), ["売上高は増加"]);
        assert_eq!(cut("カタカナ", Tokenizer::ByScript), ["カ", "タ", "カ", "ナ"]);
        // Thai: a consonant with its combining vowel sign and tone mark, no dictionary
        assert_eq!(cut("ที่นี่", Tokenizer::ByScript), ["ที่", "นี่"]);
        // a Han character next to a Latin word ends it
        assert_eq!(cut("Q3売上", Tokenizer::ByScript), ["Q3", "売", "上"]);
        assert_eq!(
            changes("売上高は増加", "売上高は減少", Tokenizer::ByScript),
            [("増加".to_owned(), "減少".to_owned())]
        );
    }

    #[test]
    fn spaced_scripts_go_by_word() {
        assert_eq!(cut("مرحبا بالعالم", Tokenizer::ByScript), ["مرحبا", " ", "بالعالم"]);
        assert_eq!(cut("שָׁלוֹם עולם", Tokenizer::ByScript), ["שָׁלוֹם", " ", "עולם"]);
        assert_eq!(cut("매출 증가", Tokenizer::ByScript), ["매출", " ", "증가"]);
    }

    #[test]
    fn space_between_changes_is_folded() {
        assert_eq!(
            changes("red green blue", "one two blue", Tokenizer::ByScript),
            [("red green".to_owned(), "one two".to_owned())]
        );
    }

    #[test]
    fn a_whole_word_has_no_white_space_in_it() {
        let words = |s: &str| {
            let text = chars(s);
            let cut = whole_words(&text);
            cut.into_iter()
                .map(|r| text.get(r).unwrap_or_default().iter().collect::<String>())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            words(" An e-mail, 0–3 months: Q1/Q2 "),
            ["An", "e-mail,", "0–3", "months:", "Q1/Q2"]
        );
        assert_eq!(words("Q3売上 は"), ["Q3", "売", "上", "は"]);
        assert_eq!(words(" \u{b} "), Vec::<String>::new());
    }

    #[test]
    fn long_unlike_texts_stay_bounded() {
        let a: Vec<char> = "alpha beta ".repeat(40_000).chars().collect();
        let b: Vec<char> = "gamma delta ".repeat(40_000).chars().collect();
        let t = std::time::Instant::now();
        let found = by_words(&a, &b, Tokenizer::ByScript);
        assert!(!found.is_empty());
        assert!(t.elapsed().as_secs() < 20);
    }
}
