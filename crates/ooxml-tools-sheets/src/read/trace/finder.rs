//! Owns: where a table's keys are named in text, as xlsx-agent 0.1.43's `trace._Finder` finds
//! them ([`Finder`]): whole (neither end touching a letter, digit or `_`, as Python's `\w`
//! reads them), case counting; a dotted number's key not inside a longer dotted number, and
//! one of digits alone not where the text shows a quantity (`4.5 kg`, `-4.5`, `4.5/5`).
//!
//! Must not: read the workbook.

use ooxml_base::pystr::{is_decimal, is_word};
use ooxml_sheets::config::is_space;
use ooxml_sheets::source::is_dotted_key;
use std::collections::{HashMap, HashSet};

/// The units after which a dotted key of digits alone is a quantity, not a key (0.1's
/// `UNITS`, `%` and `‰` aside).
const UNITS: &[&str] = &[
    "kg",
    "g",
    "mg",
    "t",
    "km",
    "m",
    "cm",
    "mm",
    "µm",
    "nm",
    "l",
    "L",
    "ml",
    "mL",
    "cl",
    "dl",
    "h",
    "min",
    "s",
    "ms",
    "°",
    "°C",
    "°F",
    "Hz",
    "kHz",
    "MHz",
    "GHz",
    "W",
    "kW",
    "MW",
    "Wh",
    "kWh",
    "MWh",
    "V",
    "kV",
    "mA",
    "kB",
    "KB",
    "MB",
    "GB",
    "TB",
    "px",
    "pt",
    "ft",
    "lb",
    "lbs",
    "oz",
    "mi",
    "mph",
    "x",
    "×",
    "€",
    "$",
    "£",
    "EUR",
    "USD",
    "GBP",
    "CHF",
    "am",
    "pm",
    "second",
    "seconds",
    "minute",
    "minutes",
    "hour",
    "hours",
    "day",
    "days",
    "week",
    "weeks",
    "month",
    "months",
    "year",
    "years",
    "secondes",
    "heure",
    "heures",
    "jour",
    "jours",
    "semaine",
    "semaines",
    "mois",
    "ans",
    "année",
    "années",
    "times",
    "fois",
    "thousand",
    "million",
    "millions",
    "billion",
    "billions",
    "milliard",
    "milliards",
    "percent",
    "per cent",
    "pour cent",
    "points",
    "pts",
    "euro",
    "euros",
    "dollar",
    "dollars",
    "litre",
    "litres",
    "liter",
    "liters",
    "metre",
    "metres",
    "meter",
    "meters",
    "mètre",
    "mètres",
    "kilo",
    "kilos",
];

/// A letter as Python's `[^\W\d_]` reads one.
pub(super) fn is_letter(c: char) -> bool {
    is_word(c) && !is_decimal(c) && c != '_'
}

/// Whether a key is looked for in text: two characters or more, a letter and a digit.
pub(super) fn findable(key: &str) -> bool {
    key.chars().count() >= 2 && key.chars().any(is_letter) && key.chars().any(is_decimal)
}

/// A first word's keys: their lengths, longest first, and the keys.
type WordKeys = (Vec<usize>, HashSet<Vec<char>>);

/// Finds keys in text (see the module's notes).
#[derive(Debug, Default)]
pub(super) struct Finder {
    /// Each key's first word: the lengths of its keys, longest first, and the keys.
    by_word: HashMap<Vec<char>, WordKeys>,
    /// The keys with a dot that are dotted numbers: whether made of digits alone.
    dotted: HashMap<Vec<char>, bool>,
    /// The keys that do not start with a word character, longest first.
    other: Vec<Vec<char>>,
}

