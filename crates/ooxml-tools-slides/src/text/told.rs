//! Owns: how a reply says what the old text did not settle of texts written over it
//! ([`ooxml_drawingml::text_edit::Told`]): a format only a guess placed, or none did; a link and
//! bullets kept that a spec does not state. A few words for each target, the first [`NAMED`] of
//! them, the others counted. And how `ppt_set_text`'s reply begins ([`outcome`]): which targets it
//! changed, and how many were so already.
//!
//! Must not: decide what is told.

use crate::shapes::{nothing_changed, with_kept};
use ooxml_base::pyfmt::repr_str;
use ooxml_drawingml::text_edit::Told;
use ooxml_tools::unchanged::Judged;
use ooxml_tools::Done;

/// The targets (and paragraphs of one) a warning names.
const NAMED: usize = 3;
/// The most characters of a text it quotes.
const QUOTED: usize = 30;

/// The reply to a call that did what `judged` says. The targets that were so already are named beside
/// others that changed; where all were, their number says it. Their slides are checked all the same: a
/// text sent again may still run out of its box.
pub(crate) fn outcome(judged: &Judged, batch: bool) -> Done {
    let (changed, kept) = judged.split();
    let mut done = if changed.is_empty() {
        Done::new(nothing_changed(kept.len(), "target", batch))
    } else {
        let summary = format!("Set the text of {} target(s)", changed.len());
        Done::new(with_kept(summary, kept.len()))
    };
    if !changed.is_empty() {
        done.unchanged = judged.unchanged();
    }
    done.changed = changed;
    done.checked = kept;
    done
}

/// The warnings for `told`, each with its target's address: one for what is marked no more, one
/// for the guesses, one for what a spec keeps.
pub(crate) fn said(told: &[(String, Told)]) -> Vec<String> {
    let (mut gone, mut guessed, mut kept) = (Vec::new(), Vec::new(), Vec::new());
    for (address, told) in told {
        let (of, words) = match told {
            Told::Guessed(marks, was, None) => {
                let words = format!("nothing is {} now ({} was)", marks.join(" and "), quoted(was));
                (&mut gone, words)
            }
            Told::Guessed(marks, _, Some(now)) => {
                (&mut guessed, format!("{} is {} now", quoted(now), marks.join(" and ")))
            }
            Told::Linked(words) => (&mut kept, format!("the old link stays on {}", quoted(words))),
            Told::Bulleted(paragraphs) => {
                let named: Vec<String> = paragraphs.iter().map(|p| format!("p{p}")).collect();
                (&mut kept, format!("old bullets stay on {}", listed(&named, ", ")))
            }
        };
        of.push(format!("{address}: {words}"));
    }
    let ends = [
        (gone, "send paragraphs to set it"),
        (guessed, "a guess: send paragraphs to set it"),
        (kept, "state hyperlink or bullet to change that"),
    ];
    let said = ends.into_iter().filter(|(each, _)| !each.is_empty());
    said.map(|(each, end)| format!("{}; {end}", listed(&each, "; ")))
        .collect()
}

/// The first of `each`, and how many more.
fn listed(each: &[String], between: &str) -> String {
    let mut named: Vec<String> = each.iter().take(NAMED).cloned().collect();
    if each.len() > NAMED {
        named.push(format!("and {} more", each.len() - NAMED));
    }
    named.join(between)
}

/// `text`, or the start of it where it is long.
fn quoted(text: &str) -> String {
    let start: String = text.chars().take(QUOTED).collect();
    let more = if start.len() < text.len() { "..." } else { "" };
    repr_str(&format!("{}{more}", start.trim_end()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_target_gets_a_few_words_and_the_others_are_counted() {
        let bold = || Told::Guessed(vec!["bold"], "Open points:".into(), None);
        let of = |told: Vec<Told>| {
            let addressed = told.into_iter().enumerate().map(|(k, t)| (format!("256.{k}"), t));
            said(&addressed.collect::<Vec<_>>())
        };
        assert_eq!(
            of(vec![bold()]),
            ["256.0: nothing is bold now ('Open points:' was); send paragraphs to set it"]
        );
        let tuesday = Told::Guessed(vec!["bold", "coloured"], "Monday".into(), Some("Tuesday".into()));
        assert_eq!(
            of(vec![tuesday]),
            ["256.0: 'Tuesday' is bold and coloured now; a guess: send paragraphs to set it"]
        );
        let many = of((0..9).map(|_| bold()).collect());
        assert_eq!(many.len(), 1);
        assert!(many[0].contains("256.2: ") && !many[0].contains("256.3: "), "{many:?}");
        assert!(many[0].contains("; and 6 more; send"), "{many:?}");
        let link = Told::Linked("A longer line of words than a reply quotes whole".into());
        assert_eq!(
            of(vec![link, Told::Bulleted(vec![1, 2, 3, 4])]),
            [
                "256.0: the old link stays on 'A longer line of words than a...'; 256.1: old bullets stay on \
              p1, p2, p3, and 1 more; state hyperlink or bullet to change that"
            ]
        );
        assert!(of(Vec::new()).is_empty());
    }
}
