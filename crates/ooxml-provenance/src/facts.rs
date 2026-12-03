//! Owns: how a text's facts and labels follow an edit of it, for every format (a Word
//! paragraph's, a deck shape's or table cell's: `ooxml_edit.provenance`'s `place`,
//! `offset`, `facts_found`, `edit_span`, `facts_after_edit`, `labels_found`,
//! `labels_after_edit`), places counted in characters as Python counts them. A fact is true
//! while its characters are its text; a label outlives an edit of its own text (stretched
//! over it).
//!
//! Must not: read a document (the caller gives the texts), or know where a format keeps
//! its facts.

use serde_json::{Map, Value};

/// A text as Python indexes it: by character.
type Chars = [char];

/// `(p, at)` of the character `offset` of `text`: its paragraph (paragraphs joined by
/// `\n`) and its place in it.
#[must_use]
pub fn place(text: &str, offset: usize) -> (usize, usize) {
    let chars: Vec<char> = text.chars().collect();
    place_in(&chars, offset)
}

fn place_in(text: &Chars, offset: usize) -> (usize, usize) {
    let before = text.get(..offset).unwrap_or(text);
    let p = before.iter().filter(|c| **c == '\n').count();
    let line = before.iter().rposition(|c| *c == '\n').map_or(0, |k| k + 1);
    (p, offset - line)
}

/// A whole number of at least 0 as JSON gives it (`true` is none).
fn whole(value: Option<&Value>) -> Option<usize> {
    value.and_then(Value::as_u64).and_then(|n| usize::try_from(n).ok())
}

/// The character of `text` that paragraph `p`'s character `at` is; `None` when there is no
/// such paragraph.
#[must_use]
pub fn offset(text: &str, p: usize, at: usize) -> Option<usize> {
    let chars: Vec<char> = text.chars().collect();
    offset_in(&chars, p, at)
}

/// [`offset`] of a fact's `p` and `at`; `None` where they are not whole numbers too.
fn offset_of(text: &Chars, p: Option<&Value>, at: Option<&Value>) -> Option<usize> {
    offset_in(text, whole(p)?, whole(at)?)
}

fn offset_in(text: &Chars, p: usize, at: usize) -> Option<usize> {
    let mut start = 0;
    for (k, line) in text.split(|c| *c == '\n').enumerate() {
        if k == p {
            return (at <= line.len()).then_some(start + at);
        }
        start += line.len() + 1;
    }
    None
}

/// A fact's (or label's) object, its text's characters and its first character in `text`,
/// when its text is in `text` where its `p` and `at` say.
fn found_at<'f>(found: &'f Value, text: &Chars) -> Option<(&'f Map<String, Value>, Vec<char>, usize)> {
    let object = found.as_object()?;
    let own: Vec<char> = object.get("text")?.as_str()?.chars().collect();
    let start = offset_of(text, object.get("p"), object.get("at"))?;
    let end = start + own.len();
    (!own.is_empty() && text.get(start..end) == Some(&own[..])).then_some((object, own, start))
}

/// The facts whose `text` is in `text` where their `p` and `at` say.
#[must_use]
pub fn facts_found(facts: &[Value], text: &str) -> Vec<Value> {
    let text: Vec<char> = text.chars().collect();
    facts.iter().filter(|f| found_at(f, &text).is_some()).cloned().collect()
}

/// What changed from `old` to `new`, as one span: `(start, old_end, new_end)`.
fn edit_span(old: &Chars, new: &Chars) -> (usize, usize, usize) {
    let limit = old.len().min(new.len());
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let tail = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take(limit - start)
        .take_while(|(a, b)| a == b)
        .count();
    (start, old.len() - tail, new.len() - tail)
}

/// `object` with `p` and `at` set (in their places) to the place of `offset` in `text`.
fn moved(object: &Map<String, Value>, text: &Chars, offset: usize) -> Value {
    let (p, at) = place_in(text, offset);
    let mut out = object.clone();
    out.insert("p".into(), Value::from(p));
    out.insert("at".into(), Value::from(at));
    Value::Object(out)
}

/// The facts of `old` still true in `new` (the same text after an edit), at their new
/// places: one the edit did not touch stays, moved with the text before it; one it touched
/// or borders, or that is not where it says, goes.
#[must_use]
pub fn facts_after_edit(facts: &[Value], old: &str, new: &str) -> Vec<Value> {
    if old == new {
        return facts_found(facts, old);
    }
    let (old, new): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let (start, old_end, new_end) = edit_span(&old, &new);
    let mut out = Vec::new();
    for fact in facts {
        let Some((object, own, first)) = found_at(fact, &old) else {
            continue;
        };
        let last = first + own.len();
        if last < start {
            out.push(fact.clone());
        } else if first > old_end {
            out.push(moved(object, &new, first + new_end - old_end));
        }
    }
    out
}

