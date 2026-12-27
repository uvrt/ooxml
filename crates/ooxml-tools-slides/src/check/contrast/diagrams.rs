//! Owns: a SmartArt diagram's texts as contrast weighs them ([`low`]), from the drawing its file
//! stores: each held to the drawing's shapes that hold the centre of its text box, topmost first
//! (its own shape first of all), then to what is beneath the diagram. Alike ones are one entry.
//!
//! A diagram without a stored drawing is not weighed here: PowerPoint lays it out anew.
//!
//! Must not: weigh a text, or resolve a shape's look (the resolver's).

use super::alike::{Alikes, Scope};
use super::{fill_of, Beneath, Contrast, Layered, Shown, Text, Weigher};
use crate::read::compact::body_runs;
use ooxml_slides_layout::items::Rect;
use ooxml_slides_layout::resolve::{DiagramLook, Element, Kind, Layer};

/// The texts of the diagram drawn as `element`, `look` its drawing, at `address`, below the
/// minimum over what is `beneath` it and the `background`.
pub(super) fn low(
    weigher: &Weigher<'_>,
    of: Shown<'_>,
    (element, look): (&Element, &DiagramLook),
    address: &str,
    (beneath, background): (&[Layered], &Beneath),
) -> Vec<Contrast> {
    let (frame, child) = (&element.transform, &look.child);
    let scale = |own: f64, of: f64| if of > 0.0 { own / of } else { 1.0 };
    let across = scale(frame.extent_width, child.extent_width);
    let down = scale(frame.extent_height, child.extent_height);
    let placement = of.context.placement(&element.path);
    let on_slide = |x: f64, y: f64, w: f64, h: f64| -> Option<Rect> {
        let (x, y) = ((x - child.offset_x) * across, (y - child.offset_y) * down);
        let rect = (x, y, x + w * across, y + h * down);
        placement.as_ref()?.rect_on_slide(rect, (1.0, 1.0))
    };
    let mut drawn: Vec<(Rect, Beneath)> = Vec::new();
    let mut alike = Alikes::default();
    for shape in &look.children {
        let Kind::Shape(own) = &shape.kind else { continue };
        let t = &shape.transform;
        if let Some(rect) = on_slide(t.offset_x, t.offset_y, t.extent_width, t.extent_height) {
            drawn.push((rect, fill_of(own.fill.as_ref(), || None)));
        }
        let Some(body) = &own.text else { continue };
        let line = |p: &ooxml_slides_layout::text::ResolvedParagraph| {
            p.runs.iter().map(|r| r.text.as_str()).collect::<String>()
        };
        let words = body.paragraphs.iter().map(line).collect::<Vec<_>>().join("\n");
        if words.trim().is_empty() {
            continue;
        }
        let t = own.text_transform.as_ref().unwrap_or(t);
        let area = on_slide(t.offset_x, t.offset_y, t.extent_width, t.extent_height);
        let centre = area.map(|(l, t, r, b)| ((l + r) / 2.0, (t + b) / 2.0));
        let holds = |(l, t, r, b): &Rect| centre.is_some_and(|(x, y)| *l <= x && x <= *r && *t <= y && y <= *b);
        let behind = drawn.iter().rev().filter(|(rect, _)| holds(rect));
        let behind: Vec<Beneath> = behind.map(|(_, what)| what.clone()).collect();
        let text = Text {
            address: address.to_owned(),
            words,
            runs: body_runs(None, Layer::Slide, body),
            scale: body.properties.font_scale,
            own: &behind,
            named: "diagram",
            centre,
            area: &|| area,
            cells: None,
        };
        alike.add(Scope("diagram", ""), weigher.weigh(&text, beneath, background));
    }
    alike.into_found().into_iter().map(|(_, contrast)| contrast).collect()
}
