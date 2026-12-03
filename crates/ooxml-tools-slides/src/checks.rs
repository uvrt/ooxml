//! Owns: the checks a changing deck call's reply carries (pptx-agent 0.1's `common.checks`
//! and `_facts`), one home for every deck tool: the slides the call touched, with those a
//! layout or master it touched shows on (`affects`); on each, its text that overflows, its
//! shapes past the slide's edge, near a wrap or within the allowance, its empty
//! placeholders and its collisions, in points and by shape id ([`deck_checks`]); the
//! validation delta beside them; and a shape's fit as a reply states it ([`fit_json`],
//! [`shape_fit`]).
//!
//! Must not: measure (`ooxml_slides_layout::checks` does) or change the deck.

use crate::read::sheet::Sheet;
use ooxml_base::pyfmt::round2;
use ooxml_slides::{Deck, SlideEntry, EMU_PER_POINT};
use ooxml_slides_layout::checks::{empty_placeholders, slide_report, Autofit, FitFacts, Problem, SlideReport};
use ooxml_slides_layout::faces::deck_measure;
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_layout::{resolve_slide, Fitting, SheetContext};
use ooxml_tools::problems::Validation;
use serde_json::{Map, Value};
use std::collections::HashMap;

const ALLOWANCE_NOTE: &str =
    "fits while needed > available: up to 'allowance' pt is the empty bottom of the last line, which draws no ink";
const NEAR_WRAP_NOTE: &str = "near_wrap: a line has under 0.16 pt to spare; PowerPoint may break it where this measurement does not: give it a few points";
const EMPTY_PLACEHOLDERS_NOTE: &str = "empty_placeholders: PowerPoint shows 'Click to add ...' in an empty one while editing (a whitespace-only one shows a stray bullet, in the export too); fill them or delete them (ppt_manage_slides delete_empty_placeholders)";
const ROWS_NOTE: &str = "rows_past: a table's rows grow to fit their text and PowerPoint cuts off what passes the slide's bottom; keep rows_fit rows and move the rest to a table on the next slide, or shorten the text";

/// The `sldId` an address belongs to: `s:256`, `256.5`, `256/notes` -> 256 (0.1's
/// `slide_id_of`).
#[must_use]
pub fn slide_id_of(address: &str) -> Option<u32> {
    let text = address.strip_prefix("s:").unwrap_or(address);
    let head = text.split('/').next()?.split('.').next()?.split('#').next()?;
    (!head.is_empty() && head.bytes().all(|b| b.is_ascii_digit()))
        .then(|| head.parse().ok())
        .flatten()
}

/// The layout or master an address is on: `L2`, `L2.5`, `M0.7/p0` -> `L2`, `L2`, `M0`
/// (0.1's `template_key_of`); `None` for a slide's.
#[must_use]
pub fn template_key_of(address: &str) -> Option<&str> {
    let head = address.split('/').next()?.split('.').next()?;
    let digits = head.strip_prefix('L').or_else(|| head.strip_prefix('M'))?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(head)
}

/// EMU as points, two decimals.
fn pt(emu: f64) -> Value {
    Value::from(round2(emu / EMU_PER_POINT))
}

/// A shape's fit as a reply states it (0.1's `fit_json`): points, the allowance stated
/// where it matters.
#[must_use]
pub fn fit_json(fit: &FitFacts) -> Value {
    let mut out = Map::new();
    out.insert("fits".into(), Value::from(!fit.overflows()));
    out.insert("needed".into(), pt(fit.needed as f64));
    out.insert("available".into(), pt(fit.available as f64));
    out.insert("lines".into(), Value::from(fit.lines.clone()));
    if fit.overflows() {
        out.insert("overflow".into(), pt(fit.overflow as f64));
    } else if fit.overflow > 0 {
        out.insert("within_allowance".into(), pt(fit.overflow as f64));
        out.insert("allowance".into(), pt(fit.slack as f64));
    }
    if let (true, Some(margin)) = (fit.near_wrap(), fit.margin_to_wrap) {
        out.insert("near_wrap".into(), pt(margin as f64));
    }
    if fit.autofit != Autofit::None {
        out.insert("autofit".into(), Value::from(fit.autofit.name()));
    }
    Value::Object(out)
}

