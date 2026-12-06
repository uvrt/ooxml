//! Owns: every ECMA-376 preset geometry as data -- its adjustments with their defaults, its
//! guides in evaluation order, its paths as written and its text rectangle -- read once
//! from `data/presets.tsv`, which `data/generate.py` writes from ooxml-common's tables (one
//! source: the specification's `presetShapeDefinitions.xml`, compiled and pinned there) --
//! and its connection sites (`a:cxnLst`), from `data/sites.tsv`, which
//! `data/generate_sites.py` writes from pptx-agent 0.1's table of the same source; a site's
//! place for a shape's size and adjustments ([`connection_sites`]).
//!
//! Must not: evaluate or draw a preset (the guides evaluate with [`crate::guides`]; drawing
//! is phase P3c's), or hold a preset written by hand.

use crate::source::{SpecCommand, SpecPath};
use std::collections::HashMap;
use std::sync::OnceLock;

/// One preset geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct Preset {
    /// The preset's name (`ST_ShapeType`).
    pub name: String,
    /// `a:avLst`: adjustments and their defaults, in 1/1000 percent or 1/60000 degree.
    pub adjustments: Vec<(String, f64)>,
    /// `a:gdLst`: guides and their formulas, in evaluation order.
    pub guides: Vec<(String, String)>,
    /// `a:pathLst`: the paths as written.
    pub paths: Vec<SpecPath>,
    /// `a:rect`: `l`, `t`, `r`, `b` as guide names or literals.
    pub text_rect: [String; 4],
    /// `a:cxnLst`: each connection site's angle, `x` and `y` as guide names or literals, in
    /// `idx` order.
    pub sites: Vec<[String; 3]>,
}

struct Table {
    presets: Vec<Preset>,
    by_name: HashMap<String, usize>,
}

fn start(fields: &[&str]) -> Option<Preset> {
    let field = |i: usize| fields.get(i).map(|f| (*f).to_owned());
    Some(Preset {
        name: field(1)?,
        adjustments: Vec::new(),
        guides: Vec::new(),
        paths: Vec::new(),
        sites: Vec::new(),
        text_rect: [field(2)?, field(3)?, field(4)?, field(5)?],
    })
}

fn path(fields: &[&str]) -> Option<SpecPath> {
    let space = match fields.get(3)? {
        &"-" => None,
        written => {
            let (w, h) = written.split_once(' ')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        }
    };
    Some(SpecPath {
        fill: (*fields.get(1)?).to_owned(),
        stroke: *fields.get(2)? == "1",
        space,
        commands: Vec::new(),
    })
}

/// One record into the preset being read; `None` where the record is malformed.
fn record(presets: &mut Vec<Preset>, fields: &[&str]) -> Option<()> {
    if fields.first() == Some(&"preset") {
        presets.push(start(fields)?);
        return Some(());
    }
    let preset = presets.last_mut()?;
    let field = |i: usize| fields.get(i).map(|f| (*f).to_owned());
    match *fields.first()? {
        "adj" => preset.adjustments.push((field(1)?, field(2)?.parse().ok()?)),
        "gd" => preset.guides.push((field(1)?, field(2)?)),
        "path" => preset.paths.push(path(fields)?),
        "cmd" => preset.paths.last_mut()?.commands.push(SpecCommand {
            letter: field(1)?.chars().next()?,
            operands: fields.iter().skip(2).map(|f| (*f).to_owned()).collect(),
        }),
        _ => return None,
    }
    Some(())
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut presets = Vec::new();
        for line in include_str!("../data/presets.tsv").lines() {
            if line.starts_with('#') || line.is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            // The table is generated and checked; a malformed record would drop only itself,
            // and the crate's tests count every preset.
            let _ = record(&mut presets, &fields);
        }
        let by_name: HashMap<String, usize> = presets.iter().enumerate().map(|(i, p)| (p.name.clone(), i)).collect();
        let mut at = None;
        for line in include_str!("../data/sites.tsv").lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.as_slice() {
                ["preset", name] => at = by_name.get(*name).copied(),
                ["cxn", angle, x, y] => {
                    if let Some(preset) = at.and_then(|i| presets.get_mut(i)) {
                        preset
                            .sites
                            .push([(*angle).to_owned(), (*x).to_owned(), (*y).to_owned()]);
                    }
                }
                _ => {}
            }
        }
        Table { presets, by_name }
    })
}

/// Every preset, in the table's order.
pub fn presets() -> &'static [Preset] {
    &table().presets
}

/// The preset named `name` (`ST_ShapeType`, case as written).
pub fn preset(name: &str) -> Option<&'static Preset> {
    let table = table();
    table.by_name.get(name).and_then(|i| table.presets.get(*i))
}

/// Each connection site of the preset `name` in a `width` x `height` box with the
/// adjustments `given` (the rest at their defaults): `(angle, x, y)`, the angle a connector
/// leaves it at (1/60000 degree, clockwise from +x) and its place from the box's top-left
/// corner, before the shape's flips and rotation, in `idx` order (0.1's
/// `connection_sites`). Empty for a preset without sites, or none of that name.
#[must_use]
pub fn connection_sites(name: &str, width: f64, height: f64, given: &[(String, f64)]) -> Vec<(f64, f64, f64)> {
    let Some(preset) = preset(name).filter(|p| !p.sites.is_empty()) else {
        return Vec::new();
    };
    let adjustments = adjusted(preset, given);
    let variables = crate::guides::evaluate_guides(&[&adjustments, &preset.guides], width, height, true);
    let value = |token: &str| crate::guides::resolve_value(token, &variables);
    preset
        .sites
        .iter()
        .map(|[angle, x, y]| (value(angle), value(x), value(y)))
        .collect()
}

