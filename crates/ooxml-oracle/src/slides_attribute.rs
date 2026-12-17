//! Owns: attributing a deck's differences from pptx2svg 0.3.10 -- in its resolved model and
//! its text layout -- to the decisions and measurements that made Rust follow PowerPoint
//! instead, for a corpus kept outside the repository (whose known differences must not be
//! committed):
//! - a text body that differs is laid out again with one of PowerPoint's measuring rules
//!   undone at a time (then two, three, all four): the missing face measured by 0.3.10's
//!   heuristic (missing-face-calibri-2026-12-02), no per-glyph fallback (R2b's glyph
//!   fallback, `glyph-fallback.json`), weighted names peeled (named-weights-2026-12-03), bold
//!   without a cut 5 % wider (synthetic-bold-2026-12-03); the smallest set of rules that makes
//!   it equal to 0.3.10's is what it is attributed to;
//! - an element whose model differs only in its runs' East Asian or complex-script faces
//!   follows the theme's per-script faces (R2b's glyph fallback); a placeholder no layout
//!   placeholder matches follows orphan-placeholder-text-2026-12-02, and so does its body;
//! - what the repository's known differences already admit (line-default-width-2026-12-02
//!   and the rest), under their own decisions;
//! - a table, whose cells' text the text layout compares by row heights alone, and a diagram,
//!   whose text boxes it leaves out, by its drawing ([`attribute_drawn`]): the slide drawn again with the same rules undone, its
//!   runs' fallback faces (the font stack after the first face, R2b's glyph fallback) set
//!   aside where that is what remains.
//!
//! The result is a list of `{deck, at, decision}` entries ([`LocalKnown`]) the differentials
//! read with `--known-local FILE`, so that what they count as below the painter, or as
//! differing, is only what no decision explains.
//!
//! Must not: be used by any library, or write anything into the repository.

use crate::slides_model::{compare_deck as compare_models, deck_json as model_json, Known};
use crate::slides_svg::{drawn_keys, fingerprinted, same_unit, units, SvgKnown};
use crate::slides_text::{compare_deck as compare_texts, deck_json_with, deck_measure, CLOCK};
use ooxml_fonts::testing::repo_office;
use ooxml_render::{BoldWithoutCut, MissingFace, NamedCuts, TableMeasurer};
use ooxml_slides::Deck;
use ooxml_slides_render::{render_slide, RenderOptions, SlideFonts};
use serde_json::{json, Value as J};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// A measuring rule PowerPoint was measured to follow, and how to undo it.
struct Rule {
    decision: &'static str,
    undo: fn(&mut TableMeasurer),
}

const RULES: [Rule; 4] = [
    Rule {
        decision: "missing-face-calibri-2026-12-02",
        undo: |m| m.missing_face = MissingFace::Heuristic,
    },
    Rule {
        decision: "R2b glyph-fallback",
        undo: |m| m.glyph_fallback = None,
    },
    Rule {
        decision: "named-weights-2026-12-03",
        undo: |m| m.named_cuts = NamedCuts::Peeled,
    },
    Rule {
        decision: "synthetic-bold-2026-12-03",
        undo: |m| m.bold_without_cut = BoldWithoutCut::Legacy,
    },
];

/// Where an element or body is: `"slide N key"`, the field cut off.
fn element_at(at: &str) -> String {
    at.split(' ').take(3).collect::<Vec<_>>().join(" ")
}

/// A deck's slide bodies by `"slide N key"`.
fn bodies(text: &J) -> BTreeMap<String, J> {
    let mut out = BTreeMap::new();
    for slide in text["slides"].as_array().into_iter().flatten() {
        for (key, body) in slide["bodies"].as_object().into_iter().flatten() {
            out.insert(format!("slide {} {key}", slide["number"]), body.clone());
        }
    }
    out
}

/// Decisions by `"slide N key"`.
type Attributed = BTreeMap<String, BTreeSet<String>>;

fn note(out: &mut Attributed, at: &str, decision: &str) {
    out.entry(element_at(at)).or_default().insert(decision.to_owned());
}

/// The decisions each difference of `deck` from the frozen `python_models` and `python_texts`
/// follows, by `"slide N key"`; a key no decision explains is left out.
#[must_use]
pub fn attribute_deck(
    deck: &Deck,
    python_models: Option<&J>,
    python_texts: Option<&J>,
    models_known: &[Known],
    texts_known: &[Known],
) -> Attributed {
    let mut out = Attributed::new();
    let orphans = python_models.map_or_else(BTreeSet::new, |py| attribute_models(deck, py, models_known, &mut out));
    if let Some(py) = python_texts {
        attribute_texts(deck, py, texts_known, &orphans, &mut out);
    }
    out
}