/// One slide measured: its report, its empty placeholders, and its shapes' ids by path.
struct Measured {
    report: SlideReport,
    empty: Vec<ooxml_slides_layout::checks::EmptyPlaceholder>,
    ids: HashMap<Vec<usize>, String>,
}

fn measure(deck: &Deck, entry: &SlideEntry, clock: Clock) -> Option<Measured> {
    let slide = resolve_slide(deck, entry).ok()??;
    let context = SheetContext::new(deck, &entry.part).ok()??;
    let measure = deck_measure(deck);
    let fitting = Fitting::new(deck, entry, clock, &measure);
    let (width, height) = deck.size();
    let report = slide_report(&fitting, &slide, &context, (width as f64, height as f64));
    let empty = empty_placeholders(&context);
    let sheet = Sheet::of(deck, &entry.part).ok()?;
    let ids = sheet
        .shapes()
        .into_iter()
        .filter_map(|s| Some((s.path.clone(), format!("{}.{}", entry.id, s.local?))))
        .collect();
    Some(Measured { report, empty, ids })
}

/// The fit of the shape `address` names on a slide (`256.5`), as PowerPoint draws it,
/// whether it holds text or not (0.1's `_fit_of`); `None` for anything else.
#[must_use]
pub fn shape_fit(deck: &Deck, address: &str, clock: Clock) -> Option<FitFacts> {
    let entry = deck.slide(slide_id_of(address)?)?;
    if address.contains('/') || !address.contains('.') {
        return None;
    }
    let wanted = address.strip_prefix("s:").unwrap_or(address);
    let sheet = Sheet::of(deck, &entry.part).ok()?;
    let path = sheet
        .shapes()
        .into_iter()
        .find(|s| {
            s.local
                .as_ref()
                .is_some_and(|local| format!("{}.{local}", entry.id) == wanted)
        })?
        .path;
    let slide = resolve_slide(deck, entry).ok()??;
    let context = SheetContext::new(deck, &entry.part).ok()??;
    let measure = deck_measure(deck);
    let fitting = Fitting::new(deck, entry, clock, &measure);
    ooxml_slides_layout::checks::shape_fit(&fitting, &slide, &context, &path)
}

/// The checks after a call that touched `touched` (the addresses it changed or made: a
/// slide's, a shape's, a layout's or a master's), on `deck` as it left it, with `validate`
/// its validation delta (0.1's `checks`).
#[must_use]
pub fn deck_checks(deck: &Deck, touched: &[String], clock: Clock, validate: &Validation) -> Map<String, Value> {
    let mut out = Map::new();
    let mut affects = Map::new();
    let mut wanted: Vec<u32> = touched.iter().filter_map(|a| slide_id_of(a)).collect();
    for address in touched {
        let Some(key) = template_key_of(address) else {
            continue;
        };
        if affects.contains_key(key) {
            continue;
        }
        let Some(part) = template_part(deck, key) else {
            continue; // deleted by the call
        };
        let on: Vec<u32> = deck
            .slides()
            .iter()
            .filter(|s| s.layout.as_deref() == Some(part.as_str()) || s.master.as_deref() == Some(part.as_str()))
            .map(|s| s.id)
            .collect();
        wanted.extend(&on);
        affects.insert(
            key.to_owned(),
            Value::from(on.iter().map(|id| format!("s:{id}")).collect::<Vec<_>>()),
        );
    }
    let slides: Vec<&SlideEntry> = deck.slides().iter().filter(|s| wanted.contains(&s.id)).collect();
    out.insert(
        "slides".into(),
        Value::from(slides.iter().map(|s| format!("s:{}", s.id)).collect::<Vec<_>>()),
    );
    if !affects.is_empty() {
        out.insert("affects".into(), Value::Object(affects));
    }
    let mut facts = Facts::default();
    for entry in slides {
        if let Some(measured) = measure(deck, entry, clock) {
            facts.add(&measured);
        }
    }
    facts.into(&mut out);
    out.insert("validate".into(), validate.to_json());
    out
}

/// The part of the layout or master `key` names (`L2`, `M0`).
fn template_part(deck: &Deck, key: &str) -> Option<String> {
    let sheet = ooxml_slides::Sheet::parse(key)?;
    deck.template(&sheet).ok()?.map(|t| t.part)
}

