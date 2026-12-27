//! Owns: how a query's and an asset's words are read: the words a text has ([`words`]), a
//! query's words for what a picture shows and those for the kind of file wanted ([`Terms`]:
//! `growth chart` and `icon outline`), and the style an asset is marked with ([`mark`],
//! [`folder_mark`]: `line`, `solid`...).
//!
//! Must not: hold a catalogue's assets or rank them.

use ooxml_base::pystr::casefold;

/// `text`'s words, case folded: runs of letters and digits, any script (Python's
/// `[^\W_]+`); what queries and keywords are compared as.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(casefold)
        .collect()
}

/// Words that say what kind of file is wanted, not what it shows: an asset without one still
/// matches the query, an asset with one ranks higher.
const KINDS: &[&str] = &[
    "icon",
    "icons",
    "glyph",
    "glyphs",
    "symbol",
    "symbols",
    "pictogram",
    "pictograms",
    "picture",
    "pictures",
    "image",
    "images",
    "logo",
    "logos",
    "line",
    "outline",
    "outlined",
    "solid",
    "filled",
];

/// The styles, each with the words that mark it.
const STYLES: &[(&str, &[&str])] = &[
    (
        "line",
        &["line", "lines", "outline", "outlined", "outlines", "linear", "stroke"],
    ),
    ("solid", &["solid", "filled", "fill", "glyph", "glyphs"]),
    ("duotone", &["duotone", "twotone"]),
    ("flat", &["flat"]),
];

/// The style `word` marks.
pub(super) fn style_of(word: &str) -> Option<&'static str> {
    STYLES
        .iter()
        .find(|(_, marks)| marks.contains(&word))
        .map(|(style, _)| *style)
}

/// The style a text of style words alone names (`line`, `outline icons`): the first of them.
fn whole_mark(text: &str) -> Option<&'static str> {
    let parts = words(text);
    let known = |word: &String| style_of(word).is_some() || KINDS.contains(&word.as_str());
    parts
        .iter()
        .all(known)
        .then(|| parts.iter().find_map(|word| style_of(word)))
        .flatten()
}

/// The style the folders of `file` name (`icons/line/target.svg`), the nearest folder first.
pub(super) fn folder_mark(file: &str) -> Option<&'static str> {
    file.split('/').rev().skip(1).find_map(whole_mark)
}

/// The style an asset's own words mark: the last or first part of its id or of its file's name
/// (`target-outline`), or a keyword that is a style word and nothing else. A `line chart` and
/// a `chart-line-up` mark none.
pub(super) fn mark(id: &str, stem: &str, keywords: &[String]) -> Option<&'static str> {
    let ends = |text: &str| {
        let parts = words(text);
        let (first, last) = (parts.first()?, parts.last()?);
        (parts.len() > 1).then(|| style_of(last).or_else(|| style_of(first)))?
    };
    ends(id)
        .or_else(|| ends(stem))
        .or_else(|| keywords.iter().find_map(|keyword| whole_mark(keyword)))
}

/// A query's words, each once.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Terms {
    /// What the picture is to show; where the query says only what kind of file it wants,
    /// those words.
    pub shows: Vec<String>,
    /// What kind of file is wanted besides.
    pub kinds: Vec<String>,
}

impl Terms {
    /// `query`'s.
    pub fn of(query: &str) -> Terms {
        let mut terms = Terms::default();
        for word in words(query) {
            let list = if KINDS.contains(&word.as_str()) {
                &mut terms.kinds
            } else {
                &mut terms.shows
            };
            if !list.contains(&word) {
                list.push(word);
            }
        }
        if terms.shows.is_empty() {
            terms.shows = std::mem::take(&mut terms.kinds);
        }
        terms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_s_words_are_what_it_shows_and_the_kind_of_file() {
        let of = |q: &str| {
            let terms = Terms::of(q);
            (terms.shows.join(" "), terms.kinds.join(" "))
        };
        let said = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(of("Growth chart ICON outline"), said("growth chart", "icon outline"));
        assert_eq!(of("line chart line"), said("chart", "line"));
        assert_eq!(of("logo"), said("logo", ""));
        assert_eq!(of("outline icon"), said("outline icon", ""));
        assert_eq!(of(" ,; "), said("", ""));
    }

    #[test]
    fn a_style_is_marked_by_a_folder_an_end_of_a_name_or_a_whole_keyword() {
        assert_eq!(folder_mark("icons/line/target.svg"), Some("line"));
        assert_eq!(folder_mark("Outline icons/target.svg"), Some("line"));
        assert_eq!(folder_mark("line charts/target.svg"), None);
        assert_eq!(folder_mark("solid.svg"), None, "a file's own name is no folder");
        let none: &[String] = &[];
        assert_eq!(mark("chart-bar-outline", "x", none), Some("line"));
        assert_eq!(mark("x", "line_target", none), Some("line"));
        assert_eq!(
            mark("line-chart-solid", "x", none),
            Some("solid"),
            "the last part first"
        );
        assert_eq!(mark("chart-line-up", "chart-line-up", none), None);
        assert_eq!(mark("line", "line", none), None, "a picture of a line");
        assert_eq!(mark("a", "a", &["line chart".to_owned()]), None);
        assert_eq!(
            mark("a", "a", &["chart".to_owned(), "Filled".to_owned()]),
            Some("solid")
        );
    }
}
