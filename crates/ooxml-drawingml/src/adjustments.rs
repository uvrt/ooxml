//! Owns: what a preset geometry's adjustments mean, worked out from its guides ([`crate::presets`]):
//! which are angles ([`is_angle`]), the range the preset pins one to at a shape's size
//! ([`range`]), and those a shape's geometry states ([`stated`]).
//!
//! Must not: list presets or adjustments by hand, or write a geometry ([`crate::shape_props`]).

use crate::guides::{builtin_variables, evaluate_formula, resolve_value};
use crate::presets::{preset, Preset};
use crate::shape_props::literal;
use ooxml_base::pystr::py_split;
use ooxml_xml::view::{attr, child, children};
use ooxml_xml::Element;
use std::collections::HashSet;

/// Whether `adjustment` of `preset` is an angle, in 1/60000 degree: its value reaches a sine,
/// cosine or tangent, or an arc's start or swing, without being scaled by a length. The guides
/// are followed in order: a later one may take an earlier one's name (`gear6`'s `a1`).
#[must_use]
pub fn is_angle(preset: &Preset, adjustment: &str) -> bool {
    let mut carry = HashSet::from([adjustment]);
    for (name, formula) in &preset.guides {
        let tokens = py_split(formula);
        let (operator, operands) = tokens.split_first().map_or(("", &[][..]), |(o, rest)| (*o, rest));
        let held = |i: usize| operands.get(i).is_some_and(|t| carry.contains(t));
        let sign = |i: usize| matches!(operands.get(i), Some(&("1" | "-1")));
        let carried = match operator {
            "sin" | "cos" | "tan" if held(1) => return true,
            "val" | "abs" | "pin" | "min" | "max" | "+-" | "?:" => (0..3).any(held),
            "*/" => held(0) && sign(1) && sign(2),
            _ => false,
        };
        if carried {
            carry.insert(name);
        } else {
            carry.remove(name.as_str());
        }
    }
    let arcs = preset
        .paths
        .iter()
        .flat_map(|p| &p.commands)
        .filter(|c| c.letter == 'A');
    // an arc's radii, then its start and swing
    arcs.flat_map(|c| c.operands.iter().skip(2))
        .any(|o| carry.contains(o.as_str()))
}

/// The least and the most `adjustment` of `preset` takes in a `width` x `height` shape whose
/// adjustments are `values` (every one of the preset's): the bounds its guides pin it to;
/// `None` where they do not pin it.
#[must_use]
pub fn range(
    preset: &Preset,
    adjustment: &str,
    values: &[(String, i64)],
    (width, height): (f64, f64),
) -> Option<(f64, f64)> {
    let mut variables = builtin_variables(width, height);
    #[allow(clippy::cast_precision_loss, reason = "an adjustment is far below 2^52")]
    variables.extend(values.iter().map(|(n, v)| (n.clone(), *v as f64)));
    for (name, formula) in &preset.guides {
        if let ["pin", least, value, most] = py_split(formula).as_slice() {
            if *value == adjustment {
                return Some((resolve_value(least, &variables), resolve_value(most, &variables)));
            }
        }
        let value = evaluate_formula(formula, &variables, true);
        variables.insert(name.clone(), value);
    }
    None
}

/// The adjustments a shape's `a:prstGeom` states as `val N`, in its order.
#[must_use]
pub fn stated(geometry: &Element) -> Vec<(String, i64)> {
    let Some(list) = child(geometry, "avLst") else {
        return Vec::new();
    };
    children(list, "gd")
        .filter_map(|gd| Some((attr(gd, "name")?.to_owned(), literal(attr(gd, "fmla")?)?)))
        .collect()
}

/// Whether `adjustment` of the preset named `name` is an angle ([`is_angle`]).
#[must_use]
pub fn is_angle_of(name: &str, adjustment: &str) -> bool {
    preset(name).is_some_and(|p| is_angle(p, adjustment))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::presets::presets;

    #[test]
    fn the_angles_are_found_in_the_guides() {
        let mut found = Vec::new();
        for preset in presets() {
            for (name, default) in &preset.adjustments {
                let angle = is_angle(preset, name);
                if angle {
                    found.push(format!("{} {name}", preset.name));
                }
                // a second way to tell them: only an angle's default or bound is over 200,000
                let values: Vec<(String, i64)> =
                    preset.adjustments.iter().map(|(n, v)| (n.clone(), *v as i64)).collect();
                let most = range(preset, name, &values, (100.0, 100.0)).map_or(0.0, |(_, most)| most);
                assert_eq!(angle, default.abs().max(most) > 200_000.0, "{} {name}", preset.name);
            }
        }
        found.sort();
        assert_eq!(
            found,
            [
                "arc adj1",
                "arc adj2",
                "blockArc adj1",
                "blockArc adj2",
                "chord adj1",
                "chord adj2",
                "circularArrow adj2",
                "circularArrow adj3",
                "circularArrow adj4",
                "leftCircularArrow adj2",
                "leftCircularArrow adj3",
                "leftCircularArrow adj4",
                "leftRightCircularArrow adj2",
                "leftRightCircularArrow adj3",
                "leftRightCircularArrow adj4",
                "mathNotEqual adj2",
                "pie adj1",
                "pie adj2",
            ]
        );
    }

    #[test]
    fn a_range_is_the_guides_own_at_the_shapes_size() {
        let of = |name: &str, adjustment: &str, size| {
            let preset = preset(name).unwrap();
            let values: Vec<(String, i64)> = preset.adjustments.iter().map(|(n, v)| (n.clone(), *v as i64)).collect();
            range(preset, adjustment, &values, size)
        };
        assert_eq!(of("roundRect", "adj", (200.0, 100.0)), Some((0.0, 50_000.0)));
        assert_eq!(of("rightArrow", "adj2", (200.0, 100.0)), Some((0.0, 200_000.0)));
        assert_eq!(of("arc", "adj2", (200.0, 100.0)), Some((0.0, 21_599_999.0)));
        // gear9's own a1 is an angle later on: the bound is read where the guide stands
        assert_eq!(of("gear9", "adj1", (200.0, 100.0)), Some((0.0, 20_000.0)));
        assert_eq!(of("wedgeRectCallout", "adj1", (200.0, 100.0)), None);
    }
}
