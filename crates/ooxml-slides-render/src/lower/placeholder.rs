//! Owns: what PowerPoint draws for a picture it cannot display (decision
//! picture-placeholder-2026-12-05; measured in `observations/picture-budgets.json`): the frame
//! filled white inside a 1 pt grey border, a 14 x 16 pt icon (a red cross in a box) at the
//! frame's left + 7 pt, top + 7 pt, and one line of Segoe UI 10.5 pt, black, from the frame's
//! left + 27 pt with its baseline at the frame's top + 18.36 pt; the picture's outline over them.
//!
//! Must not: decide when a picture cannot be displayed (the lowering does), or read a part.
//!
//! Not measured, drawn as the frame is: a frame smaller than the text (the text is not
//! clipped), a frame of another geometry (drawn as its rectangle), a flipped frame (the
//! placeholder is not mirrored; the outline is), and the picture's effects (not drawn).

use ooxml_drawingml::drawable::{
    BodyProperties, Colour, CustomPath, Element, Fill, Geometry, Group, Meta, Outline, Paragraph, RunProperties, Shape,
    TextBody, TextRun, Transform,
};

/// One point, EMU.
const PT: f64 = 12_700.0;

/// The text, by the caller's language: measured in en-US and Dutch; any other language reads
/// en-US's.
#[must_use]
pub fn text(language: Option<&str>) -> &'static str {
    let primary = language
        .and_then(|l| l.split(['-', '_']).next())
        .map(str::to_ascii_lowercase);
    match primary.as_deref() {
        Some("nl") => "De afbeelding kan niet worden weergegeven.",
        _ => "The picture can't be displayed.",
    }
}

/// The icon, a cell a point: `g` grey (#808080), `s` silver (#C0C0C0), `k` black, `w` white,
/// `r` red (#FF0000).
const ICON: [&str; 16] = [
    "gggggggggggggg",
    "gwwwwwwwwwwwsk",
    "gwwwwwwwwwwwsk",
    "gwwwwwwwwwwwsk",
    "gwwwwwwwwwwwsk",
    "gwwwrrwwrrwwsk",
    "gwwwwrrrrwwwsk",
    "gwwwwwrrwwwwsk",
    "gwwwwrrrrwwwsk",
    "gwwwrrwwrrwwsk",
    "gwwwwwwwwwwwsk",
    "gwwwwwwwwwwwsk",
    "gwwwwwwwwwwwsk",
    "gwwwwwwwwwwwsk",
    "gssssssssssssk",
    "kkkkkkkkkkkkkk",
];

const ICON_COLOURS: [(char, &str); 5] = [
    ('w', "#ffffff"),
    ('g', "#808080"),
    ('s', "#c0c0c0"),
    ('k', "#000000"),
    ('r', "#ff0000"),
];

/// The border's grey, sRGB (PowerPoint's screen; its PDF says black).
const BORDER: &str = "#6d6d6d";

/// The text's origin from the frame's left, points.
const TEXT_LEFT: f64 = 27.0;
/// The text box's top inset, points: PowerPoint's baseline at the frame's top + 18.36 pt, less
/// the first baseline of Segoe UI 10.5 pt below a box's top as PowerPoint lays it out (10.22 pt,
/// by the face's ascender and descender).
const TEXT_TOP: f64 = 8.142;
/// The text's size, points.
const TEXT_SIZE: f64 = 10.5;

fn solid(hex: &str) -> Fill {
    Fill::Solid(Colour {
        hex: hex.to_owned(),
        alpha: 1.0,
    })
}

fn shape(transform: Transform, geometry: Geometry, fill: Option<Fill>, outline: Option<Outline>) -> Element {
    Element::Shape(Box::new(Shape {
        transform,
        geometry,
        fill,
        outline,
        ..Shape::default()
    }))
}

/// The icon's cells of colour `cell`, as one path in a space of a unit a point.
fn icon_path(cell: char) -> Option<CustomPath> {
    let mut commands = String::new();
    for (y, row) in ICON.iter().enumerate() {
        let mut x = 0;
        let cells: Vec<char> = row.chars().collect();
        while x < cells.len() {
            if cells.get(x) != Some(&cell) {
                x += 1;
                continue;
            }
            let start = x;
            while cells.get(x) == Some(&cell) {
                x += 1;
            }
            commands.push_str(&format!(
                "M {start} {y} L {x} {y} L {x} {} L {start} {} Z ",
                y + 1,
                y + 1
            ));
        }
    }
    (!commands.is_empty()).then(|| CustomPath {
        width: 14.0,
        height: 16.0,
        commands: commands.trim_end().to_owned(),
        ..CustomPath::default()
    })
}

