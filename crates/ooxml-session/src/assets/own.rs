//! Owns: a search tool's answer built on an application's own catalogue, which has only
//! [`AssetCatalogue::search`] and [`AssetCatalogue::get`]: its search as it is, then, where that
//! gives fewer assets than asked for, its search without the words for the kind of file wanted
//! and for each word alone (the partial matches), at most [`MOST_SEARCHES`] more a query; and
//! the style of what it returned, read from the ids and keywords.
//!
//! What such a catalogue does not tell is not said: how many matches it has beyond the ones it
//! returned, and its words nearest a query that finds nothing.
//!
//! Must not: know what a catalogue is made of.

use super::terms::{mark, style_of, words, Terms};
use super::AssetCatalogue;
use ooxml_base::pyfmt::repr_str;
use ooxml_tools::assets::{Answer, Asset, Found, Match, Wanted, MAX_RESULTS};

/// The most searches one query makes after its own.
const MOST_SEARCHES: usize = 8;

/// `catalogue`'s answer to `wanted`.
pub(super) fn find<C: AssetCatalogue + ?Sized>(catalogue: &C, wanted: &Wanted) -> Answer {
    let asked = wanted.style.as_deref();
    let style = asked.and_then(|asked| words(asked).iter().find_map(|word| style_of(word)));
    let is = |m: &Match| style.is_some() && mark(&m.asset.id, "", &m.asset.keywords) == style;
    // (a style is looked for in more than is listed)
    let limit = if style.is_some() { MAX_RESULTS } else { wanted.limit };
    let all: Vec<Vec<Match>> = wanted.queries.iter().map(|q| matches(catalogue, q, limit)).collect();
    let told = all.iter().flatten().any(is);
    let found = all.into_iter().map(|matches| {
        let mut found = Found::default();
        let mut kept = matches;
        if told {
            let (inside, outside): (Vec<Match>, Vec<Match>) = kept.into_iter().partition(is);
            let whole = |list: &[Match]| list.iter().filter(|m| m.matched.is_none()).count();
            found.other_style = inside.is_empty() && !outside.is_empty();
            if !inside.is_empty() && whole(&inside) == 0 {
                found.full_in_other_styles = whole(&outside);
            }
            kept = if inside.is_empty() { outside } else { inside };
        }
        found.more = kept.len().saturating_sub(wanted.listed);
        kept.truncate(wanted.listed);
        found.matches = kept;
        found
    });
    Answer {
        found: found.collect(),
        style: asked
            .filter(|_| !told)
            .map(|asked| format!("no asset found tells {}; searched without it", repr_str(asked))),
    }
}

/// Up to `limit` assets of `catalogue` for `query`: its own answer first, then the partial
/// matches, more words matched first.
fn matches<C: AssetCatalogue + ?Sized>(catalogue: &C, query: &str, limit: usize) -> Vec<Match> {
    let mut whole = catalogue.search(query, limit);
    whole.truncate(limit);
    let terms = Terms::of(query);
    let mut searches = MOST_SEARCHES;
    if whole.len() < limit && !terms.kinds.is_empty() {
        searches -= 1;
        for asset in catalogue.search(&terms.shows.join(" "), limit) {
            if whole.len() < limit && !whole.iter().any(|a| a.id == asset.id) {
                whole.push(asset);
            }
        }
    }
    let mut partial: Vec<(Asset, Vec<String>)> = Vec::new();
    if whole.len() < limit && terms.shows.len() > 1 {
        for word in terms.shows.iter().take(searches) {
            for asset in catalogue.search(word, limit) {
                if whole.iter().any(|a| a.id == asset.id) {
                    continue;
                }
                match partial.iter_mut().find(|(a, _)| a.id == asset.id) {
                    Some((_, matched)) if !matched.contains(word) => matched.push(word.clone()),
                    Some(_) => {}
                    None => partial.push((asset, vec![word.clone()])),
                }
            }
        }
        partial.sort_by_key(|(_, matched)| std::cmp::Reverse(matched.len()));
    }
    let whole = whole.into_iter().map(|asset| Match { asset, matched: None });
    let partial = partial.into_iter().map(|(asset, matched)| Match {
        asset,
        matched: (matched.len() < terms.shows.len()).then_some(matched),
    });
    whole.chain(partial).take(limit).collect()
}
