//! Owns: a shape's shadow and soft edge written into its properties (`spPr`, a group's
//! `grpSpPr`: [`set_effects`]), as PowerPoint writes them (observation
//! `shape-effects-2026-12-24`): the outer shadow and the soft edge of its `a:effectLst`
//! replaced, every other effect kept. A shape that states no list shows its theme style's
//! effects ([`Styled`]); once it states one it shows only that, so the first change copies the
//! theme's into it, `phClr` made the colour the shape's style gives it.
//!
//! Must not: find the style a shape follows (its caller does), or read a colour specification.

use crate::text_format::{colour_element, replace_choice};
use ooxml_colour::spec::ColourSpec;
use ooxml_colour::SourceColour;
use ooxml_schema::orders::{local::SHAPE_PROPERTIES, Steps};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{child, elements, local};
use ooxml_xml::{Element, Name};

/// The order of `a:effectLst`'s children (`CT_EffectList`).
const EFFECTS: Steps = &[
    &["blur"],
    &["fillOverlay"],
    &["glow"],
    &["innerShdw"],
    &["outerShdw"],
    &["prstShdw"],
    &["reflection"],
    &["softEdge"],
];
/// The shadows a shape drops: an outer one, or one of the old presets.
const SHADOWS: [&str; 2] = ["outerShdw", "prstShdw"];

/// An outer shadow.
#[derive(Debug, Clone, PartialEq)]
pub struct Shadow {
    /// Its colour, its alpha among the modifiers.
    pub colour: ColourSpec,
    /// Blur radius, EMU.
    pub blur: i64,
    /// Distance from the shape, EMU.
    pub distance: i64,
    /// Direction, clockwise from the right, 60,000ths of a degree.
    pub direction: i64,
}

/// What a shape's shadow becomes.
#[derive(Debug, Clone, PartialEq)]
pub enum ShadowChange {
    /// None, whatever its theme style has.
    None,
    /// Its theme style's again.
    Inherit,
    /// This one.
    Set(Shadow),
    /// This one, as another shape states it (an `a:outerShdw` or `a:prstShdw`).
    Stated(Element),
}

/// A shape's effects changed: each `None` leaves it as it is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectsChange {
    /// The shadow.
    pub shadow: Option<ShadowChange>,
    /// The soft edge's radius, EMU; 0 takes it off.
    pub soft_edge: Option<i64>,
}

/// The theme effects a shape shows while it states none of its own.
#[derive(Debug, Clone, Copy)]
pub struct Styled<'a> {
    /// The theme's `a:effectStyle` its `a:effectRef` names.
    pub style: &'a Element,
    /// The reference's colour, which `phClr` stands for.
    pub colour: Option<&'a SourceColour>,
}

/// The shape's effects are an `a:effectDag`, which has no shadow or soft edge to replace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectGraph;

/// `properties` with its effects changed by `change`, over `styled`'s where it states none.
///
/// # Errors
/// [`EffectGraph`], nothing changed.
pub fn set_effects(
    properties: &mut Owned,
    a: &Name,
    change: &EffectsChange,
    styled: Option<Styled<'_>>,
) -> Result<(), EffectGraph> {
    if properties.place("effectDag").is_some() {
        return Err(EffectGraph);
    }
    let theme = || styled.map_or_else(Vec::new, |s| theme_effects(s, a));
    match &change.shadow {
        None => {}
        Some(ShadowChange::Set(shadow)) => {
            let new = shadow_element(a, shadow);
            replace_choice(own_list(properties, a, theme), &SHADOWS, Some(new), EFFECTS);
        }
        Some(ShadowChange::Stated(shadow)) => {
            let new = Owned::open(shadow);
            replace_choice(own_list(properties, a, theme), &SHADOWS, Some(new), EFFECTS);
        }
        Some(ShadowChange::None) => {
            let stated = properties.place("effectLst").is_some();
            if stated || theme().iter().any(is_shadow) {
                replace_choice(own_list(properties, a, theme), &SHADOWS, None, EFFECTS);
            }
        }
        Some(ShadowChange::Inherit) => {
            if let Some(list) = properties.child("effectLst") {
                replace_choice(list, &SHADOWS, None, EFFECTS);
                if list.elements().is_empty() {
                    replace_choice(properties, &["effectLst"], None, SHAPE_PROPERTIES);
                } else if let Some(shadow) = theme().into_iter().find(is_shadow) {
                    list.insert_ordered(Some(EFFECTS), shadow);
                }
            }
        }
    }
    if let Some(radius) = change.soft_edge {
        let has = match properties.read_child("effectLst") {
            Some(list) => child(&list, "softEdge").is_some(),
            None => theme().iter().any(|e| e.local() == "softEdge"),
        };
        if radius > 0 || has {
            let new = (radius > 0).then(|| Owned::like(a, "softEdge").with_attr("rad", &radius.to_string()));
            replace_choice(own_list(properties, a, theme), &["softEdge"], new, EFFECTS);
        }
    }
    Ok(())
}