/// The facts of the slides measured so far, as the reply lists them.
#[derive(Default)]
struct Facts {
    overflows: Vec<Value>,
    off_slide: Vec<Value>,
    collisions: Vec<Value>,
    near_wrap: Vec<Value>,
    allowance: Vec<Value>,
    empty: Vec<Value>,
    rows: bool,
}

impl Facts {
    fn add(&mut self, measured: &Measured) {
        let id = |path: &Vec<usize>| {
            measured
                .ids
                .get(path)
                .map_or(Value::Null, |id| Value::from(id.as_str()))
        };
        for placeholder in &measured.empty {
            let mut entry = Map::new();
            entry.insert("shape".into(), id(&placeholder.path));
            entry.insert(
                "type".into(),
                Value::from(placeholder.kind.as_deref().unwrap_or("content")),
            );
            entry.insert("idx".into(), placeholder.idx.map_or(Value::Null, Value::from));
            self.empty.push(Value::Object(entry));
        }
        for problem in &measured.report.problems {
            let mut entry = Map::new();
            match problem {
                Problem::Overflow { path, fit } => {
                    entry.insert("shape".into(), id(path));
                    if let Value::Object(fit) = fit_json(fit) {
                        entry.extend(fit);
                    }
                    self.overflows.push(Value::Object(entry));
                }
                Problem::Overlap {
                    detail,
                    shape,
                    other,
                    amount,
                } => {
                    entry.insert("detail".into(), Value::from(detail.name()));
                    entry.insert("shape".into(), id(shape));
                    entry.insert("other".into(), id(other));
                    if *detail == ooxml_slides_layout::checks::Overlap::Line {
                        entry.insert("crossing".into(), pt(*amount as f64));
                    } else {
                        let area = *amount as f64 / (EMU_PER_POINT * EMU_PER_POINT);
                        entry.insert("area".into(), Value::from((area * 10.0).round_ties_even() / 10.0));
                    }
                    self.collisions.push(Value::Object(entry));
                }
                Problem::OffSlide { path, past, rows } => {
                    entry.insert("shape".into(), id(path));
                    entry.insert("past".into(), pt(*past as f64));
                    if let Some(rows) = rows {
                        entry.insert("rows_past".into(), Value::from(vec![rows.first, rows.last]));
                        entry.insert("rows_fit".into(), Value::from(rows.fit));
                        self.rows = true;
                    }
                    self.off_slide.push(Value::Object(entry));
                }
            }
        }
        for (path, fit) in &measured.report.fits {
            if let (true, Some(margin)) = (fit.near_wrap(), fit.margin_to_wrap) {
                let mut entry = Map::new();
                entry.insert("shape".into(), id(path));
                entry.insert("margin".into(), pt(margin as f64));
                self.near_wrap.push(Value::Object(entry));
            }
            if !fit.overflows() && fit.overflow > 0 {
                let mut entry = Map::new();
                entry.insert("shape".into(), id(path));
                entry.insert("over".into(), pt(fit.overflow as f64));
                entry.insert("allowance".into(), pt(fit.slack as f64));
                self.allowance.push(Value::Object(entry));
            }
        }
    }

    fn into(self, out: &mut Map<String, Value>) {
        out.insert("overflows".into(), Value::Array(self.overflows));
        out.insert("off_slide".into(), Value::Array(self.off_slide));
        if !self.near_wrap.is_empty() {
            out.insert("near_wrap".into(), Value::Array(self.near_wrap));
            out.insert("near_wrap_note".into(), Value::from(NEAR_WRAP_NOTE));
        }
        if !self.allowance.is_empty() {
            out.insert("within_allowance".into(), Value::Array(self.allowance));
            out.insert("allowance_note".into(), Value::from(ALLOWANCE_NOTE));
        }
        if self.rows {
            out.insert("rows_note".into(), Value::from(ROWS_NOTE));
        }
        if !self.empty.is_empty() {
            out.insert("empty_placeholders".into(), Value::Array(self.empty));
            out.insert("empty_placeholders_note".into(), Value::from(EMPTY_PLACEHOLDERS_NOTE));
        }
        out.insert("collisions".into(), Value::Array(self.collisions));
    }
}

#[cfg(test)]
mod tests;