impl Finder {
    pub(super) fn new(keys: &[String]) -> Finder {
        let mut finder = Finder::default();
        for key in keys {
            if key.contains('.') && is_dotted_key(key) {
                finder.dotted.insert(key.chars().collect(), !key.chars().any(is_letter));
            }
        }
        let mut seen: HashSet<&str> = HashSet::new();
        for key in keys {
            if !seen.insert(key.as_str()) {
                continue;
            }
            let chars: Vec<char> = key.chars().collect();
            let first: Vec<char> = chars.iter().copied().take_while(|c| is_word(*c)).collect();
            if first.is_empty() {
                finder.other.push(chars);
                continue;
            }
            let (lengths, held) = finder.by_word.entry(first).or_default();
            if !lengths.contains(&chars.len()) {
                lengths.push(chars.len());
            }
            held.insert(chars);
        }
        for (lengths, _) in finder.by_word.values_mut() {
            lengths.sort_unstable_by(|a, b| b.cmp(a));
        }
        finder
            .other
            .sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        finder
    }

    /// Whether any key is looked for.
    pub(super) fn any(&self) -> bool {
        !self.by_word.is_empty() || !self.other.is_empty()
    }

    /// The keys in `text`, in order (the longest one where two start alike).
    pub(super) fn keys_in(&self, text: &str) -> Vec<String> {
        let text: Vec<char> = text.chars().collect();
        let size = text.len();
        let mut found: Vec<(usize, Vec<char>)> = Vec::new();
        let mut at = 0;
        while at < size {
            if !text.get(at).copied().is_some_and(is_word) {
                at += 1;
                continue;
            }
            let start = at;
            while text.get(at).copied().is_some_and(is_word) {
                at += 1;
            }
            let Some((lengths, held)) = self.by_word.get(text.get(start..at).unwrap_or_default()) else {
                continue;
            };
            for length in lengths {
                let end = start + length;
                if end > size || text.get(end).copied().is_some_and(is_word) {
                    continue;
                }
                let key = text.get(start..end).unwrap_or_default();
                if held.contains(key) {
                    if let Some(digits) = self.dotted.get(key) {
                        if !whole_dotted(&text, start, end, *digits) {
                            continue;
                        }
                    }
                    found.push((start, key.to_vec()));
                    break;
                }
            }
        }
        if !self.other.is_empty() {
            found.extend(self.others(&text));
            found.sort();
        }
        found.into_iter().map(|(_, key)| key.into_iter().collect()).collect()
    }

    /// The keys that start otherwise, as `re.finditer` of their alternation, longest first,
    /// finds them whole: left to right, not overlapping.
    fn others(&self, text: &[char]) -> Vec<(usize, Vec<char>)> {
        let mut out = Vec::new();
        let mut at = 0;
        while at < text.len() {
            let edge = at == 0 || !text.get(at - 1).copied().is_some_and(is_word);
            let hit = edge
                .then(|| {
                    self.other.iter().find(|key| {
                        text.get(at..at + key.len()) == Some(key.as_slice())
                            && !text.get(at + key.len()).copied().is_some_and(is_word)
                    })
                })
                .flatten();
            match hit {
                Some(key) => {
                    out.push((at, key.clone()));
                    at += key.len().max(1);
                }
                None => at += 1,
            }
        }
        out
    }
}

/// Whether the dotted key at `text[start..end]` is whole there: not inside a longer dotted
/// number, and (`digits`: a key of digits alone) not a quantity.
fn whole_dotted(text: &[char], start: usize, end: usize, digits: bool) -> bool {
    let word_at = |i: usize| text.get(i).copied().is_some_and(is_word);
    if end + 1 < text.len() && text.get(end) == Some(&'.') && word_at(end + 1) {
        return false;
    }
    if start >= 2 && text.get(start - 1) == Some(&'.') && word_at(start - 2) {
        return false;
    }
    !(digits && (quantity_before(text, start) || quantity_after(text, end) || score_after(text, end)))
}

/// 0.1's `_QUANTITY_BEFORE.search(text, max(0, start - 3), start)`: a currency sign, a sign
/// not after a word or a dot, or a comparison, then at most one space, ending the window.
fn quantity_before(text: &[char], start: usize) -> bool {
    let from = start.saturating_sub(3);
    let at = |i: usize| text.get(i).copied();
    // `$` matches at the window's end, or before a newline ending it
    let mut ends = vec![start];
    if start > from && at(start - 1) == Some('\n') {
        ends.push(start - 1);
    }
    for end in ends {
        let mut cores = vec![end];
        if end > from && at(end - 1).is_some_and(is_space) {
            cores.push(end - 1);
        }
        for core in cores {
            if core <= from {
                continue;
            }
            let k = core - 1;
            let Some(c) = at(k) else { continue };
            if "$€£¥=<>≤≥≈~".contains(c) {
                return true;
            }
            if "-+±−".contains(c) {
                let after_start = k == 0;
                let after_other = k > from && at(k - 1).is_some_and(|p| !is_word(p) && p != '.');
                if after_start || after_other {
                    return true;
                }
            }
        }
    }
    false
}

