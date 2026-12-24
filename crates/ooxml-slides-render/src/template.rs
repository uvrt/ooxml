//! Owns: a template view drawn ([`render_template`]): a slide layout or master on its own,
//! resolved by `ooxml_slides_layout::resolve_template`, with pptx2svg 0.3.10's wireframe
//! (`resolve/templates.py`), this library's own drawing and not PowerPoint's:
//! - each of the layout's or master's own placeholders that is a shape outlined in a 1 pt
//!   #7F7F7F dash, its prompt text as on a slide;
//! - a tag naming its type and `idx` ("title", "content 1", "dt 10"; an `obj` placeholder
//!   named content): white text in the theme's minor Latin face (Calibri where none) on
//!   #404040 at 0.85 alpha, `max(8, slide width in points / 96)` points, on the box's top edge
//!   above it where the slide has room, else inside it; the tags drawn after every placeholder;
//! - a banner in the top right corner on #1F1F1F at 0.85 alpha naming the layout or master
//!   (an unnamed master by its theme's name), its width estimated at 0.6 em a character.
//!
//! Must not: resolve (`ooxml-slides-layout` does), or draw a slide.

use crate::document::{draw, RenderOptions, SlideSvg};
use crate::fonts::SlideFonts;
use crate::lower::{lower_sheet, Lowered};
use ooxml_drawingml::drawable::{
    BodyProperties, Colour, Element, Fill, Meta, Outline, Paragraph, ParagraphProperties, RunProperties, Shape,
    TextBody, TextRun, Transform,
};
use ooxml_slides::{Deck, SlidesError, Template};
use ooxml_slides_layout::faces::slide_families;
use ooxml_slides_layout::resolve::{Element as Resolved, Kind};
use ooxml_slides_layout::{resolve_template, Fitting, ResolvedTemplate, SheetParts, TemplateKind};
use ooxml_xml::escape::attribute;

/// One point, EMU.
const PT: f64 = 12_700.0;
/// The wireframe's outline: its width (EMU) and colour.
const WIRE_WIDTH: f64 = PT;
const WIRE_COLOUR: &str = "#7F7F7F";
/// A tag's fill, a banner's fill, their text's colour and their fills' alpha.
const TAG_FILL: &str = "#404040";
const BANNER_FILL: &str = "#1F1F1F";
const TAG_TEXT: &str = "#FFFFFF";
const TAG_ALPHA: f64 = 0.85;
/// The face of a tag's text where the theme names no minor Latin face.
const TAG_FACE: &str = "Calibri";
/// What a tag and the banner say about themselves (their alternative text).
const TAG_ALT: &str = "template view tag";

/// The template view of `template`, a layout or master of `deck`, drawn with `fonts`: what a
/// slide on it starts as, its own placeholders drawn as a wireframe (see the module); `None`
/// where its part is neither or reads as nothing. A slide-number field shows its own text
/// (`‹#›`): the view is of no slide.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn render_template(
    deck: &Deck,
    template: &Template,
    fonts: &SlideFonts,
    options: &RenderOptions,
) -> Result<Option<SlideSvg>, SlidesError> {
    let office = &fonts.measure.office;
    let Some(resolved) = resolve_template(deck, office, template)? else {
        return Ok(None);
    };
    let mut fitting = Fitting::template(deck, &resolved, options.now, &fonts.measure, office);
    fitting.language = options.language.as_deref();
    fitting.numbers = &options.numbers;
    let parts = SheetParts::of_template(&resolved);
    let mut lowered = lower_sheet(deck, parts, template.key.clone(), &resolved.view, &fitting)?;
    let (width, _) = deck.size();
    #[allow(clippy::cast_precision_loss)]
    let width = width as f64;
    let tag_family = minor_latin(deck, &resolved)?;
    wireframe(&resolved, &mut lowered, width, &tag_family);
    let mut svg = draw(deck, &lowered, fonts, options, &root_attrs(deck, &resolved)?);
    svg.families = slide_families(&resolved.view);
    svg.families.insert(tag_family);
    Ok(Some(svg))
}

/// What a template view's root says about it: it is no slide (0.3.10's `data-template`,
/// `data-template-part` and `data-template-name`, the layout's or master's own name, empty
/// where it states none).
fn root_attrs(deck: &Deck, resolved: &ResolvedTemplate) -> Result<String, SlidesError> {
    let part = &resolved.template.part;
    let (kind, name) = match resolved.kind {
        TemplateKind::Layout => ("layout", deck.layout(part)?.and_then(|l| l.sheet.name.clone())),
        TemplateKind::Master => ("master", deck.master(part)?.and_then(|m| m.sheet.name.clone())),
    };
    Ok(format!(
        "data-template=\"{kind}\" data-template-part=\"{}\" data-template-name=\"{}\" ",
        attribute(part),
        attribute(name.as_deref().unwrap_or_default())
    ))
}

