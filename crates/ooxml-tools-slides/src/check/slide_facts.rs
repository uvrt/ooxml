//! Owns: `check`'s `facts` (pptx-agent 0.1's `slide_facts_json`): per slide, with
//! `include: ["facts"]` its problem facts (0.1's `design.slide_facts`) -- the colours its
//! shapes state that are not theme colours, with their shapes (`non_theme_colors`), its
//! text in faces the slide types off the theme (`non_theme_fonts`:
//! [`crate::checks::typefaces`]), and
//! the wrap margin of every title and of every text close to wrapping (`wrap_margins`) --
//! and always its design facts in brief (0.1's `_compact_design`: the headline of each
//! kind; `ppt_design_facts` has the detail).
//!
//! Must not: measure (the design facts' leaves and the slide's fits are measured where
//! `ppt_design_facts` and the checks measure them).

use crate::checks::typefaces::{slide_typefaces, typefaces_json, PER_SLIDE};
use crate::checks::Measuring;
use crate::checks::{broken_json, slide_fits};
use crate::read::design_facts::whole_slide;
use ooxml_base::pyfmt::round2;
use ooxml_slides::{Deck, SlidesError, EMU_PER_POINT};
use ooxml_slides_layout::facts::Leaf;
use serde_json::{Map, Value};

/// The facts of slides `ids` (those the deck still has), in their order: each its problem
/// facts where `problems`, and its design facts in brief.
///
/// # Errors
/// Where a part cannot be read.
pub fn slide_facts(
    deck: &Deck,
    ids: &[u32],
    measuring: Measuring<'_>,
    problems: bool,
) -> Result<Vec<Value>, SlidesError> {
    let mut out = Vec::new();
    for entry in ids.iter().filter_map(|id| deck.slide(*id)) {
        let (leaves, design) = whole_slide(deck, entry, measuring)?;
        let mut facts = Map::new();
        facts.insert("slide".into(), Value::from(format!("s:{}", entry.id)));
        if problems {
            facts.insert("non_theme_colors".into(), non_theme_colours(&leaves));
            let (fonts, left_out) = typefaces_json(&slide_typefaces(deck, measuring.office, entry), PER_SLIDE);
            facts.insert("non_theme_fonts".into(), Value::from(fonts));
            if left_out > 0 {
                facts.insert("non_theme_fonts_left_out".into(), Value::from(left_out));
            }
            let fits = slide_fits(deck, entry, measuring);
            let wrap: Vec<Value> = leaves
                .iter()
                .filter_map(|leaf| {
                    let (_, fit) = fits.iter().find(|(path, _)| *path == leaf.item.path)?;
                    let near = fit.near_wrap();
                    (leaf.title || near).then(|| {
                        let mut entry = Map::new();
                        entry.insert("shape".into(), Value::from(leaf.id.as_str()));
                        entry.insert("title".into(), Value::from(leaf.title));
                        #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
                        let margin = fit
                            .margin_to_wrap
                            .map_or(Value::Null, |m| Value::from(round2(m as f64 / EMU_PER_POINT)));
                        entry.insert("margin".into(), margin);
                        entry.insert("near_wrap".into(), Value::from(near));
                        entry.insert("lines".into(), Value::from(fit.lines.clone()));
                        if !fit.broken.is_empty() {
                            entry.insert("broken_word".into(), broken_json(&fit.broken));
                        }
                        Value::Object(entry)
                    })
                })
                .collect();
            facts.insert("wrap_margins".into(), Value::from(wrap));
        }
        facts.insert("design".into(), compact(&design));
        out.push(Value::Object(facts));
    }
    Ok(out)
}

/// A colour that is no theme colour, as one use lists it: the entry and the shapes using it.
struct Stated<'l> {
    text: &'l str,
    used: &'static str,
    entry: Map<String, Value>,
    shapes: Vec<&'l str>,
}