/// The placeholder for a picture in `frame` (its geometry `geometry`, its outline `outline`),
/// its text in `language`, addressed as `meta`.
#[must_use]
pub fn placeholder(
    frame: &Transform,
    geometry: Option<Geometry>,
    outline: Option<Outline>,
    language: Option<&str>,
    meta: Meta,
) -> Element {
    let (w, h) = (frame.extent_width, frame.extent_height);
    let mut children = Vec::new();
    // the white frame and its border, the border's centre half a point inside the frame
    children.push(shape(
        Transform::of(PT / 2.0, PT / 2.0, (w - PT).max(0.0), (h - PT).max(0.0)),
        Geometry::default(),
        Some(solid("#ffffff")),
        Some(Outline::solid(
            PT,
            Colour {
                hex: BORDER.to_owned(),
                alpha: 1.0,
            },
        )),
    ));
    for (cell, hex) in ICON_COLOURS {
        if let Some(path) = icon_path(cell) {
            children.push(shape(
                Transform::of(7.0 * PT, 7.0 * PT, 14.0 * PT, 16.0 * PT),
                Geometry::Custom(vec![path]),
                Some(solid(hex)),
                None,
            ));
        }
    }
    children.push(Element::Shape(Box::new(Shape {
        transform: Transform::of(TEXT_LEFT * PT, 0.0, (w - TEXT_LEFT * PT).max(PT), h.max(PT)),
        geometry: Geometry::default(),
        text: Some(TextBody {
            paragraphs: vec![Paragraph {
                runs: vec![TextRun {
                    text: text(language).to_owned(),
                    properties: RunProperties {
                        font_size: Some(TEXT_SIZE),
                        font_family: Some("Segoe UI".to_owned()),
                        colour: Some(Colour {
                            hex: "#000000".to_owned(),
                            alpha: 1.0,
                        }),
                        ..RunProperties::default()
                    },
                }],
                ..Paragraph::default()
            }],
            properties: BodyProperties {
                margin_left: 0.0,
                margin_right: 0.0,
                margin_top: TEXT_TOP * PT,
                margin_bottom: 0.0,
                wrap: "none".to_owned(),
                ..BodyProperties::default()
            },
        }),
        ..Shape::default()
    })));
    if let Some(outline) = outline {
        children.push(shape(
            Transform {
                flip_h: frame.flip_h,
                flip_v: frame.flip_v,
                ..Transform::of(0.0, 0.0, w, h)
            },
            geometry.unwrap_or_default(),
            None,
            Some(outline),
        ));
    }
    Element::Group(Box::new(Group {
        transform: Transform {
            flip_h: false,
            flip_v: false,
            ..*frame
        },
        child_transform: Transform::of(0.0, 0.0, w, h),
        children,
        effects: None,
        meta,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_follows_the_language_and_reads_en_us_else() {
        assert_eq!(text(None), "The picture can't be displayed.");
        assert_eq!(text(Some("en-GB")), "The picture can't be displayed.");
        assert_eq!(text(Some("nl-NL")), "De afbeelding kan niet worden weergegeven.");
        assert_eq!(text(Some("NL")), "De afbeelding kan niet worden weergegeven.");
        assert_eq!(text(Some("fr-FR")), "The picture can't be displayed.");
    }

    #[test]
    fn the_icon_is_fourteen_by_sixteen_cells_each_drawn_once() {
        assert!(ICON.iter().all(|row| row.chars().count() == 14));
        let cells: usize = ICON_COLOURS
            .iter()
            .filter_map(|(c, _)| icon_path(*c))
            .map(|p| {
                // each run is a rectangle: its cells are its width
                p.commands
                    .split(" Z")
                    .filter(|r| !r.trim().is_empty())
                    .map(|r| {
                        let n: Vec<f64> = r.split_whitespace().filter_map(|t| t.parse().ok()).collect();
                        (n[2] - n[0]) as usize
                    })
                    .sum::<usize>()
            })
            .sum();
        assert_eq!(cells, 14 * 16);
    }
}