/// Draws `lowered`'s wireframe (see the module) on a slide `width` EMU wide, the tags'
/// text in `face`.
fn wireframe(resolved: &ResolvedTemplate, lowered: &mut Lowered, width: f64, face: &str) {
    let size = tag_size(width);
    let mut tags = Vec::new();
    for (element, &source) in lowered.elements.iter_mut().zip(&lowered.sources) {
        let Some(member) = resolved.view.elements.get(source) else {
            continue;
        };
        let (Element::Shape(shape), Kind::Shape(_)) = (element, &member.kind) else {
            continue;
        };
        if !resolved.placeholders.contains(&source) {
            continue;
        }
        shape.outline = Some(Outline {
            dash_style: "dash".to_owned(),
            ..Outline::solid(WIRE_WIDTH, colour(WIRE_COLOUR, 1.0))
        });
        // on the box's top edge, above it where the slide has room, so it covers none of
        // the prompt
        let frame = &member.transform;
        let above = frame.offset_y - tag_height(size);
        let top = if above >= 0.0 { above } else { frame.offset_y };
        tags.push(tag(&label(member), (frame.offset_x, top), size, TAG_FILL, face, None));
    }
    lowered.elements.extend(tags);
    let kind = match resolved.kind {
        TemplateKind::Layout => "Layout",
        TemplateKind::Master => "Master",
    };
    let name = &resolved.template.name;
    let banner = if name.is_empty() {
        format!("{kind} \u{b7} placeholders outlined")
    } else {
        format!("{kind} \u{201c}{name}\u{201d} \u{b7} placeholders outlined")
    };
    let banner_width = text_width(&banner, size);
    lowered.elements.push(tag(
        &banner,
        (width - banner_width, 0.0),
        size,
        BANNER_FILL,
        face,
        Some(banner_width),
    ));
}

/// A placeholder's tag: its type (`obj` as content) and its `idx` where not 0.
fn label(member: &Resolved) -> String {
    let (kind, index) = match &member.placeholder {
        Some((kind, index)) => (kind.as_str(), *index),
        None => ("obj", None),
    };
    let kind = if kind == "obj" { "content" } else { kind };
    match index.filter(|&i| i != 0) {
        Some(index) => format!("{kind} {index}"),
        None => kind.to_owned(),
    }
}

/// The tags' text size in points: a ninety-sixth of the slide's width in points, at one
/// decimal, 8 pt at least (10 pt on a 16:9 slide).
fn tag_size(width: f64) -> f64 {
    ((width / PT / 96.0 * 10.0).round_ties_even() / 10.0).max(8.0)
}

/// A tag's width in EMU: its text at an estimated 0.6 em a character, plus a padding of half
/// an em each side (the text is drawn unwrapped and left-aligned in it).
fn text_width(text: &str, size: f64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let characters = text.chars().count() as f64;
    (characters * 0.6 * size + size) * PT
}

/// A tag's height in EMU.
fn tag_height(size: f64) -> f64 {
    size * 1.6 * PT
}

/// A small box filled `fill` at `at` (EMU), `width` wide (its text's estimate where `None`),
/// with `text` in it.
fn tag(text: &str, at: (f64, f64), size: f64, fill: &str, face: &str, width: Option<f64>) -> Element {
    let pad = size * 0.5 * PT;
    let width = width.unwrap_or_else(|| text_width(text, size));
    Element::Shape(Box::new(Shape {
        transform: Transform::of(at.0, at.1, width, tag_height(size)),
        fill: Some(Fill::Solid(colour(fill, TAG_ALPHA))),
        text: Some(TextBody {
            paragraphs: vec![Paragraph {
                runs: vec![TextRun {
                    text: text.to_owned(),
                    properties: RunProperties {
                        font_size: Some(size),
                        font_family: Some(face.to_owned()),
                        colour: Some(colour(TAG_TEXT, 1.0)),
                        ..RunProperties::default()
                    },
                }],
                properties: ParagraphProperties {
                    alignment: Some("l".to_owned()),
                    ..ParagraphProperties::default()
                },
                ..Paragraph::default()
            }],
            properties: BodyProperties {
                anchor: "ctr".to_owned(),
                margin_left: pad,
                margin_right: pad,
                margin_top: 0.0,
                margin_bottom: 0.0,
                wrap: "none".to_owned(),
                ..BodyProperties::default()
            },
        }),
        meta: Meta {
            alt_text: Some(TAG_ALT.to_owned()),
            ..Meta::default()
        },
        ..Shape::default()
    }))
}

fn colour(hex: &str, alpha: f64) -> Colour {
    Colour {
        hex: hex.to_owned(),
        alpha,
    }
}

/// The minor Latin face of the theme `resolved`'s master is coloured from; Calibri where
/// none names one.
fn minor_latin(deck: &Deck, resolved: &ResolvedTemplate) -> Result<String, SlidesError> {
    let master = match resolved.kind {
        TemplateKind::Layout => resolved.template.master.as_deref(),
        TemplateKind::Master => Some(resolved.template.part.as_str()),
    };
    let theme = match master.and_then(|m| deck.theme_of(m)) {
        Some(part) => deck.theme(part)?,
        None => None,
    };
    Ok(theme
        .and_then(|t| t.fonts.minor.latin.clone())
        .filter(|f| !f.is_empty())
        .unwrap_or_else(|| TAG_FACE.to_owned()))
}

#[cfg(test)]
mod tests;
