//! A picture fill's blip effects drawn as a picture's are (decision
//! picture-fill-effects-2026-12-09; powerpoint/observations/picture-effects-powerpoint.json):
//! the same filter on the fill's picture, stretched over the box or tiled.
#![allow(clippy::unwrap_used)]

use ooxml_drawingml::drawable::{BlipEffects, Fill, ImageTile};
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::fill::fill_attrs;
use ooxml_render::measure::TableMeasurer;
use ooxml_render::{Painter, POWERPOINT};
use std::sync::Arc;

/// A 2 x 2 opaque red PNG.
const RED: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0, 114, 182, 13,
    36, 0, 0, 0, 17, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 132, 25, 96, 12, 0, 71, 202, 7, 249, 103,
    89, 110, 183, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

fn picture(tile: Option<ImageTile>, effects: Option<BlipEffects>) -> Fill {
    Fill::Image {
        data: Arc::from(RED),
        mime: "image/png".to_owned(),
        tile,
        effects,
    }
}

/// The definitions `fill` declares over a 200 x 100 box, written out.
fn drawn(fill: &Fill) -> String {
    let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
    let mut painter = Painter::new(POWERPOINT, &measure, repo_office_tables());
    let attrs = fill_attrs(Some(fill), &mut painter, Some((0.0, 0.0, 200.0, 100.0)), None);
    assert_eq!(attrs.len(), 1);
    painter.defs.iter().map(|d| format!("{d:?}")).collect()
}

#[test]
fn a_picture_fill_draws_its_blip_effects() {
    let effects = BlipEffects {
        grayscale: true,
        alpha: Some(0.5),
        ..BlipEffects::default()
    };
    for tile in [
        None,
        Some(ImageTile {
            tx: 0.0,
            ty: 0.0,
            sx: 1.0,
            sy: 1.0,
            flip: "none".to_owned(),
            align: "tl".to_owned(),
        }),
    ] {
        let out = drawn(&picture(tile.clone(), Some(effects.clone())));
        for part in ["Filter", "FeColorMatrix", "FeFuncA", "\"0.5\"", "\"filter\""] {
            assert!(out.contains(part), "{part} in {out}");
        }
        // none: no filter
        assert!(!drawn(&picture(tile, None)).contains("Filter"));
    }
}

/// A blur on a picture stretched over its box is held to the page's pixels: the box's units
/// are its width across and its height down.
#[test]
fn a_stretched_picture_fill_s_blur_is_in_the_box_s_units() {
    let effects = BlipEffects {
        blur: Some((95250.0, false)),
        ..BlipEffects::default()
    };
    let out = drawn(&picture(None, Some(effects)));
    // 95250 EMU = 10 px at 96 dpi, the deviation half of it: 5 px over a 200 x 100 box
    assert!(out.contains("0.025 0.05"), "{out}");
}