/// The adjustments of the preset `name`, those in `given` replaced, as guide formulas.
fn adjusted(preset: &Preset, given: &[(String, f64)]) -> Vec<(String, String)> {
    preset
        .adjustments
        .iter()
        .map(|(adjustment, default)| {
            let value = given
                .iter()
                .find(|(n, _)| n == adjustment)
                .map_or(*default, |(_, v)| *v);
            (adjustment.clone(), format!("val {value}"))
        })
        .collect()
}

/// The text rectangle (`a:rect`) of the preset `name` in a `width` x `height` box with the
/// adjustments `given` (the rest at their defaults): `[l, t, r, b]` from the box's top-left
/// corner. `None` for no preset of that name.
#[must_use]
pub fn text_rect(name: &str, width: f64, height: f64, given: &[(String, f64)]) -> Option<[f64; 4]> {
    let preset = preset(name)?;
    let adjustments = adjusted(preset, given);
    let variables = crate::guides::evaluate_guides(&[&adjustments, &preset.guides], width, height, true);
    let [l, t, r, b] = &preset.text_rect;
    let value = |token: &str| crate::guides::resolve_value(token, &variables);
    Some([value(l), value(t), value(r), value(b)])
}

/// Each connection site of a custom geometry in a `width` x `height` box (0.1's
/// `_custom_sites`): its `guides` (`a:avLst`, then `a:gdLst`: name and formula) evaluated in
/// order, then each site's angle, `x` and `y` (guide names or literals) read from them.
#[must_use]
pub fn custom_sites(
    guides: &[(String, String)],
    sites: &[[String; 3]],
    width: f64,
    height: f64,
) -> Vec<(f64, f64, f64)> {
    let variables = crate::guides::evaluate_guides(&[guides], width, height, true);
    let value = |token: &str| crate::guides::resolve_value(token, &variables);
    sites
        .iter()
        .map(|[angle, x, y]| (value(angle), value(x), value(y)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_the_schema_allows_is_there() {
        assert_eq!(presets().len(), 187);
        let rect = preset("roundRect").unwrap();
        assert_eq!(rect.adjustments, [("adj".to_owned(), 16667.0)]);
        assert!(!rect.paths.is_empty() && rect.paths.iter().all(|p| !p.commands.is_empty()));
        assert!(preset("noSuchPreset").is_none());
    }

    #[test]
    fn sites_are_placed_by_their_guides() {
        assert_eq!(presets().iter().filter(|p| !p.sites.is_empty()).count(), 174);
        let rect = connection_sites("rect", 200.0, 100.0, &[]);
        assert_eq!(
            rect,
            [
                (16_200_000.0, 100.0, 0.0),
                (10_800_000.0, 0.0, 50.0),
                (5_400_000.0, 100.0, 100.0),
                (0.0, 200.0, 50.0)
            ]
        );
        let corner = |given: &[(String, f64)]| connection_sites("roundRect", 200.0, 100.0, given);
        assert_eq!(corner(&[]), corner(&[("adj".into(), 16667.0)]));
        assert!(connection_sites("bentConnector3", 1.0, 1.0, &[]).is_empty());
    }

    /// pptx-agent 0.1.27's sites of every preset at made-up sizes and adjustments (recorded
    /// by ph4-t2/t3d/ref/ref_sites.py on macOS), at the precision a deck is written in: whole
    /// EMU, rounded half to even as a connector's frame is.
    ///
    /// Not to the last bit: the guides' `sin`, `cos`, `tan` and `at2` are the platform's
    /// libm, as 0.1's `math` functions are, and glibc and macOS differ in the last bit
    /// (`chord` gives 1638934.9999999998 on Linux, 1638935.0 on macOS). Rust and 0.1 call the
    /// same libm on each platform, so each writes what 0.1 writes there. A value that lies
    /// within a few units in the last place of a half EMU can round either way by platform
    /// (two of the 1,566 here, `blockArc`'s and `circularArrow`'s); those are held to a
    /// millionth of an EMU instead, and counted, so a new one shows.
    #[test]
    #[allow(clippy::unwrap_used, clippy::float_cmp)]
    fn sites_are_0_1s() {
        /// Python's `round` to a whole number: half to even.
        fn emu(value: f64) -> f64 {
            value.round_ties_even()
        }
        /// Whether `value` is not a half EMU exactly but within a millionth of one: rounding
        /// it depends on the platform's last bit.
        fn on_the_edge(value: f64) -> bool {
            let off = (value - value.floor() - 0.5).abs();
            off != 0.0 && off < 1e-6
        }
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!("../data/sites-0.1.json")).unwrap();
        assert_eq!(cases.len(), 174 * 3);
        let mut edges = 0;
        for case in cases {
            let name = case["preset"].as_str().unwrap();
            let given: Vec<(String, f64)> = case["given"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(n, v)| (n.clone(), v.as_f64().unwrap()))
                .collect();
            let sites = connection_sites(name, case["w"].as_f64().unwrap(), case["h"].as_f64().unwrap(), &given);
            let expected = case["sites"].as_array().unwrap();
            assert_eq!(sites.len(), expected.len(), "{name}");
            for (ours, theirs) in sites.iter().zip(expected) {
                for (a, b) in [ours.0, ours.1, ours.2].into_iter().zip(theirs.as_array().unwrap()) {
                    let b = b.as_f64().unwrap();
                    if on_the_edge(b) {
                        edges += 1;
                        assert!((a - b).abs() < 1e-6, "{name} {}: {a} against {b}", case["given"]);
                    } else {
                        assert_eq!(emu(a), emu(b), "{name} {}: {a} against {b}", case["given"]);
                    }
                }
            }
        }
        assert_eq!(edges, 2);
    }
}