fn is_shadow(effect: &Owned) -> bool {
    SHADOWS.contains(&effect.local())
}

/// The properties' own `a:effectLst`, made of the theme's effects where there is none.
fn own_list<'o>(properties: &'o mut Owned, a: &Name, theme: impl FnOnce() -> Vec<Owned>) -> &'o mut Owned {
    properties.child_or_insert("effectLst", Some(SHAPE_PROPERTIES), || {
        theme().into_iter().fold(Owned::like(a, "effectLst"), Owned::with)
    })
}

/// `a:outerShdw` as PowerPoint writes a preset's.
fn shadow_element(a: &Name, shadow: &Shadow) -> Owned {
    Owned::like(a, "outerShdw")
        .with_attr("blurRad", &shadow.blur.to_string())
        .with_attr("dist", &shadow.distance.to_string())
        .with_attr("dir", &shadow.direction.to_string())
        .with_attr("algn", "ctr")
        .with_attr("rotWithShape", "0")
        .with(colour_element(a, &shadow.colour))
}

/// The style's effects as a shape states them; one in a `phClr` the style gives no colour,
/// which is not drawn, left out.
fn theme_effects(styled: Styled<'_>, a: &Name) -> Vec<Owned> {
    let list = child(styled.style, "effectLst");
    list.into_iter()
        .flat_map(elements)
        .filter_map(|effect| stated(effect, a, styled.colour))
        .collect()
}

/// `element` named like `a`, each `phClr` in it made `colour` with the placeholder's own
/// transforms after the colour's.
fn stated(element: &Element, a: &Name, colour: Option<&SourceColour>) -> Option<Owned> {
    let placeholder = local(element) == "schemeClr" && element.attribute(None, "val") == Some("phClr");
    let mut out = if placeholder {
        colour_of(colour?, a)
    } else {
        let mut out = Owned::like(a, local(element));
        for attribute in element.attributes() {
            out.set_attr(attribute.name.local(), &attribute.value);
        }
        out
    };
    for inner in elements(element) {
        out.push(stated(inner, a, colour)?);
    }
    Some(out)
}

/// A colour as the reader read it, written again: a scheme colour stays one.
fn colour_of(colour: &SourceColour, a: &Name) -> Owned {
    let mut out = match colour {
        SourceColour::Srgb { hex, .. } => Owned::like(a, "srgbClr").with_attr("val", hex),
        SourceColour::Scheme { slot, .. } => Owned::like(a, "schemeClr").with_attr("val", slot),
        SourceColour::System { value, last, .. } => {
            let mut out = Owned::like(a, "sysClr").with_attr("val", value);
            if let Some(last) = last {
                out.set_attr("lastClr", last);
            }
            out
        }
    };
    for transform in colour.transforms() {
        let mut made = Owned::like(a, transform.kind.name());
        if !transform.kind.valueless() {
            #[allow(clippy::cast_possible_truncation, reason = "a transform's thousandths fit an i64")]
            let value = transform.value.round_ties_even() as i64;
            made.set_attr("val", &value.to_string());
        }
        out.push(made);
    }
    out
}

#[cfg(test)]
mod tests;
