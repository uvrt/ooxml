//! Owns: reading `data/table-styles.tsv`, the built-in styles as PowerPoint draws them (the
//! module's docs say where they come from), into the model: a measured style's regions (each
//! fill, text colour, bold and lines, colours compact as `slot` or `slot/transform`, widths in
//! points), and a themed style read from its family's `a:tblStyle` children with its accent.
//!
//! Must not: hold a style's name (`names`), or any data but the file's.

use super::{Border, Borders, Region, RegionStyle, RegionText, TableStyle};
use crate::read::table_style::table_style;
use crate::source::{Fill, Outline};
use ooxml_colour::{SourceColour, Transform, TransformKind};
use std::collections::HashMap;

const DATA: &str = include_str!("../../data/table-styles.tsv");

/// Every built-in style the file holds, by its GUID upper-cased, named by `name`.
pub(super) fn styles(name: impl Fn(&str) -> Option<&'static str>) -> HashMap<String, TableStyle> {
    let mut out = HashMap::new();
    let mut families: HashMap<&str, &str> = HashMap::new();
    let mut themed = Vec::new();
    let mut current: Option<TableStyle> = None;
    let finish = |style: Option<TableStyle>, out: &mut HashMap<String, TableStyle>| {
        if let Some(style) = style {
            out.insert(style.id.to_uppercase(), style);
        }
    };
    for line in DATA.lines().filter(|l| !l.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["style", id] => {
                finish(current.take(), &mut out);
                current = Some(TableStyle {
                    id: (*id).to_owned(),
                    name: name(id).map(str::to_owned),
                    background: None,
                    regions: Default::default(),
                });
            }
            ["region", region, fill, text, bold, borders] => {
                let slot = Region::from_local(region)
                    .zip(current.as_mut())
                    .and_then(|(region, style)| style.regions.get_mut(region.rank()));
                if let Some(slot) = slot {
                    *slot = Some(measured(fill, text, *bold == "1", borders));
                }
            }
            ["themed", id, family, accent] => themed.push((*id, *family, *accent)),
            ["family", family, xml] => {
                families.insert(family, xml);
            }
            _ => {}
        }
    }
    finish(current, &mut out);
    for (id, family, accent) in themed {
        let Some(xml) = families.get(family) else {
            continue;
        };
        let Some(style) = themed_style(id, name(id).unwrap_or_default(), &xml.replace("{accent}", accent)) else {
            continue;
        };
        out.insert(id.to_uppercase(), style);
    }
    out
}

/// A themed style: its family's `a:tblStyle` children, read as a deck's style is.
fn themed_style(id: &str, name: &str, children: &str) -> Option<TableStyle> {
    let xml = format!(
        r#"<a:tblStyle xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" styleId="{id}" styleName="{name}">{children}</a:tblStyle>"#
    );
    let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).ok()?;
    table_style(tree.root())
}

/// A measured region: a solid fill, text colour and bold, solid lines.
fn measured(fill: &str, text: &str, bold: bool, borders: &str) -> RegionStyle {
    let stated = |v: &str| (v != "-").then(|| scheme_colour(v));
    let mut lines = Borders::default();
    for spec in borders.split(',').filter(|s| *s != "-") {
        let Some((side, line)) = spec.split_once('=') else {
            continue;
        };
        let Some((points, colour)) = line.split_once(':') else {
            continue;
        };
        let line = points.parse::<f64>().ok().map(|points| {
            Border::Line(Box::new(Outline {
                width: Some(points * 12_700.0),
                fill: Some(Fill::Solid(scheme_colour(colour))),
                ..Outline::default()
            }))
        });
        match side {
            "left" => lines.left = line,
            "right" => lines.right = line,
            "top" => lines.top = line,
            "bottom" => lines.bottom = line,
            "insideH" => lines.inside_h = line,
            "insideV" => lines.inside_v = line,
            _ => {}
        }
    }
    let colour = stated(text);
    RegionStyle {
        fill: stated(fill).map(Fill::Solid),
        fill_ref: None,
        text: (colour.is_some() || bold).then(|| RegionText {
            bold: bold.then_some(true),
            colour,
            ..RegionText::default()
        }),
        borders: lines,
    }
}

/// A compact colour (`slot` or `slot/transform`, `accent1/tint40`) as a scheme colour, each
/// transform's value in thousandths of a percent.
pub(super) fn scheme_colour(spec: &str) -> SourceColour {
    let mut parts = spec.split('/');
    let slot = parts.next().unwrap_or_default().to_owned();
    let transforms = parts
        .filter_map(|part| {
            let digits = part.find(|c: char| c.is_ascii_digit())?;
            let (name, value) = part.split_at(digits);
            Some(Transform {
                kind: TransformKind::from_name(name)?,
                value: value.parse::<f64>().ok()? * 1000.0,
            })
        })
        .collect();
    SourceColour::Scheme { slot, transforms }
}
