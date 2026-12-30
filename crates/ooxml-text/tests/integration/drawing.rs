//! DrawingML's rule set over a made-up measure (every character 10 px, no kerning): words
//! kept whole, spaces past the edge dropped, a word too wide for a line broken by
//! character, kinsoku, line breaks, and the least one line.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use ooxml_text::script::HangingMarks;
use ooxml_text::{
    at_breaks, wrap, wrap_lines, DrawRun, DrawingMeasure, Faces, LineWidths, Setting, Style, TabStops, WordBreaks,
};

struct Mono;

impl DrawingMeasure for Mono {
    fn width(&self, text: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
        10.0 * text.chars().count() as f64
    }
    fn kern_between(&self, _: &str, _: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
        0.0
    }
    fn line_height_ratio(&self, _: Faces<'_>) -> f64 {
        1.2
    }
    fn ascender_ratio(&self, _: Faces<'_>) -> f64 {
        1.0
    }
}

const PLAIN: Setting<'_> = Setting {
    size: 10.0,
    style: Style::REGULAR,
    faces: Faces {
        latin: None,
        east_asian: None,
        complex: None,
        symbol: None,
    },
    spacing: 0.0,
    advances: ooxml_text::Advances::Fluid,
};

fn lines(texts: &[&str], width: f64) -> Vec<String> {
    joined(wrap(&runs(texts), width, &Mono))
}

fn runs<'a>(texts: &[&'a str]) -> Vec<DrawRun<'a>> {
    texts
        .iter()
        .map(|text| DrawRun {
            text,
            setting: PLAIN,
            hanging: HangingMarks::None,
        })
        .collect()
}

fn wrapped_text(wrapped: ooxml_text::Wrapped) -> Vec<String> {
    joined(wrapped.lines)
}

fn joined(lines: Vec<Vec<ooxml_text::DrawSegment>>) -> Vec<String> {
    lines
        .into_iter()
        .map(|line| line.into_iter().map(|s| s.text).collect::<Vec<_>>().join("|"))
        .collect()
}

fn powerpoint(texts: &[&str], first: f64, rest: f64) -> Vec<String> {
    wrapped_text(wrap_lines(
        &runs(texts),
        LineWidths { first, rest },
        WordBreaks::PowerPoint,
        None,
        &Mono,
    ))
}

/// Stops every 40 px from the line's start, and on the first line one at 25 px first.
struct Grid;

impl TabStops for Grid {
    fn next(&self, x: f64, first: bool) -> Option<f64> {
        if first && x < 25.0 {
            return Some(25.0);
        }
        Some(((x / 40.0).trunc() + 1.0) * 40.0)
    }
}

#[test]
fn a_tab_advances_to_the_next_stop() {
    let wrapped = |text: &str, width: f64, tabs: Option<&dyn TabStops>| {
        wrapped_text(wrap_lines(
            &runs(&[text]),
            LineWidths::all(width),
            WordBreaks::Nowhere,
            tabs,
            &Mono,
        ))
    };
    // "\tab": to 25, then 20 px: 45 fits 50, "\tab\tc" goes to 80 and does not
    assert_eq!(wrapped("\tab c", 50.0, Some(&Grid)), ["\tab", "c"]);
    assert_eq!(wrapped("\tab\tc", 90.0, Some(&Grid)), ["\tab\tc"]);
    // a tab as wide as its glyph (10 px): 0.3.10's
    assert_eq!(wrapped("\tab c", 50.0, None), ["\tab c"]);
}

#[test]
fn powerpoint_ends_a_line_after_a_dash_inside_a_word() {
    // observations/line-breaks.json: after - U+00AD U+2013 U+2014, letters or digits
    assert_eq!(powerpoint(&["aa follow-up"], 100.0, 100.0), ["aa follow-", "up"]);
    assert_eq!(powerpoint(&["1234-1234"], 60.0, 60.0), ["1234-", "1234"]);
    assert_eq!(
        powerpoint(&["ab\u{2014}cd\u{2013}ef"], 40.0, 40.0),
        ["ab\u{2014}", "cd\u{2013}", "ef"]
    );
    // not after U+2010 HYPHEN, nor after a dash that starts the word
    assert_eq!(powerpoint(&["ab\u{2010}cd"], 40.0, 40.0), ["ab\u{2010}c", "d"]);
    assert_eq!(powerpoint(&["x -abc"], 40.0, 40.0), ["x", "-abc"]);
    // 0.3.10's keeps the word whole
    assert_eq!(lines(&["aa follow-up"], 100.0), ["aa", "follow-up"]);
}