/// The model's differences attributed into `out`; the placeholders no layout placeholder
/// matches, by `"slide N key"`.
fn attribute_models(deck: &Deck, py: &J, known: &[Known], out: &mut Attributed) -> BTreeSet<String> {
    let mut orphans = BTreeSet::new();
    let Ok(rs) = model_json(deck) else {
        return orphans;
    };
    let c = compare_models(py, &rs, known);
    for (at, decision) in &c.known_at {
        note(out, at, decision);
    }
    let mut fields: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (field, at, ..) in &c.differences {
        fields.entry(element_at(at)).or_default().push(field.clone());
    }
    let elements = rust_elements(&rs);
    for (at, fields) in fields {
        let faces = fields
            .iter()
            .all(|f| f.ends_with("font_family_ea") || f.ends_with("font_family_cs"));
        let orphan = elements.get(&at).is_some_and(|e| {
            e.get("placeholder")
                .and_then(J::as_array)
                .is_some_and(|p| p.iter().any(|v| !v.is_null()))
                && e.get("chain").and_then(|c| c.get(0)).is_none_or(J::is_null)
        });
        if faces {
            note(out, &at, "R2b glyph-fallback");
        } else if orphan {
            note(out, &at, "orphan-placeholder-text-2026-12-02");
            orphans.insert(at);
        }
    }
    orphans
}

/// The text layout's differences attributed into `out`: an orphan placeholder's body to its
/// decision, the rest by the smallest set of measuring rules whose undoing makes it equal.
fn attribute_texts(deck: &Deck, py: &J, known: &[Known], orphans: &BTreeSet<String>, out: &mut Attributed) {
    let base = deck_measure(deck);
    let Ok(rs) = deck_json_with(deck, &base) else {
        return;
    };
    let c = compare_texts(py, &rs, known);
    for (at, decision) in &c.known_at {
        note(out, at, decision);
    }
    let python = bodies(py);
    let mut open: BTreeSet<String> = c.differences.iter().map(|(_, at, ..)| element_at(at)).collect();
    for at in open.intersection(orphans) {
        note(out, at, "orphan-placeholder-text-2026-12-02");
    }
    open.retain(|at| !orphans.contains(at));
    // the smallest sets of rules undone first
    let mut sets: Vec<u32> = (1..(1u32 << RULES.len())).collect();
    sets.sort_by_key(|s| s.count_ones());
    for set in sets {
        if open.is_empty() {
            break;
        }
        let mut measure = base.clone();
        let mut names = Vec::new();
        for (i, rule) in RULES.iter().enumerate() {
            if set & (1 << i) != 0 {
                (rule.undo)(&mut measure);
                names.push(rule.decision);
            }
        }
        let Ok(undone) = deck_json_with(deck, &measure) else {
            continue;
        };
        let undone = bodies(&undone);
        let equal: Vec<String> = open
            .iter()
            .filter(|at| {
                python
                    .get(*at)
                    .is_some_and(|p| undone.get(*at).is_some_and(|r| same_body(p, r)))
            })
            .cloned()
            .collect();
        for at in equal {
            for name in &names {
                note(out, &at, name);
            }
            open.remove(&at);
        }
    }
}

/// The table and diagram units of `deck` whose drawing differs from 0.3.10's (`python`, each slide's SVG
/// fingerprinted) attributed into `out`, as `"slide N key"`: the smallest set of measuring
/// rules whose undoing makes the unit equal, with R2b's glyph fallback where the units are
/// equal only with each run's font stack cut to its first face. A unit nothing explains is
/// left out.
pub fn attribute_drawn(deck: &Deck, python: &[String], painting: &[SvgKnown], out: &mut Attributed) {
    let tables = drawn_keys(deck);
    let python: Vec<_> = python.iter().map(|svg| units(svg).unwrap_or_default()).collect();
    let base = SlideFonts::of_deck(deck, repo_office());
    let drawn = |fonts: &SlideFonts| -> Vec<crate::slides_svg::Units> {
        deck.slides()
            .iter()
            .map(|entry| {
                render_slide(deck, entry, fonts, &RenderOptions::at(CLOCK))
                    .ok()
                    .flatten()
                    .and_then(|s| units(&fingerprinted(&s.svg)).ok())
                    .unwrap_or_default()
            })
            .collect()
    };
    let rust = drawn(&base);
    let mut open: BTreeSet<(usize, String)> = BTreeSet::new();
    for (index, keys) in tables.iter().enumerate() {
        for key in keys {
            let (p, r) = (
                python.get(index).and_then(|u| u.get(key)),
                rust.get(index).and_then(|u| u.get(key)),
            );
            if let (Some(p), Some(r)) = (p, r) {
                if !same_unit(painting, p, r) {
                    open.insert((index, key.clone()));
                }
            }
        }
    }
    // no rule undone first, then the smallest sets
    let mut sets: Vec<u32> = (0..(1u32 << RULES.len())).collect();
    sets.sort_by_key(|s| s.count_ones());
    for set in sets {
        if open.is_empty() {
            break;
        }
        let mut fonts = base.clone();
        let mut names = Vec::new();
        for (i, rule) in RULES.iter().enumerate() {
            if set & (1 << i) != 0 {
                (rule.undo)(&mut fonts.measure);
                names.push(rule.decision);
            }
        }
        let undone = if set == 0 { rust.clone() } else { drawn(&fonts) };
        let settled: Vec<(usize, String, bool)> = open
            .iter()
            .filter_map(|(index, key)| {
                let p = python.get(*index)?.get(key)?;
                let r = undone.get(*index)?.get(key)?;
                if set != 0 && same_unit(painting, p, r) {
                    Some((*index, key.clone(), false))
                } else {
                    same_unit(painting, &first_faces(p), &first_faces(r)).then(|| (*index, key.clone(), true))
                }
            })
            .collect();
        for (index, key, faces) in settled {
            let at = format!("slide {} {key}", index + 1);
            for name in &names {
                note(out, &at, name);
            }
            if faces {
                note(out, &at, "R2b glyph-fallback");
            }
            open.remove(&(index, key));
        }
    }
}

