//! Owns: one slide's SVG document, as pptx2svg 0.3.10's `render/svg.py` writes it
//! (`render_slide_to_svg`): the slide's size in pixels as its `viewBox`, its output size (one
//! of width and height given, the other follows the slide's proportions), the resources its
//! elements reference in one `defs`, its background -- the stated fill over the whole slide,
//! else PowerPoint's implicit white -- and its elements, each painted by `ooxml-render` under
//! PowerPoint's rules with a fresh painting pass per slide, so ids stay stable and resources
//! scoped to their document. SVG 1.1 with presentation attributes only.
//!
//! Must not: lower or resolve (the lowering has), or rasterise.

use crate::fonts::SlideFonts;
use crate::lower::{lower_slide, Lowered};
use ooxml_drawingml::units::emu_to_px;
use ooxml_render::fill::fill_attrs;
use ooxml_render::{render_element, Painter, POWERPOINT};
use ooxml_scene::drawing_num;
use ooxml_scene::markup::{Element, Tag};
use ooxml_slides::{Deck, SlideEntry, SlidesError};
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_layout::{resolve_slide, Fitting};

/// What a render is asked for.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderOptions {
    /// The output width in pixels (the slide's own where neither size is given).
    pub width: Option<f64>,
    /// The output height in pixels.
    pub height: Option<f64>,
    /// The clock a date field shows.
    pub now: Clock,
    /// The caller's language: a date field without a measured one is drawn in it.
    pub language: Option<String>,
    /// Draw a hyperlink as an `a` element around what it covers.
    pub hyperlinks: bool,
}

impl RenderOptions {
    /// The slide's own size, `now` on the clock, hyperlinks drawn.
    #[must_use]
    pub fn at(now: Clock) -> RenderOptions {
        RenderOptions {
            width: None,
            height: None,
            now,
            language: None,
            hyperlinks: true,
        }
    }
}

/// One slide drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideSvg {
    /// The document.
    pub svg: String,
}

/// The output size: the asked sizes, one following the slide's proportions where only the
/// other is given, else the slide's own (a letterbox would otherwise appear).
fn output_size(view: (f64, f64), width: Option<f64>, height: Option<f64>) -> (f64, f64) {
    let (vw, vh) = view;
    match (width, height) {
        (None, None) => (vw, vh),
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, if vw == 0.0 { vh } else { w * (vh / vw) }),
        (None, Some(h)) => (if vh == 0.0 { vw } else { h * (vw / vh) }, h),
    }
}

/// The background: the slide's fill over its whole size, else white.
fn background(lowered: &Lowered, width: f64, height: f64, painter: &mut Painter<'_>) -> Element {
    let mut rect = Element::empty(Tag::Rect).num("width", width).num("height", height);
    match &lowered.background {
        Some(fill) => {
            for attr in fill_attrs(Some(fill), painter, Some((0.0, 0.0, width, height)), None) {
                rect.set(attr.name, attr.value);
            }
        }
        // PowerPoint's implicit background is white, not transparent.
        None => rect = rect.word("fill", "#FFFFFF"),
    }
    rect
}

/// Slide `entry` of `deck` drawn with `fonts`; `None` where its part reads as nothing.
///
/// # Errors
/// The package's error for a part it cannot read.
pub fn render_slide(
    deck: &Deck,
    entry: &SlideEntry,
    fonts: &SlideFonts,
    options: &RenderOptions,
) -> Result<Option<SlideSvg>, SlidesError> {
    let Some(slide) = resolve_slide(deck, entry)? else {
        return Ok(None);
    };
    let mut fitting = Fitting::new(deck, entry, options.now, &fonts.measure);
    fitting.language = options.language.as_deref();
    let lowered = lower_slide(deck, entry, &slide, &fitting)?;

    let (cx, cy) = deck.size();
    #[allow(clippy::cast_precision_loss)]
    let (view_width, view_height) = (emu_to_px(cx as f64), emu_to_px(cy as f64));
    let (out_width, out_height) = output_size((view_width, view_height), options.width, options.height);

    let mut painter = Painter::new(POWERPOINT, &fonts.measure);
    painter.hyperlinks = options.hyperlinks;
    painter.mapped_symbol_faces = fonts.absent_symbol_faces(&lowered.elements);
    let mut body = vec![background(&lowered, view_width, view_height, &mut painter)];
    body.extend(lowered.elements.iter().map(|e| render_element(e, &mut painter)));

    let mut svg = String::new();
    svg.push_str("<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" ");
    svg.push_str(&format!(
        "viewBox=\"0 0 {} {}\" width=\"{}\" height=\"{}\">",
        drawing_num(view_width),
        drawing_num(view_height),
        drawing_num(out_width),
        drawing_num(out_height)
    ));
    if !painter.defs.is_empty() {
        svg.push_str("<defs>");
        for def in &painter.defs {
            svg.push_str(&def.to_svg());
        }
        svg.push_str("</defs>");
    }
    for element in &body {
        svg.push_str(&element.to_svg());
    }
    svg.push_str("</svg>");
    Ok(Some(SlideSvg { svg }))
}

#[cfg(test)]
mod tests {
    use super::output_size;

    /// One size given, the other follows the slide's proportions; neither, the slide's own.
    #[test]
    fn the_output_keeps_the_slide_proportions() {
        assert_eq!(output_size((960.0, 540.0), None, None), (960.0, 540.0));
        assert_eq!(output_size((960.0, 540.0), Some(480.0), None), (480.0, 270.0));
        assert_eq!(output_size((960.0, 540.0), None, Some(1080.0)), (1920.0, 1080.0));
        assert_eq!(output_size((960.0, 540.0), Some(100.0), Some(100.0)), (100.0, 100.0));
    }
}