/// `powerpoint/observations/text-word-across-runs.json`: the runs of a text say nothing of where
/// its lines end: cut anywhere, it has the lines it has in one run.
#[test]
fn a_word_that_changes_run_stays_whole() {
    assert_eq!(
        powerpoint(&["aa climbers", "house bb"], 130.0, 130.0),
        ["aa", "climbers|house", "bb"]
    );
    // over three runs, and with an empty one between
    assert_eq!(
        powerpoint(&["aa un", "break", "able"], 110.0, 110.0),
        ["aa", "un|break|able"]
    );
    assert_eq!(powerpoint(&["aa climb", "", "ers"], 90.0, 90.0), ["aa", "climb|ers"]);
    // a line's first word
    assert_eq!(powerpoint(&["climb", "ers aa"], 90.0, 90.0), ["climb|ers", "aa"]);
    // the space is the place, in whatever run
    assert_eq!(powerpoint(&["climbers", " ", "aa"], 90.0, 90.0), ["climbers", "aa"]);
    // a line break ends the word
    assert_eq!(powerpoint(&["climbers", "\n", "aa"], 200.0, 200.0), ["climbers", "aa"]);
    // Word's rules are 0.3.10's
    assert_eq!(lines(&["aa climbers", "house bb"], 130.0), ["aa climbers", "house bb"]);
}

#[test]
fn a_word_over_runs_too_wide_for_a_line_breaks_by_character() {
    assert_eq!(
        powerpoint(&["abcd", "efg", " hi"], 30.0, 30.0),
        ["abc", "d|ef", "g", "hi"]
    );
    // on a line of its own, and the text after it goes on where it ends
    assert_eq!(
        powerpoint(&["aa abcd", "efghi", "jk bb"], 60.0, 60.0),
        ["aa", "abcd|ef", "ghi|jk", "bb"]
    );
    assert_eq!(powerpoint(&["a", "b", "c", "d"], 10.0, 10.0), ["a", "b", "c", "d"]);
}

/// `one-after`, `one-dash`: a word of one run too wide for a line goes to a line of its own, and is
/// broken there, as one over runs is; 0.3.10 lets it run past the edge.
#[test]
fn a_word_of_one_run_too_wide_for_a_line_breaks_by_character_after_other_text() {
    assert_eq!(powerpoint(&["ab cdefgh ij"], 40.0, 40.0), ["ab", "cdef", "gh", "ij"]);
    assert_eq!(powerpoint(&["ab cdefg hi"], 40.0, 40.0), ["ab", "cdef", "g hi"]);
    assert_eq!(powerpoint(&["ab cdefg-hij"], 40.0, 40.0), ["ab", "cdef", "g-", "hij"]);
    // a letter wider than the line stays one, and so does an emoji of many characters
    assert_eq!(powerpoint(&["a b"], 5.0, 5.0), ["a", "b"]);
    let family = "👨\u{200D}👩\u{200D}👧";
    assert_eq!(powerpoint(&[&format!("a {family}")], 30.0, 30.0), ["a", family]);
    // a mark that may not start a line takes the letter before it along
    assert_eq!(powerpoint(&["ab cdefghi。"], 60.0, 60.0), ["ab", "cdefgh", "i。"]);
    assert_eq!(lines(&["ab cdefgh ij"], 40.0), ["ab", "cdefgh", "ij"]);
}

#[test]
fn a_dash_at_a_runs_edge_ends_a_line_as_inside_one() {
    for cut in [
        ["aa well-", "known", ""],
        ["aa well", "-known", ""],
        ["aa well", "-", "known"],
    ] {
        let whole = |lines: Vec<String>| lines.into_iter().map(|l| l.replace('|', "")).collect::<Vec<_>>();
        assert_eq!(whole(powerpoint(&cut, 90.0, 90.0)), ["aa well-", "known"], "{cut:?}");
        assert_eq!(whole(powerpoint(&cut, 70.0, 70.0)), ["aa", "well-", "known"], "{cut:?}");
    }
    // not after U+2010, and after a dash alone a line may end
    assert_eq!(
        powerpoint(&["aa ab\u{2010}", "cd"], 60.0, 60.0),
        ["aa", "ab\u{2010}|cd"]
    );
    assert_eq!(powerpoint(&["aa -", "bcd"], 50.0, 50.0), ["aa -", "bcd"]);
}