/// The labels found in `text` (`ooxml_edit.provenance.labels_found`): as [`facts_found`];
/// with `whole` -- a holder whose labels are always its whole text, read without the text
/// they were kept with (a deck's shape or cell) -- each label kept at its start (`p` and `at`
/// 0), its `text` the whole of `text` now, where `text` is not empty.
#[must_use]
pub fn labels_found(labels: &[Value], text: &str, whole: bool) -> Vec<Value> {
    if !whole {
        return facts_found(labels, text);
    }
    // (Python's `== 0`: a float 0.0 too)
    let zero = |value: Option<&Value>| value.and_then(Value::as_f64) == Some(0.0);
    labels
        .iter()
        .filter_map(Value::as_object)
        .filter(|label| zero(label.get("p")) && zero(label.get("at")) && !text.is_empty())
        .map(|label| {
            let mut out = label.clone();
            out.insert("text".into(), Value::from(text));
            Value::Object(out)
        })
        .collect()
}

/// The labels of `old` after an edit made it `new`: one the edit left alone stays (moved
/// with the text before it); one that is all of `old` is all of `new`; one the edit falls
/// within (an insertion at its edge too) stretches over the edited text; one the edit
/// reaches past an edge of goes.
#[must_use]
pub fn labels_after_edit(labels: &[Value], old: &str, new: &str) -> Vec<Value> {
    if old == new {
        return facts_found(labels, old);
    }
    let (old, new): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let (start, old_end, new_end) = edit_span(&old, &new);
    let mut out = Vec::new();
    for label in labels {
        let Some((object, own, first)) = found_at(label, &old) else {
            continue;
        };
        let last = first + own.len();
        let with_text = |text: &Chars| {
            let mut out = object.clone();
            out.insert("text".into(), Value::from(text.iter().collect::<String>()));
            Value::Object(out)
        };
        if first == 0 && last == old.len() {
            if !new.is_empty() {
                out.push(with_text(&new));
            }
        } else if old_end < first || (old_end == first && start < first) {
            out.push(moved(object, &new, first + new_end - old_end));
        } else if start > last || (start == last && old_end > last) {
            out.push(label.clone());
        } else if first <= start && old_end <= last {
            let end = (last + new_end).saturating_sub(old_end).min(new.len());
            let text = new.get(first..end).unwrap_or_default();
            if !text.is_empty() && !text.contains(&'\n') {
                out.push(with_text(text));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{facts_after_edit, facts_found, labels_after_edit, labels_found, offset, place};
    use serde_json::{json, Value};

    fn fact(p: u64, at: u64, text: &str) -> Value {
        json!({"source": "d:x/a", "text": text, "p": p, "at": at})
    }
    
    #[test]
    fn facts_follow_an_edit_away_from_them() {
        let facts = [fact(0, 4, "12"), fact(0, 13, "3.5")];
        // an edit before both moves them; the text between kept
        let after = facts_after_edit(&facts, "Got 12 and a 3.5.", "We got 12 and a 3.5.");
        assert_eq!(after, vec![fact(0, 7, "12"), fact(0, 16, "3.5")]);
        // an edit touching the first drops it
        let after = facts_after_edit(&facts, "Got 12 and a 3.5.", "Got 123 and a 3.5.");
        assert_eq!(after, vec![fact(0, 14, "3.5")]);
        // a fact not where it says is dropped
        assert!(facts_found(&[fact(0, 0, "12")], "Got 12").is_empty());
    }
    
    #[test]
    fn places_count_characters() {
        let facts = [fact(0, 2, "€5")];
        let after = facts_after_edit(&facts, "ä €5", "äää €5");
        assert_eq!(after, vec![fact(0, 4, "€5")]);
    }
    
    #[test]
    fn labels_stretch_over_an_edit_of_their_own_text() {
        let label = json!({"text": "Low", "value": 1.5, "p": 0, "at": 6});
        let after = labels_after_edit(std::slice::from_ref(&label), "Risk: Low.", "Risk: Lower.");
        assert_eq!(after, vec![json!({"text": "Lower", "value": 1.5, "p": 0, "at": 6})]);
        let whole = json!({"text": "Low", "p": 0, "at": 0});
        let after = labels_after_edit(std::slice::from_ref(&whole), "Low", "High");
        assert_eq!(after, vec![json!({"text": "High", "p": 0, "at": 0})]);
        let after = labels_after_edit(&[label], "Risk: Low.", "Risk: L");
        assert!(after.is_empty());
    }

    #[test]
    fn places_and_offsets_count_characters_by_paragraph() {
        assert_eq!(place("ab\nc€d", 5), (1, 2));
        assert_eq!(offset("ab\nc€d", 1, 2), Some(5));
        assert_eq!(offset("ab\nc€d", 2, 0), None);
    }

    #[test]
    fn a_whole_label_is_the_whole_text_now() {
        let label = json!({"text": "Low", "value": 1.5, "p": 0, "at": 0});
        let found = labels_found(std::slice::from_ref(&label), "Lowest", true);
        assert_eq!(found, vec![json!({"text": "Lowest", "value": 1.5, "p": 0, "at": 0})]);
        assert!(labels_found(std::slice::from_ref(&label), "", true).is_empty());
        assert!(labels_found(&[label], "High", false).is_empty());
    }
}
