//! Owns: which words a line ends inside are told ([`Broken`]) of those the layout broke by
//! character for want of width: one entry a place, however many lines the word is broken over,
//! and how much wider its shape or column must be for the word to stay whole.
//!
//! Must not: find where a line ends (the text engine tells it), or name a shape or a cell.

use ooxml_drawingml::units::px_to_emu;
use ooxml_text::script::breaks_inside_words;
use ooxml_text::BrokenWord;

/// A hundredth of a point, EMU: what `over` is rounded up to, as a reply states it.
const STEP: f64 = 127.0;

/// A word cut in two because no line was wide enough for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broken {
    /// The word, as typed.
    pub word: String,
    /// How much wider, EMU, its shape or column must be for it to stay whole (turned text: how
    /// much taller).
    pub over: i64,
}

/// The words of `found` (each with its paragraph's index) that are told, in their order; `widening`
/// says how much wider the box must be, EMU, for its lines to be that much wider.
pub(super) fn told<'w>(
    found: impl Iterator<Item = (usize, &'w BrokenWord)>,
    widening: impl Fn(f64) -> f64,
) -> Vec<Broken> {
    let mut places: Vec<(usize, &BrokenWord, f64)> = Vec::new();
    for (paragraph, word) in found.filter(|(_, b)| is_mistake(&b.word)) {
        match places
            .iter_mut()
            .find(|(p, b, _)| (*p, b.place) == (paragraph, word.place))
        {
            Some((_, _, over)) => *over = over.max(word.over),
            None => places.push((paragraph, word, word.over)),
        }
    }
    let up = |emu: f64| ((emu / STEP - 1e-5).ceil() * STEP) as i64;
    places
        .into_iter()
        .map(|(_, b, over)| Broken {
            word: b.word.clone(),
            over: up(widening(px_to_emu(over))).max(0),
        })
        .collect()
}

/// Whether `word` broken by character looks like a mistake: not a web or mail address, not marks
/// alone, not in a script PowerPoint breaks inside its words.
fn is_mistake(word: &str) -> bool {
    word.chars().filter(|c| c.is_alphanumeric()).nth(1).is_some()
        && !word.chars().any(breaks_inside_words)
        && !is_address(word)
}

/// Whether `word` is, or holds, a web address (`https://...`, `www....`, `example.com/x`) or a mail
/// address.
fn is_address(word: &str) -> bool {
    let bare = word.trim_start_matches(|c: char| !c.is_alphanumeric());
    let start = bare.get(..4).unwrap_or_default();
    if word.contains("://") || start.eq_ignore_ascii_case("www.") {
        return true;
    }
    // a host name: a dot, then two letters or more (`3.5/4.0` is none)
    let is_host = |text: &str| {
        text.rsplit_once('.').is_some_and(|(name, end)| {
            !name.is_empty() && end.chars().nth(1).is_some() && end.chars().all(char::is_alphabetic)
        })
    };
    let mail = bare
        .split_once('@')
        .is_some_and(|(name, host)| !name.is_empty() && is_host(host.trim_end_matches(|c: char| !c.is_alphanumeric())));
    mail || bare.split_once('/').is_some_and(|(host, _)| is_host(host))
}

/// How much `need` more room along a text's lines takes of its shape's extent, `gained` saying the
/// room that much more extent gives (a preset's text rectangle may be a part of its shape); `need`
/// itself where more extent gives none.
pub(super) fn extent_for(need: f64, gained: impl Fn(f64) -> f64) -> f64 {
    let mut extent = need;
    for _ in 0..32 {
        let got = gained(extent);
        if got <= 0.0 {
            return need;
        }
        if (got - need).abs() < 1e-3 {
            break;
        }
        extent *= need / got;
    }
    extent
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_marks_or_a_script_without_spaces_is_no_mistake() {
        for word in [
            "stakeholder",
            "12,000,000",
            "AI",
            "cross-functional",
            "3.5/4.0",
            "and/or",
            "@handle",
        ] {
            assert!(is_mistake(word), "{word}");
        }
        for word in [
            "https://example.com/x",
            "site](https://example.com/x)",
            "(www.example.com)",
            "example.com/a/b",
            "first.last@example.com,",
            "..........",
            "a______",
            "\u{e2a}\u{e27}\u{e31}\u{e2a}",
            "\u{d55c}\u{ad6d}",
        ] {
            assert!(!is_mistake(word), "{word}");
        }
    }

    #[test]
    fn a_word_is_told_once_a_place_with_the_room_it_needs() {
        let word = |over: f64, place: usize| BrokenWord {
            word: "Revenue".into(),
            over,
            place,
        };
        let found = [
            (0, word(2.0, 0)),
            (0, word(2.0, 0)),
            (0, word(3.0, 4)),
            (1, word(1.0, 0)),
        ];
        let told = told(found.iter().map(|(p, b)| (*p, b)), |need| 2.0 * need);
        let overs: Vec<i64> = told.iter().map(|b| b.over).collect();
        // a pixel is 9525 EMU: twice 2, 3 and 1, up to a hundredth of a point
        assert_eq!(overs, [38_100, 57_150, 19_050]);
    }

    #[test]
    fn a_text_rectangle_a_part_of_its_shape_takes_more_of_the_shape() {
        assert!((extent_for(100.0, |e| 0.5 * e) - 200.0).abs() < 0.01);
        assert!((extent_for(100.0, |_| 0.0) - 100.0).abs() < 0.01);
    }
}