/// `latin-ja`, `ko`, `ko-latin`, `th`: where a script lets a line end between two letters, it does
/// at a run's edge.
#[test]
fn a_line_ends_between_runs_of_scripts_that_break_inside_words() {
    assert_eq!(powerpoint(&["aa bbb", "日本"], 70.0, 70.0), ["aa bbb|日", "本"]);
    assert_eq!(powerpoint(&["aa bbb", "日本"], 60.0, 60.0), ["aa bbb", "日本"]);
    assert_eq!(powerpoint(&["한국어", "입니다"], 40.0, 40.0), ["한국어", "입니다"]);
    assert_eq!(powerpoint(&["aa Excel", "에서"], 90.0, 90.0), ["aa Excel", "에서"]);
    assert_eq!(powerpoint(&["ไทย", "เป็น"], 50.0, 50.0), ["ไทย", "เป็น"]);
    // kinsoku holds: the word goes down with the mark
    assert_eq!(powerpoint(&["aa bbb", "。", "cc"], 60.0, 60.0), ["aa", "bbb|。|cc"]);
}

/// `hang-ko`, `hang-ko-en`: a mark alone in its run is of the word before it, and hangs by its own
/// run's language.
#[test]
fn a_mark_alone_in_its_run_hangs_as_its_own_language_lets_it() {
    let wrapped = |hanging: HangingMarks| {
        let mut cut = runs(&["ab cdef", ")", " gh"]);
        cut[1].hanging = hanging;
        wrapped_text(wrap_lines(
            &cut,
            LineWidths::all(75.0),
            WordBreaks::PowerPoint,
            None,
            &Mono,
        ))
    };
    assert_eq!(wrapped(HangingMarks::Closing), ["ab cdef|)", "gh"]);
    assert_eq!(wrapped(HangingMarks::None), ["ab", "cdef|)", "gh"]);
}

/// `text-line-count.json`, `no_break`: a space beside a no-break space, on either side and in
/// whatever run, is of the word there, and so is the word after it.
#[test]
fn a_space_beside_a_no_break_space_ends_no_line() {
    for text in ["aa bb\u{a0} cc dd", "aa bb \u{a0}cc dd"] {
        // whole where a line holds it, else on a line of its own and broken by character
        assert_eq!(powerpoint(&[text], 90.0, 90.0).len(), 2, "{text:?}");
        assert_eq!(powerpoint(&[text], 60.0, 60.0)[0], "aa", "{text:?}");
        assert_eq!(
            broken(&[text], 50.0, 50.0),
            [(1, text[3..].trim_end_matches(" dd").to_owned(), 10.0, 3)]
        );
        // Word's rules are 0.3.10's: the space is a place
        assert_eq!(lines(&[text], 60.0)[0].trim_end(), "aa bb");
    }
    let cut = powerpoint(&["bb\u{a0}", " ", "cc dd"], 60.0, 60.0);
    assert_eq!(cut, ["bb\u{a0}| |cc", "dd"]);
    // spaces after the last word are of no width for it, and a narrow no-break space holds nothing
    assert_eq!(powerpoint(&["aa bb\u{a0} "], 60.0, 60.0), ["aa bb"]);
    assert_eq!(powerpoint(&["bb\u{202f} cc"], 40.0, 40.0), ["bb", "cc"]);
    // with no word before them the spaces begin it, and stay on its line
    assert_eq!(powerpoint(&[" \u{a0}abcd"], 40.0, 40.0), [" \u{a0}ab", "cd"]);
    assert_eq!(powerpoint(&["\u{65e5} \u{a0}cc"], 40.0, 40.0), ["\u{65e5}", "\u{a0}cc"]);
}

/// The lines of `texts` in `width` px under PowerPoint's rules, with those with nothing on them.
fn blank(texts: &[&str], width: f64) -> (Vec<String>, Vec<(usize, Vec<usize>)>) {
    let all = LineWidths::all(width);
    let wrapped = wrap_lines(&runs(texts), all, WordBreaks::PowerPoint, None, &Mono);
    (joined(wrapped.lines), wrapped.blank)
}

