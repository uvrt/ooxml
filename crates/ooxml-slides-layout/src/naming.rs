//! Owns: the theme name a resolved colour was chosen by, as pptx2svg 0.3.10's
//! `resolve/naming.py` gives it beside each hex in the agent view: a scheme colour as its
//! slot and transforms (`accent1`, `accent1 lumMod=75%`, `tx1 alpha=50%`); a `phClr` as the
//! style reference's colour it stands for, named so, with the `phClr`'s own transforms after
//! it (`accent1 shade=15%` under a theme line's bare `phClr`). A colour written as a hex, a
//! preset or a system colour has no name.
//!
//! A fill is named by the colour the agent view shows of it: a solid fill's colour, a
//! gradient's first stop that resolves, a pattern's foreground; a group fill by its group's.
//!
//! Must not: resolve a colour (the resolver does, beside this), or name a colour the
//! resolution did not choose.

use ooxml_base::pyfmt::general;
use ooxml_colour::SourceColour;
use ooxml_colour::{Transform, TransformKind};
use ooxml_drawingml::source::Fill;

/// Transforms written as a percentage (OOXML states them in 1/1000 percent).
const PERCENT: [TransformKind; 10] = [
    TransformKind::LumMod,
    TransformKind::LumOff,
    TransformKind::Tint,
    TransformKind::Shade,
    TransformKind::Alpha,
    TransformKind::AlphaMod,
    TransformKind::AlphaOff,
    TransformKind::SatMod,
    TransformKind::SatOff,
    TransformKind::HueMod,
];

/// The slot a style reference's colour stands in for.
const PLACEHOLDER: &str = "phClr";

/// `slot` and `transforms` as the agent view writes them: `accent1 lumMod=75% lumOff=25%`
/// (0.3.10's `describe`; a valueless transform is carried with 0: `inv=0`).
#[must_use]
pub fn describe(slot: &str, transforms: &[Transform]) -> String {
    let mut parts = vec![slot.to_owned()];
    for t in transforms {
        let name = t.kind.name();
        if PERCENT.contains(&t.kind) {
            parts.push(format!("{name}={}%", general(t.value / 1000.0, 6)));
        } else {
            parts.push(format!("{name}={}", general(t.value, 6)));
        }
    }
    parts.join(" ")
}

/// The name of `colour` as resolved with `reference` (the name of the style reference's
/// colour a `phClr` stands for): `None` for a colour no theme slot chose.
#[must_use]
pub fn colour_name(colour: &SourceColour, reference: Option<&str>) -> Option<String> {
    let SourceColour::Scheme { slot, transforms } = colour else {
        return None;
    };
    if slot != PLACEHOLDER {
        return Some(describe(slot, transforms));
    }
    let base = reference?;
    let extra = describe("", transforms);
    Some(format!("{base} {}", extra.trim()).trim().to_owned())
}

/// The name of the colour the agent view shows of `fill`, resolved with `reference` (the
/// name of the style reference's colour) inside a group filled as `group` (its name).
#[must_use]
pub fn fill_name(fill: &Fill, reference: Option<&str>, group: Option<&str>) -> Option<String> {
    match fill {
        Fill::Solid(colour) => colour_name(colour, reference),
        Fill::Gradient(gradient) => gradient
            .stops
            .iter()
            .find(|s| resolves(&s.colour, reference))
            .and_then(|s| colour_name(&s.colour, reference)),
        Fill::Pattern(pattern) => pattern.foreground.as_ref().and_then(|c| colour_name(c, reference)),
        Fill::Group => group.map(str::to_owned),
        Fill::None | Fill::Image(_) => None,
    }
}

/// Whether `colour` resolves at all with `reference`: a `phClr` needs a reference.
fn resolves(colour: &SourceColour, reference: Option<&str>) -> bool {
    match colour {
        SourceColour::Scheme { slot, .. } if slot == PLACEHOLDER => reference.is_some(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::{colour_name, describe};
    use ooxml_colour::SourceColour;
    use ooxml_colour::{Transform, TransformKind};

    fn scheme(slot: &str, transforms: &[(TransformKind, f64)]) -> SourceColour {
        SourceColour::Scheme {
            slot: slot.into(),
            transforms: transforms
                .iter()
                .map(|&(kind, value)| Transform { kind, value })
                .collect(),
        }
    }

    #[test]
    fn a_scheme_colour_is_named_by_its_slot_and_transforms() {
        let c = scheme(
            "accent1",
            &[(TransformKind::LumMod, 75000.0), (TransformKind::LumOff, 25000.0)],
        );
        assert_eq!(colour_name(&c, None).as_deref(), Some("accent1 lumMod=75% lumOff=25%"));
        assert_eq!(describe("tx1", &[]), "tx1");
        let odd = [
            Transform {
                kind: TransformKind::HueOff,
                value: 60000.0,
            },
            Transform {
                kind: TransformKind::Inv,
                value: 0.0,
            },
            Transform {
                kind: TransformKind::Tint,
                value: 12345.0,
            },
        ];
        assert_eq!(describe("bg1", &odd), "bg1 hueOff=60000 inv=0 tint=12.345%");
    }

    #[test]
    fn a_placeholder_colour_takes_its_references_name() {
        let ph = scheme("phClr", &[(TransformKind::Shade, 95000.0)]);
        assert_eq!(
            colour_name(&ph, Some("accent1 shade=15%")).as_deref(),
            Some("accent1 shade=15% shade=95%")
        );
        assert_eq!(
            colour_name(&scheme("phClr", &[]), Some("accent2")).as_deref(),
            Some("accent2")
        );
        assert_eq!(colour_name(&ph, None), None);
        let hex = SourceColour::Srgb {
            hex: "FF0000".into(),
            transforms: Vec::new(),
            linear: None,
        };
        assert_eq!(colour_name(&hex, None), None);
    }
}
