//! DrawingML's rule set over a made-up measure (every character 10 px, no kerning): words
//! kept whole, spaces past the edge dropped, a word too wide for a line broken by
//! character, kinsoku, line breaks, and the least one line.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_text::{wrap, DrawRun, DrawingMeasure, Faces};

struct Mono;

impl DrawingMeasure for Mono {
    fn width(&self, text: &str, _: f64, _: bool, _: Faces<'_>) -> f64 {
        10.0 * text.chars().count() as f64
    }
    fn kern_between(&self, _: &str, _: &str, _: f64, _: bool, _: Faces<'_>) -> f64 {
        0.0
    }
    fn line_height_ratio(&self, _: Faces<'_>) -> f64 {
        1.2
    }
    fn ascender_ratio(&self, _: Faces<'_>) -> f64 {
        1.0
    }
}

fn lines(texts: &[&str], width: f64) -> Vec<String> {
    let runs: Vec<DrawRun<'_>> = texts
        .iter()
        .map(|text| DrawRun {
            text,
            size: 10.0,
            bold: false,
            faces: Faces::default(),
        })
        .collect();
    wrap(&runs, width, &Mono)
        .into_iter()
        .map(|line| line.into_iter().map(|s| s.text).collect::<Vec<_>>().join("|"))
        .collect()
}

#[test]
fn words_wrap_whole_and_spaces_past_the_edge_go() {
    assert_eq!(lines(&["aaa bbb ccc"], 70.0), ["aaa bbb", "ccc"]);
    assert_eq!(lines(&["aaa bbb"], 30.0), ["aaa", "bbb"]);
}

#[test]
fn a_word_too_wide_alone_breaks_by_character() {
    assert_eq!(lines(&["abcdefg"], 30.0), ["abc", "def", "g"]);
    // Not first on its line: carried whole and left to overflow.
    assert_eq!(lines(&["ab cdefgh"], 30.0), ["ab", "cdefgh"]);
}

#[test]
fn kinsoku_keeps_closing_marks_off_a_line_start() {
    // 。 may not start a line: the character before it goes down with it.
    assert_eq!(lines(&["日本語。"], 30.0), ["日本", "語。"]);
    // 「 may not end a line.
    assert_eq!(lines(&["日本「語"], 30.0), ["日本", "「語"]);
}

#[test]
fn breaks_and_empty_text() {
    assert_eq!(lines(&["ab\ncd"], 100.0), ["ab", "cd"]);
    assert_eq!(lines(&["ab\n"], 100.0), ["ab"]);
    assert_eq!(lines(&["\n"], 100.0), [""]);
    assert_eq!(lines(&[""], 100.0), [""]);
    assert_eq!(lines(&["ab", "cd ef"], 50.0), ["ab|cd", "ef"]);
}