/// `text-line-count.json`, `breaks`: a line break at the end opens a line, as high as the
/// paragraph's end; every other line with nothing on it is as high as its white space or its break.
#[test]
fn a_line_break_at_the_end_opens_a_line() {
    let of = |texts: &[&str]| blank(texts, 100.0);
    let lines = |lines: &[&str]| lines.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>();
    assert_eq!(of(&["a", "\n"]), (lines(&["a", ""]), vec![(1, vec![])]));
    assert_eq!(of(&["\n"]), (lines(&["", ""]), vec![(0, vec![0]), (1, vec![])]));
    assert_eq!(of(&["a", "\n", "\n"]).1, [(1, vec![2]), (2, vec![])]);
    assert_eq!(of(&["\n", "a"]), (lines(&["", "a"]), vec![(0, vec![0])]));
    assert_eq!(of(&["a", "\n", " "]), (lines(&["a", ""]), vec![(1, vec![2])]));
    assert_eq!(of(&["a", "\n", " ", "\n", "b"]).1, [(1, vec![2])]);
    assert_eq!(of(&["  "]), (lines(&[""]), vec![(0, vec![0])]));
    // which break ends a line with something on it: what stands on the line beside its text
    let breaks = |texts: &[&str]| {
        let all = LineWidths::all(100.0);
        wrap_lines(&runs(texts), all, WordBreaks::PowerPoint, None, &Mono).breaks
    };
    assert_eq!(breaks(&["a", "\n", "\n", "b"]), [(0, 1)]);
    assert_eq!(breaks(&["a ", "\n", "b"]), [(0, 1)]);
    assert_eq!(breaks(&["\n", "a"]), []);
    // spaces past the edge open none
    assert_eq!(blank(&["aaaa   "], 40.0).0, ["aaaa"]);
    // nor do they before a break (windows/bullets.json, `sp plain many break`)
    let past = of(&["aaaa            ", "\n", "b"]);
    assert_eq!(past, (lines(&["aaaa", "b"]), vec![]));
    assert_eq!(of(&["aaaa            ", "\n"]).1, [(1, vec![])]);
    assert_eq!(breaks(&["aaaa            ", "\n", "b"]), [(0, 1)]);
}

/// A break that ends the text says by its run how high the line it opens is; one before more text,
/// white space too, opens none.
#[test]
fn the_break_that_ends_a_text_is_told() {
    let wrapped = |texts: &[&str]| {
        let all = LineWidths::all(100.0);
        wrap_lines(&runs(texts), all, WordBreaks::PowerPoint, None, &Mono).opened
    };
    for texts in [&["a", "\n"][..], &["\n"], &["a", "\n", "\n"], &["a\n"]] {
        assert_eq!(wrapped(texts), Some(texts.len() - 1), "{texts:?}");
        assert_eq!(
            at_breaks(texts.iter().copied()).opened,
            Some(texts.len() - 1),
            "{texts:?}"
        );
    }
    for texts in [&["a"][..], &["a", "\n", "b"], &["a", "\n", " "]] {
        assert_eq!(wrapped(texts), None, "{texts:?}");
        assert_eq!(at_breaks(texts.iter().copied()).opened, None, "{texts:?}");
    }
}

/// `windows/breaks.json`, `unwrapped`: a line a break, however long, with all its white space.
#[test]
fn a_text_that_does_not_wrap_ends_its_lines_at_its_breaks_alone() {
    let split = at_breaks(["one long line ", "of two runs  \n", "\n b", "", "\n"]);
    let lines: Vec<Vec<(usize, &str)>> = split
        .lines
        .iter()
        .map(|line| line.iter().map(|s| (s.run, s.text.as_str())).collect())
        .collect();
    let first = vec![(0, "one long line "), (1, "of two runs  ")];
    assert_eq!(lines, [first, vec![], vec![(2, " b")], vec![]]);
    assert_eq!(split.breaks, [(0, 1), (2, 4)]);
    assert_eq!(split.blank, [(1, vec![2]), (3, vec![])]);
    assert_eq!(at_breaks([""]).lines, [vec![]]);
}

