//! Owns: [`WordIndex`], the words of a catalogue's assets prepared once for every search: each
//! distinct word with the assets that have it, the assets' order at equal scores, and the
//! styles they tell; how a query's words are scored against them (the folder catalogue's
//! rules, [`super::folder`]), the whole and partial matches of a search tool's queries
//! ([`WordIndex::find`]), and the catalogue's words nearest a query that finds nothing.
//!
//! Must not: read an index file or an asset's bytes.

use super::terms::{folder_mark, mark, style_of, words, Terms};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use ooxml_tools::assets::{Answer, Asset, Found, Match, Wanted};
use ooxml_tools::close_matches;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// The most words an empty answer names.
const NEAREST: usize = 8;
/// How near a misspelt word is to the one meant (Python's `difflib` ratio).
const NEAR: f64 = 0.6;
/// The share of the assets whose own words must tell a style before they are taken to tell
/// styles at all, and the share a style must have to be one of them (one in 5, one in 20): a
/// few pictures of lines are no `line` style.
const TELLING: usize = 5;
const TOLD: usize = 20;

/// The styles a catalogue's assets are in.
#[derive(Debug, Clone, Default)]
struct Styles {
    /// Each asset's style.
    of: Vec<Option<&'static str>>,
    /// Each style and how many assets have it, by name.
    told: BTreeMap<&'static str, usize>,
}

impl Styles {
    /// The styles `assets` (each with its file) tell: by their folders where any folder names a
    /// style, else by their own words where enough of them do.
    fn of(assets: &[(Asset, String)]) -> Styles {
        let mut of: Vec<Option<&'static str>> = assets.iter().map(|(_, file)| folder_mark(file)).collect();
        let by_folder = of.iter().any(Option::is_some);
        if !by_folder {
            of = assets
                .iter()
                .map(|(asset, file)| {
                    let stem = Path::new(file).file_stem().map(|s| s.to_string_lossy());
                    mark(&asset.id, stem.as_deref().unwrap_or_default(), &asset.keywords)
                })
                .collect();
        }
        let mut told: BTreeMap<&'static str, usize> = BTreeMap::new();
        for style in of.iter().flatten() {
            *told.entry(style).or_default() += 1;
        }
        if !by_folder {
            let marked: usize = told.values().sum();
            let enough = marked > 1 && marked * TELLING >= assets.len();
            told.retain(|_, count| enough && *count * TOLD >= assets.len());
            for style in &mut of {
                *style = style.filter(|s| told.contains_key(s));
            }
        }
        Styles { of, told }
    }

    /// Whether the asset at `at` is in `style`.
    fn is(&self, at: usize, style: &str) -> bool {
        self.of.get(at).copied().flatten() == Some(style)
    }

    /// The style `asked` names, or why it is not looked at, with the styles there are.
    fn asked(&self, asked: &str) -> Result<&'static str, String> {
        let known = words(asked).iter().find_map(|word| style_of(word));
        if let Some(style) = known.filter(|style| self.told.contains_key(style)) {
            return Ok(style);
        }
        let asked = repr_str(asked);
        if self.told.is_empty() {
            return Err(format!("this catalogue tells no styles; searched without {asked}"));
        }
        let told: Vec<String> = self.told.iter().map(|(s, n)| format!("{s} {n}")).collect();
        Err(format!(
            "no asset tells {asked}; searched without it. Told: {}",
            told.join(", ")
        ))
    }
}

/// The words of a catalogue's assets, for its searches.
#[derive(Debug, Clone, Default)]
pub(super) struct WordIndex {
    /// Each distinct word of the keywords, names and ids, in order, and the assets that have it.
    words: Vec<(String, Vec<usize>)>,
    /// Each asset's place by its name (case folded), then its id.
    order: Vec<usize>,
    styles: Styles,
}

/// How an asset matches a query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Ranked {
    /// The words for what it shows that it matches.
    words: Reverse<usize>,
    /// The words' scores together.
    score: Reverse<usize>,
    order: usize,
    at: usize,
}

/// Every matched word's score by asset (0: no match).
type Scores = Vec<u8>;