/// 0.1's `_QUANTITY_AFTER.match(text, end)`: at most one space, then `%`, `‰` or a unit not
/// followed by a letter, digit or apostrophe.
fn quantity_after(text: &[char], end: usize) -> bool {
    let mut starts = vec![end];
    if text.get(end).copied().is_some_and(is_space) {
        starts.insert(0, end + 1);
    }
    starts.into_iter().any(|at| {
        if matches!(text.get(at), Some('%' | '‰')) {
            return true;
        }
        UNITS.iter().any(|unit| {
            let unit: Vec<char> = unit.chars().collect();
            text.get(at..at + unit.len()) == Some(unit.as_slice())
                && !text
                    .get(at + unit.len())
                    .copied()
                    .is_some_and(|c| is_word(c) || c == '\'' || c == '’')
        })
    })
}

/// 0.1's `_SCORE_AFTER.match(text, end)`: `/` (spaces about it allowed) or ` out of ` or
/// ` sur `, then a whole number not followed by a dot or a digit.
fn score_after(text: &[char], end: usize) -> bool {
    let space = |i: usize| text.get(i).copied().is_some_and(is_space);
    let mut numbers = Vec::new();
    for before in [true, false] {
        let slash = if before && space(end) {
            end + 1
        } else if before {
            continue;
        } else {
            end
        };
        if text.get(slash) == Some(&'/') {
            numbers.push(slash + 1);
            if space(slash + 1) {
                numbers.push(slash + 2);
            }
        }
    }
    if space(end) {
        for word in ["out of", "sur"] {
            let word: Vec<char> = word.chars().collect();
            let at = end + 1;
            if text.get(at..at + word.len()) == Some(word.as_slice()) && space(at + word.len()) {
                numbers.push(at + word.len() + 1);
            }
        }
    }
    numbers.into_iter().any(|at| {
        let mut i = at;
        while text.get(i).copied().is_some_and(is_decimal) {
            i += 1;
        }
        i > at && !matches!(text.get(i), Some(c) if *c == '.' || is_decimal(*c))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finder(keys: &[&str]) -> Finder {
        Finder::new(&keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>())
    }

    #[test]
    fn keys_are_found_whole() {
        let f = finder(&["I-1", "I-10", "P-2"]);
        assert_eq!(f.keys_in("I-1; I-3 and I-10, not XI-1 or I-1x"), vec!["I-1", "I-10"]);
        assert_eq!(f.keys_in("see P-2 and P-2."), vec!["P-2", "P-2"]);
    }

    #[test]
    fn dotted_keys_are_not_quantities() {
        let f = finder(&["4.1", "4.5", "4.2"]);
        assert_eq!(f.keys_in("see 4.1"), vec!["4.1"]);
        assert!(f.keys_in("4.1.2 and 1.4.1 and 12.05.2026").is_empty());
        assert_eq!(f.keys_in("4.1-4.2"), vec!["4.1", "4.2"]);
        assert!(f
            .keys_in("4.5 kg, 4.5%, -4.5, = 4.5, $4.5, 4.5/5, 4.5 out of 5")
            .is_empty());
        assert_eq!(f.keys_in("4.1 s'applique"), vec!["4.1"]);
        assert_eq!(f.keys_in("4.1/4.2"), vec!["4.1", "4.2"]);
    }

    #[test]
    fn a_key_starting_otherwise_is_one_pattern() {
        let f = finder(&["#A1", "I-1"]);
        assert_eq!(f.keys_in("x #A1 I-1 a#A1"), vec!["#A1", "I-1"]);
    }
}