/// `no-room.json`, `soft_hyphen`: a line ends after a soft hyphen only where the hyphen drawn
/// there fits.
#[test]
fn a_line_ends_after_a_soft_hyphen_where_its_hyphen_fits() {
    /// [`Mono`], a soft hyphen taking no room.
    struct Soft;
    impl DrawingMeasure for Soft {
        fn width(&self, text: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
            10.0 * text.chars().filter(|c| *c != '\u{ad}').count() as f64
        }
        fn kern_between(&self, _: &str, _: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
            0.0
        }
        fn line_height_ratio(&self, _: Faces<'_>) -> f64 {
            1.2
        }
        fn ascender_ratio(&self, _: Faces<'_>) -> f64 {
            1.0
        }
    }
    let of = |text: &str, width: f64, breaks: WordBreaks| {
        let wrapped = wrap_lines(&runs(&[text]), LineWidths::all(width), breaks, None, &Soft);
        (joined(wrapped.lines), wrapped.hyphens)
    };
    let slide = |text: &str, width: f64| of(text, width, WordBreaks::PowerPoint);
    let lines = |lines: &[&str]| lines.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>();
    let text = "aa inter\u{ad}nat";
    // "aa inter" takes 80 px, its hyphen 10 more
    assert_eq!(slide(text, 90.0), (lines(&["aa inter\u{ad}", "nat"]), vec![0]));
    assert_eq!(slide(text, 80.0), (lines(&["aa", "inter\u{ad}nat"]), vec![]));
    assert_eq!(slide(text, 110.0), (lines(&["aa inter\u{ad}nat"]), vec![]));
    // carried to a line that does not hold it whole, it ends there
    assert_eq!(slide(text, 70.0), (lines(&["aa", "inter\u{ad}", "nat"]), vec![1]));
    assert_eq!(
        slide("a bb\u{ad}cccc", 40.0),
        (lines(&["a", "bb\u{ad}", "cccc"]), vec![1])
    );
    // the last one that fits
    let many = "ab\u{ad}cd\u{ad}ef";
    assert_eq!(slide(many, 50.0), (lines(&["ab\u{ad}cd\u{ad}", "ef"]), vec![0]));
    assert_eq!(slide(many, 40.0), (lines(&["ab\u{ad}", "cd\u{ad}ef"]), vec![0]));
    // at the text's end none is drawn; under Word's rules none is told
    assert_eq!(slide("ab\u{ad}", 40.0).1, []);
    assert_eq!(of(text, 80.0, WordBreaks::Nowhere).1, []);
}

