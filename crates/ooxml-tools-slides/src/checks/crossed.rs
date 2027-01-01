//! Owns: a line, outline or edge that runs through many texts, or a shape that hides them, as one
//! collision ([`Crossed`]).
//!
//! Must not: measure (`ooxml_slides_layout::checks` does).

use super::{covered, pt};
use ooxml_slides_layout::checks::{Overlap, Problem};
use serde_json::{Map, Value};

/// The texts one form runs through that are told one by one; more are one entry.
pub(super) const EACH: usize = 3;
/// The most texts such an entry lists; `more` counts the rest.
pub(super) const LISTED: usize = 12;

/// A form that runs through more than [`EACH`] texts.
struct Many<'p> {
    detail: Overlap,
    form: &'p [usize],
    texts: Vec<&'p [usize]>,
    crossing: i64,
}

/// The forms of a slide that run through more than [`EACH`] texts, in the order found.
pub(super) struct Crossed<'p>(Vec<Many<'p>>);

/// A line's or an edge's crossing, a text past its panel or hidden letters: how, the form, the text, the length or area.
fn crossing(problem: &Problem) -> Option<(Overlap, &[usize], &[usize], i64)> {
    match problem {
        Problem::Overlap {
            detail: detail @ (Overlap::Line | Overlap::Edge | Overlap::Past | Overlap::Hidden),
            shape,
            other,
            amount,
        } => Some((*detail, shape, other, *amount)),
        _ => None,
    }
}

impl<'p> Crossed<'p> {
    pub fn of(problems: &'p [Problem]) -> Crossed<'p> {
        let mut all: Vec<Many<'p>> = Vec::new();
        for (detail, form, text, amount) in problems.iter().filter_map(crossing) {
            match all.iter_mut().find(|m| m.detail == detail && m.form == form) {
                Some(many) => {
                    many.texts.push(text);
                    many.crossing = many.crossing.max(amount);
                }
                None => all.push(Many {
                    detail,
                    form,
                    texts: vec![text],
                    crossing: amount,
                }),
            }
        }
        all.retain(|m| m.texts.len() > EACH);
        Crossed(all)
    }

    /// Whether `problem` is part of one of these entries.
    pub fn told(&self, problem: &Problem) -> bool {
        crossing(problem).is_some_and(|(detail, form, ..)| self.0.iter().any(|m| m.detail == detail && m.form == form))
    }

    /// The entries: `shape` the form, `others` its texts, `crossing` (or `past`) the longest (points),
    /// `area` the largest.
    pub fn entries(&self, id: &dyn Fn(&[usize]) -> Value) -> Vec<Value> {
        let entry = |many: &Many<'p>| {
            let mut out = Map::new();
            out.insert("detail".into(), Value::from(many.detail.name()));
            out.insert("shape".into(), id(many.form));
            let listed: Vec<Value> = many.texts.iter().take(LISTED).map(|t| id(t)).collect();
            out.insert("others".into(), Value::from(listed));
            if many.texts.len() > LISTED {
                out.insert("more".into(), Value::from(many.texts.len() - LISTED));
            }
            #[allow(clippy::cast_precision_loss, reason = "a slide's EMU are far below 2^52")]
            let (name, amount) = match many.detail {
                Overlap::Hidden => ("area", covered::area(many.crossing)),
                Overlap::Past => ("past", pt(many.crossing as f64)),
                _ => ("crossing", pt(many.crossing as f64)),
            };
            out.insert(name.into(), amount);
            Value::Object(out)
        };
        self.0.iter().map(entry).collect()
    }
}