/// The fills, outlines and text colours the leaves state that are not theme colours, each
/// colour and use once with the shapes using it, in the order first met.
fn non_theme_colours(leaves: &[Leaf]) -> Value {
    let mut found: Vec<Stated<'_>> = Vec::new();
    for leaf in leaves {
        for (used, colour) in leaf.colours.iter().filter(|(_, c)| c.slot.is_none()) {
            let known = found
                .iter_mut()
                .find(|s| s.text == colour.text && s.used == used.name());
            let stated = match known {
                Some(stated) => stated,
                None => {
                    let mut entry = Map::new();
                    entry.insert("color".into(), Value::from(colour.text.as_str()));
                    entry.insert("hex".into(), colour.hex.clone().map_or(Value::Null, Value::from));
                    entry.insert("use".into(), Value::from(used.name()));
                    found.push(Stated {
                        text: &colour.text,
                        used: used.name(),
                        entry,
                        shapes: Vec::new(),
                    });
                    let Some(stated) = found.last_mut() else {
                        continue;
                    };
                    stated
                }
            };
            if !stated.shapes.contains(&leaf.id.as_str()) {
                stated.shapes.push(&leaf.id);
            }
        }
    }
    Value::from(
        found
            .into_iter()
            .map(|mut stated| {
                stated.entry.insert("shapes".into(), Value::from(stated.shapes));
                Value::Object(stated.entry)
            })
            .collect::<Vec<_>>(),
    )
}

/// The design facts a check carries (0.1's `_compact_design`), from `ppt_design_facts`'
/// reply of the whole slide.
fn compact(design: &Value) -> Value {
    let list = |value: Option<&Value>| value.and_then(Value::as_array).cloned().unwrap_or_default();
    let palette: Vec<Value> = list(design.pointer("/palette/families"))
        .iter()
        .map(|f| {
            let mut out = Map::new();
            for key in ["family", "accent", "count"] {
                out.insert(key.into(), f.get(key).cloned().unwrap_or(Value::Null));
            }
            if f.get("theme") == Some(&Value::Bool(false)) {
                out.insert("theme".into(), Value::Bool(false));
            }
            Value::Object(out)
        })
        .collect();
    let sets: Vec<Value> = list(design.pointer("/groups/sets"))
        .iter()
        .filter(|g| g.get("colour_coded") == Some(&Value::Bool(true)))
        .map(|g| {
            let mut out = Map::new();
            for key in ["preset", "count", "fills", "accent_hues"] {
                out.insert(key.into(), g.get(key).cloned().unwrap_or(Value::Null));
            }
            let shapes: Vec<Value> = list(g.get("shapes")).into_iter().take(8).collect();
            out.insert("shapes".into(), Value::from(shapes));
            let legend = match g.get("legend") {
                Some(Value::Object(legend)) => {
                    let mut brief = Map::new();
                    for key in ["covers", "misses"] {
                        brief.insert(key.into(), legend.get(key).cloned().unwrap_or(Value::Null));
                    }
                    Value::Object(brief)
                }
                _ => Value::Null,
            };
            out.insert("legend".into(), legend);
            Value::Object(out)
        })
        .collect();
    let mut out = Map::new();
    out.insert("palette".into(), Value::from(palette));
    out.insert("sets".into(), Value::from(sets));
    out.insert(
        "legends".into(),
        Value::from(list(design.pointer("/groups/legends")).len()),
    );
    out.insert("empty".into(), Value::from(list(design.pointer("/empty/regions"))));
    out.insert(
        "near_misses".into(),
        design
            .pointer("/alignment/near_misses_total")
            .cloned()
            .unwrap_or(Value::from(0)),
    );
    let sizes: Vec<Value> = list(design.get("text_sizes"))
        .iter()
        .filter_map(|s| s.get("size").cloned())
        .collect();
    out.insert("text_sizes".into(), Value::from(sizes));
    out.insert(
        "lines_over_text".into(),
        Value::from(list(design.get("lines_over_text"))),
    );
    Value::Object(out)
}