impl WordIndex {
    /// The index of `assets`, each with its file.
    pub fn of(assets: &[(Asset, String)]) -> WordIndex {
        let mut places: HashMap<String, Vec<usize>> = HashMap::new();
        for (at, (asset, _)) in assets.iter().enumerate() {
            let texts = [asset.name.as_str(), asset.id.as_str()];
            for word in texts
                .into_iter()
                .chain(asset.keywords.iter().map(String::as_str))
                .flat_map(words)
            {
                let list = places.entry(word).or_default();
                if list.last() != Some(&at) {
                    list.push(at);
                }
            }
        }
        let mut listed: Vec<(String, Vec<usize>)> = places.into_iter().collect();
        listed.sort();
        let mut by_name: Vec<(String, &str, usize)> = assets
            .iter()
            .enumerate()
            .map(|(at, (asset, _))| (casefold(&asset.name), asset.id.as_str(), at))
            .collect();
        by_name.sort();
        let mut order: Vec<(usize, usize)> = by_name
            .into_iter()
            .enumerate()
            .map(|(place, (.., at))| (at, place))
            .collect();
        order.sort_unstable();
        WordIndex {
            words: listed,
            order: order.into_iter().map(|(_, place)| place).collect(),
            styles: Styles::of(assets),
        }
    }

    /// Each asset's best score for `word`: 3 for the whole word, 2 for the start of one, 1 for
    /// a part of one (three letters or more).
    fn scores(&self, word: &str) -> Scores {
        let mut out = vec![0; self.order.len()];
        let parts = word.chars().nth(2).is_some();
        for (candidate, places) in self.words.iter().filter(|(c, _)| c.len() >= word.len()) {
            let score = if candidate == word {
                3
            } else if candidate.starts_with(word) {
                2
            } else if parts && candidate.contains(word) {
                1
            } else {
                continue;
            };
            for at in places {
                if let Some(best) = out.get_mut(*at) {
                    *best = score.max(*best);
                }
            }
        }
        out
    }

    /// The assets that match any word of `shows`, best first: more words matched first, then
    /// the higher scores (`extra`'s too), then the names.
    fn ranked(&self, shows: &[Scores], extra: &[Scores]) -> Vec<Ranked> {
        let at_of = |lists: &[Scores], at: usize| -> (usize, usize) {
            let found = lists.iter().filter_map(|scores| scores.get(at)).filter(|s| **s > 0);
            found.fold((0, 0), |(count, sum), s| (count + 1, sum + usize::from(*s)))
        };
        let mut ranked: Vec<Ranked> = Vec::new();
        for (at, order) in self.order.iter().enumerate() {
            let (count, score) = at_of(shows, at);
            if count > 0 {
                ranked.push(Ranked {
                    words: Reverse(count),
                    score: Reverse(score + at_of(extra, at).1),
                    order: *order,
                    at,
                });
            }
        }
        ranked.sort_unstable();
        ranked
    }

    /// The assets matching every word of `query`, best first, at most `limit`: a catalogue's
    /// plain search.
    pub fn whole(&self, query: &str, limit: usize) -> Vec<usize> {
        let shows: Vec<Scores> = words(query).iter().map(|word| self.scores(word)).collect();
        self.ranked(&shows, &[])
            .into_iter()
            .take_while(|r| r.words.0 == shows.len())
            .take(limit)
            .map(|r| r.at)
            .collect()
    }

    /// A search tool's answer over `assets`, the ones indexed.
    pub fn find(&self, assets: &[(Asset, String)], wanted: &Wanted) -> Answer {
        let (style, said) = match wanted.style.as_deref().map(|asked| self.styles.asked(asked)) {
            Some(Ok(style)) => (Some(style), None),
            Some(Err(why)) => (None, Some(why)),
            None => (None, None),
        };
        let found = wanted.queries.iter();
        Answer {
            style: said,
            found: found
                .map(|query| self.answer(assets, query, style, wanted.listed))
                .collect(),
        }
    }

    fn answer(&self, assets: &[(Asset, String)], query: &str, style: Option<&str>, listed: usize) -> Found {
        let terms = Terms::of(query);
        let shows: Vec<Scores> = terms.shows.iter().map(|word| self.scores(word)).collect();
        let kinds: Vec<Scores> = terms.kinds.iter().map(|word| self.kind_scores(word)).collect();
        let mut ranked = self.ranked(&shows, &kinds);
        if ranked.is_empty() {
            return self.nearest(&terms);
        }
        let mut found = Found::default();
        if let Some(style) = style {
            let whole = |list: &[Ranked]| list.iter().filter(|r| r.words.0 == shows.len()).count();
            let (inside, outside): (Vec<Ranked>, Vec<Ranked>) =
                ranked.into_iter().partition(|r| self.styles.is(r.at, style));
            found.other_style = inside.is_empty();
            if !found.other_style && whole(&inside) == 0 {
                found.full_in_other_styles = whole(&outside);
            }
            ranked = if found.other_style { outside } else { inside };
        }
        found.more = ranked.len().saturating_sub(listed);
        for r in ranked.into_iter().take(listed) {
            let has = |scores: &Scores| scores.get(r.at).is_some_and(|s| *s > 0);
            let matched = (r.words.0 < shows.len()).then(|| {
                let pairs = terms.shows.iter().zip(&shows);
                pairs.filter(|(_, s)| has(s)).map(|(word, _)| word.clone()).collect()
            });
            if let Some((asset, _)) = assets.get(r.at) {
                found.matches.push(Match {
                    asset: asset.clone(),
                    matched,
                });
            }
        }
        found
    }