/// `unit` with each `font-family` cut to its first face.
fn first_faces(unit: &str) -> String {
    let mut out = String::with_capacity(unit.len());
    let mut rest = unit;
    while let Some(at) = rest.find("font-family=\"") {
        let (head, tail) = rest.split_at(at + 13);
        out.push_str(head);
        let end = tail.find('"').unwrap_or(tail.len());
        let value = &tail[..end];
        out.push_str(value.split(", ").next().unwrap_or(value));
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// Two bodies compared as the text differential compares them.
fn same_body(python: &J, rust: &J) -> bool {
    let wrap = |b: &J| json!({"slides": [{"number": 1, "bodies": {"b": b}}]});
    compare_texts(&wrap(python), &wrap(rust), &[]).differences.is_empty()
}

/// Rust's model elements by `"slide N key"`.
fn rust_elements(model: &J) -> BTreeMap<String, J> {
    let mut out = BTreeMap::new();
    for slide in model["slides"].as_array().into_iter().flatten() {
        for (key, e) in slide["elements"].as_object().into_iter().flatten() {
            out.insert(format!("slide {} {key}", slide["number"]), e.clone());
        }
    }
    out
}

/// Known differences of a corpus kept outside the repository: per deck, the decisions each
/// element or body follows (`--known-local FILE`, written by `slides-attribute`).
#[derive(Debug, Default, Clone)]
pub struct LocalKnown {
    /// By deck name, then `"slide N key"`.
    pub decks: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
}

impl LocalKnown {
    /// The entries of a file `slides-attribute` wrote: `[{deck, at, decision}]`.
    ///
    /// # Errors
    /// A file that cannot be read or is not such a list.
    pub fn read(path: &Path) -> Result<LocalKnown, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let entries: Vec<J> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let mut out = LocalKnown::default();
        for e in entries {
            let field = |k: &str| {
                e.get(k)
                    .and_then(J::as_str)
                    .map(str::to_owned)
                    .ok_or(format!("{k} missing in {e}"))
            };
            out.decks
                .entry(field("deck")?)
                .or_default()
                .entry(field("at")?)
                .or_default()
                .insert(field("decision")?);
        }
        Ok(out)
    }

    /// The entries as a file holds them.
    #[must_use]
    pub fn to_json(&self) -> J {
        let mut out = Vec::new();
        for (deck, entries) in &self.decks {
            for (at, decisions) in entries {
                for decision in decisions {
                    out.push(json!({"deck": deck, "at": at, "decision": decision}));
                }
            }
        }
        J::Array(out)
    }

    /// The decisions `"slide N key"` of `deck` follows, where it is listed.
    #[must_use]
    pub fn get(&self, deck: &str, at: &str) -> Option<&BTreeSet<String>> {
        self.decks.get(deck)?.get(&element_at(at))
    }
}

/// Each difference of deck `name` that `local` lists taken out of `differences` and counted
/// in `known` once per element or body, under its decisions (`local: ` and their names).
pub fn admit_local(
    local: &LocalKnown,
    name: &str,
    differences: &mut Vec<(String, String, J, J)>,
    known: &mut BTreeMap<String, usize>,
) {
    let mut admitted: BTreeMap<String, String> = BTreeMap::new();
    differences.retain(|(_, at, ..)| match local.get(name, at) {
        Some(decisions) => {
            let names: Vec<&str> = decisions.iter().map(String::as_str).collect();
            admitted.insert(element_at(at), format!("local: {}", names.join("+")));
            false
        }
        None => true,
    });
    for decision in admitted.into_values() {
        *known.entry(decision).or_default() += 1;
    }
}

/// The `--known-local FILE` an argument list names, read; exits with a message where it cannot
/// be read.
#[must_use]
pub fn local_from_args(args: &[String]) -> Option<LocalKnown> {
    let path = args
        .iter()
        .position(|a| a == "--known-local")
        .and_then(|i| args.get(i + 1))?;
    Some(LocalKnown::read(Path::new(path)).unwrap_or_else(|e| {
        eprintln!("{e}");
        std::process::exit(2);
    }))
}
