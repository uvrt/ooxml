//! Owns: what the runs of a shape's text state for the whole of it, taken off them where a look says it
//! ([`give_way`]): a run's format goes before the look's text, which is in the list style.
//!
//! - Each of size, bold, italic and colour by itself: where every letter states one, and more than half of
//!   them the same, that is the text's own and goes; what the others state is an emphasis and stays. Where a
//!   letter states none, what the others state is an emphasis too.
//! - A text without letters states what is typed in it next: all of it goes.
//!
//! Must not: write a look's text (`super::wear`), or change a word.

use super::facts::run_says;
use ooxml_drawingml::shape_props::fill_of;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, children, local, text};
use ooxml_xml::Element;

/// `body` (a shape's text) without what its runs state for the whole of it of `names`
/// ([`super::facts::OF_RUNS`]).
pub(super) fn give_way(body: &mut Owned, names: &[&str]) {
    let now = body.clone().close();
    for name in names {
        let Some(way) = Way::of(&now, name) else { continue };
        for place in body.places("p") {
            if let Some(paragraph) = body.at(place) {
                way.clear(paragraph, name);
            }
        }
    }
}

/// What goes of one part of the format.
enum Way {
    All,
    /// The one value.
    One(String),
}

impl Way {
    /// `None` where nothing goes.
    fn of(body: &Element, name: &str) -> Option<Way> {
        let (mut all, mut stated): (usize, Vec<(String, usize)>) = (0, Vec::new());
        for run in children(body, "p").flat_map(|p| p.child_elements()) {
            let words = match local(run) {
                "r" | "fld" => child(run, "t").map(text).unwrap_or_default(),
                _ => continue,
            };
            let letters = words.chars().filter(|c| !c.is_whitespace()).count();
            if letters == 0 {
                continue;
            }
            all += letters;
            let value = child(run, "rPr").and_then(|run| run_says(run, name))?;
            match stated.iter_mut().find(|(known, _)| *known == value) {
                Some((_, count)) => *count += letters,
                None => stated.push((value, letters)),
            }
        }
        if all == 0 {
            return Some(Way::All);
        }
        let most = stated.into_iter().find(|(_, count)| count * 2 > all);
        most.map(|(value, _)| Way::One(value))
    }

    fn clear(&self, paragraph: &mut Owned, name: &str) {
        for (place, holder) in paragraph.elements() {
            let Some(piece) = paragraph.at(place) else { continue };
            let run = match holder.as_str() {
                "endParaRPr" => Some(piece),
                "r" | "fld" | "br" => piece.child("rPr"),
                _ => None,
            };
            let Some(run) = run else { continue };
            let now = run.clone().close();
            let goes = match self {
                Way::All => true,
                Way::One(value) => run_says(&now, name).as_ref() == Some(value),
            };
            if !goes {
                continue;
            }
            run.remove_attr(name);
            let fill = fill_of(&now).filter(|_| name == "solidFill");
            if let Some(at) = fill.and_then(|fill| run.place(local(fill))) {
                run.remove(at);
            }
        }
    }
}

#[cfg(test)]
mod tests;