    /// The scores of a word for the kind of file wanted: an asset in the style it marks has it,
    /// as one with the word.
    fn kind_scores(&self, word: &str) -> Scores {
        let mut scores = self.scores(word);
        if let Some(style) = style_of(word) {
            for (at, score) in scores.iter_mut().enumerate() {
                if self.styles.is(at, style) {
                    *score = 3;
                }
            }
        }
        scores
    }

    /// With no match: the catalogue's words nearest the query's, or its most used ones.
    fn nearest(&self, terms: &Terms) -> Found {
        // (numbers and one or two letters say nothing of what a picture shows)
        let telling = |word: &str| word.chars().nth(2).is_some() && word.chars().any(char::is_alphabetic);
        let known: Vec<&(String, Vec<usize>)> = self.words.iter().filter(|(w, _)| telling(w)).collect();
        let names: Vec<&str> = known.iter().map(|(w, _)| w.as_str()).collect();
        let lists: Vec<Vec<String>> = terms.shows.iter().take(NEAREST).map(|w| near(w, &names)).collect();
        let mut closest: Vec<String> = Vec::new();
        // a word of the query at a time, so that each has its nearest named
        for place in 0..NEAREST {
            for word in lists.iter().filter_map(|list| list.get(place)) {
                if closest.len() < NEAREST && !closest.contains(word) {
                    closest.push(word.clone());
                }
            }
        }
        let mut most_used = Vec::new();
        if closest.is_empty() {
            let mut used: Vec<(Reverse<usize>, &str)> = known
                .iter()
                .map(|(w, places)| (Reverse(places.len()), w.as_str()))
                .collect();
            used.sort_unstable();
            most_used = used.iter().take(NEAREST).map(|(_, w)| (*w).to_owned()).collect();
        }
        Found {
            closest,
            most_used,
            ..Found::default()
        }
    }
}

/// How often each letter is in a word, letters told apart by their last five bits: what two
/// words have in common at most.
struct Letters {
    counts: [u8; 32],
    length: usize,
}

impl Letters {
    fn of(word: &str) -> Letters {
        let mut letters = Letters {
            counts: [0; 32],
            length: 0,
        };
        for c in word.chars() {
            letters.length += 1;
            if let Some(count) = letters.counts.get_mut(c as usize % 32) {
                *count = count.saturating_add(1);
            }
        }
        letters
    }

    /// Whether the ratio of the two words may reach [`NEAR`].
    fn near(&self, other: &Letters) -> bool {
        let pairs = self.counts.iter().zip(&other.counts);
        let common: usize = pairs.map(|(a, b)| usize::from(*a.min(b))).sum();
        2.0 * common as f64 >= NEAR * (self.length + other.length) as f64
    }
}

/// The words of `known` most like `word`, nearest first: those it may be a misspelling of, then
/// those that begin as it does (three letters or more, and half of the shorter word).
fn near(word: &str, known: &[&str]) -> Vec<String> {
    if word.chars().nth(2).is_none() {
        return Vec::new();
    }
    let length = word.chars().count();
    let letters = Letters::of(word);
    // (the ratio is worked out only for the words with enough letters in common)
    let alike: Vec<&str> = known
        .iter()
        .copied()
        .filter(|k| letters.near(&Letters::of(k)))
        .collect();
    let mut out = close_matches(word, &alike, NEAREST, NEAR);
    let least = |k: &str| k.chars().count().min(length).div_ceil(2).max(3);
    let mut begun: Vec<(Reverse<usize>, &str)> = known
        .iter()
        .map(|k| (k.chars().zip(word.chars()).take_while(|(a, b)| a == b).count(), *k))
        .filter(|(shared, k)| *shared >= least(k))
        .map(|(shared, k)| (Reverse(shared), k))
        .collect();
    begun.sort_unstable();
    for (_, k) in begun {
        if out.len() >= NEAREST {
            break;
        }
        if !out.iter().any(|o| o == k) {
            out.push(k.to_owned());
        }
    }
    out
}