#[test]
fn a_first_line_fills_its_own_width() {
    assert_eq!(powerpoint(&["aaa bbb ccc ddd"], 70.0, 30.0), ["aaa bbb", "ccc", "ddd"]);
    assert_eq!(powerpoint(&["aaa bbb ccc ddd"], 30.0, 70.0), ["aaa", "bbb ccc", "ddd"]);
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

/// `powerpoint/observations/hanging-punct.json`: a box as wide as the text up to its closing
/// mark and half the mark keeps the mark on the line in a Korean or Chinese run (it hangs past
/// the edge), not in an English one; Japanese hangs commas and full stops but not `)`.
#[test]
fn a_closing_mark_hangs_past_the_edge_as_the_runs_language_lets_it() {
    let wrapped = |text: &str, width: f64, hanging: HangingMarks| {
        let run = [DrawRun {
            text,
            setting: PLAIN,
            hanging,
        }];
        joined(wrap(&run, width, &Mono))
    };
    assert_eq!(wrapped("ab cdef) gh", 75.0, HangingMarks::Closing), ["ab cdef)", "gh"]);
    assert_eq!(wrapped("ab cdef) gh", 75.0, HangingMarks::None), ["ab", "cdef)", "gh"]);
    assert_eq!(
        wrapped("ab cdef) gh", 75.0, HangingMarks::Japanese),
        ["ab", "cdef)", "gh"]
    );
    assert_eq!(
        wrapped("漢字漢字漢字。漢", 65.0, HangingMarks::Japanese),
        ["漢字漢字漢字。", "漢"]
    );
    assert_eq!(
        wrapped("漢字漢字漢字。漢", 65.0, HangingMarks::None),
        ["漢字漢字漢", "字。漢"]
    );
}

/// `powerpoint/observations/hanging-punct.json`: the mark's run's `lang` decides, else its
/// `altLang` (smart-mailbox's `)` runs are `en-US` with `altLang="ko-KR"`, and hang).
#[test]
fn a_runs_alternative_language_decides_where_its_own_is_not_east_asian() {
    assert_eq!(
        HangingMarks::of_language(Some("en-US"), Some("ko-KR")),
        HangingMarks::Closing
    );
    assert_eq!(
        HangingMarks::of_language(Some("en-US"), Some("ja-JP")),
        HangingMarks::Japanese
    );
    assert_eq!(
        HangingMarks::of_language(Some("zh-TW"), Some("en-US")),
        HangingMarks::Closing
    );
    assert_eq!(
        HangingMarks::of_language(Some("ja-JP"), Some("ko-KR")),
        HangingMarks::Japanese
    );
    assert_eq!(HangingMarks::of_language(Some("en-US"), None), HangingMarks::None);
    assert!(HangingMarks::Japanese.hangs('。') && !HangingMarks::Japanese.hangs('」'));
    assert!(HangingMarks::Closing.hangs('」') && !HangingMarks::Closing.hangs('「'));
}

/// An emoji sequence is one cluster (`powerpoint/observations/windows/emoji-probe.json`
/// measures each as one advance); every other character its own.
#[test]
fn an_emoji_sequence_is_one_cluster() {
    let clusters = |text| ooxml_text::script::clusters(text).collect::<Vec<_>>();
    assert_eq!(clusters("a😀b"), ["a", "😀", "b"]);
    assert_eq!(clusters("❤\u{FE0F}x"), ["❤\u{FE0F}", "x"]);
    assert_eq!(clusters("👍\u{1F3FD}"), ["👍\u{1F3FD}"]);
    assert_eq!(clusters("👨\u{200D}👩\u{200D}👧!"), ["👨\u{200D}👩\u{200D}👧", "!"]);
    assert_eq!(clusters("🇳🇱🇧"), ["🇳🇱", "🇧"]);
    assert_eq!(clusters("1\u{FE0F}\u{20E3}2"), ["1\u{FE0F}\u{20E3}", "2"]);
    assert_eq!(clusters("ab\u{200D}c"), ["a", "b", "\u{200D}", "c"]);
    assert_eq!(clusters("☀"), ["☀"]);
}

/// Each word `texts` breaks in lines of `first`, then `rest` px, with the line it ends, how much too
/// wide it is and its place.
fn broken(texts: &[&str], first: f64, rest: f64) -> Vec<(usize, String, f64, usize)> {
    let widths = LineWidths { first, rest };
    let wrapped = wrap_lines(&runs(texts), widths, WordBreaks::PowerPoint, None, &Mono);
    let told = wrapped.broken.into_iter();
    told.map(|(line, b)| (line, b.word, b.over, b.place)).collect()
}

#[test]
fn a_word_broken_by_character_is_told_whole_at_each_line_it_ends() {
    let one = |line: usize, word: &str, over: f64, place: usize| (line, word.to_owned(), over, place);
    // first on its line, after other text, and over three lines
    assert_eq!(broken(&["abcdef gh"], 40.0, 40.0), [one(0, "abcdef", 20.0, 0)]);
    assert_eq!(broken(&["gh abcdef"], 40.0, 40.0), [one(1, "abcdef", 20.0, 3)]);
    let three = [one(0, "abcdefghij", 60.0, 0), one(1, "abcdefghij", 60.0, 0)];
    assert_eq!(broken(&["abcdefghij"], 40.0, 40.0), three);
    // over two runs, broken in its first or in its second piece, or between them
    assert_eq!(broken(&["x abcde", "f"], 40.0, 40.0), [one(1, "abcdef", 20.0, 2)]);
    assert_eq!(broken(&["x ab", "cdef"], 40.0, 40.0), [one(1, "abcdef", 20.0, 2)]);
    assert_eq!(broken(&["x abcd", "ef"], 40.0, 40.0), [one(1, "abcdef", 20.0, 2)]);
    // a line break before it is a character
    assert_eq!(broken(&["x\nabcdef"], 40.0, 40.0), [one(1, "abcdef", 20.0, 2)]);
    // the line it starts on, the first being narrower
    assert_eq!(broken(&["abcdef"], 30.0, 50.0), [one(0, "abcdef", 30.0, 0)]);
    // the same word twice: two places
    let twice = [one(0, "abcde", 10.0, 0), one(2, "abcde", 10.0, 6)];
    assert_eq!(broken(&["abcde abcde"], 40.0, 40.0), twice);
}

#[test]
fn a_line_that_may_end_where_it_does_breaks_no_word() {
    for texts in [
        &["ab cd"][..],
        &["abc-def"],
        &["abc", "-", "def"],
        &["\u{4e00}\u{4e01}\u{4e02}\u{4e03}\u{4e04}"],
        &["ab\ncd"],
        &["a"],
    ] {
        assert_eq!(broken(texts, 40.0, 40.0), [], "{texts:?}");
    }
    assert_eq!(broken(&["w"], 5.0, 5.0), []);
    // the part after the dash is too wide: the word is named whole, the part measured
    assert_eq!(
        broken(&["ab-cdefgh"], 40.0, 40.0),
        [(1, "ab-cdefgh".to_owned(), 20.0, 0)]
    );
}
