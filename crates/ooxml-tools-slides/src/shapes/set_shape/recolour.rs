//! Owns: an SVG picture recoloured by `ppt_set_shape`'s fill and line (0.1's
//! `Shape.recolor`, PowerPoint's Graphics Fill and Graphics Outline): the colours read as
//! 0.1's `_graphic_color` reads them (`#RRGGBB` against the sheet's theme and colour map,
//! PowerPoint's class for a theme colour with no modifier but its transparency, the opacity
//! from `alpha`), an outline weight scaled to the SVG's units at the frame's size, the SVG
//! rewritten (`ooxml_drawingml::svg_recolour`), its PNG fallback drawn again at the frame's
//! size and 300 dpi, and both written over their parts where only this sheet shows them
//! (`ooxml_slides::pictures::rewritten_own`), else stored as parts of the picture's own.
//!
//! Must not: draw the SVG itself (`ooxml_tools_pictures::fallback` does), or change the
//! picture's XML but its blip's relationships and its stamp.

use super::super::emu;
use super::super::fit::resolved_frame;
use crate::edit::Working;
use crate::text::spec::{colour_refusal, deck_colour};
use crate::text::Found;
use ooxml_colour::spec::SpecKind;
use ooxml_drawingml::svg_picture::{ASVG_NS, SVG_CONTENT_TYPE};
use ooxml_drawingml::svg_recolour::{recolour, stroke_units, theme_class, Paint, Recolour};
use ooxml_opc::name::rels_for;
use ooxml_opc::OpcError;
use ooxml_slides::pictures::{rewritten_own, Rewritten};
use ooxml_slides::reshape::shape_at;
use ooxml_slides::ShapeIndex;
use ooxml_slides_layout::SheetContext;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_tools_pictures::{fallback, fallback_pixels, PictureInputs};
use ooxml_xml::view::child;
use ooxml_xml::{Element, Tree};
use serde_json::Value;
use std::sync::Arc;

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-slides set_shape recolour";
/// DrawingML's namespace.
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
/// The relationships namespace.
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
/// The resolution the fallback is drawn at (0.1's `fallback_dpi`).
const FALLBACK_DPI: f64 = 300.0;
/// EMU per inch.
const EMU_PER_INCH: f64 = 914_400.0;

/// What of `fill` and `line` recolours an SVG picture (0.1's `_graphic`).
#[derive(Debug, Default)]
pub(in crate::shapes) struct Graphic {
    /// The Graphics Fill colour.
    pub fill: Option<String>,
    /// The Graphics Outline colour.
    pub line: Option<String>,
    /// The Graphics Outline weight, EMU.
    pub line_width: Option<i64>,
}

impl Graphic {
    /// Whether it recolours anything.
    pub fn any(&self) -> bool {
        self.fill.is_some() || self.line.is_some() || self.line_width.is_some()
    }

    /// Read from an item's `fill` and `line` (points): `none` and `inherit` left to the
    /// picture's own fill and line.
    pub(in crate::shapes) fn of(fill: Option<&str>, colour: Option<&str>, width: Option<f64>) -> Graphic {
        Graphic {
            fill: fill
                .filter(|f| !matches!(f.trim().to_ascii_lowercase().as_str(), "none" | "inherit"))
                .map(str::to_owned),
            line: colour
                .filter(|c| !c.trim().eq_ignore_ascii_case("none"))
                .map(str::to_owned),
            line_width: width.map(emu),
        }
    }
}

/// The SVG picture `found` recoloured as `graphic` says (0.1's `Shape.recolor`); a refusal
/// at `field`'s `fill` where a fill is given, else its `line` (0.1's `_recolor`).
///
/// # Errors
/// A colour that is not one, a transparency other than `alpha`, a negative weight, an SVG
/// with nothing to recolour or styles that cannot be carried over (`invalid_arguments`); a
/// picture with no size.
pub(super) fn recoloured(
    working: &mut Working,
    found: &Found,
    field: &str,
    graphic: &Graphic,
    pictures: &PictureInputs<'_>,
) -> Result<(), ToolError> {
    let at = if graphic.fill.is_some() {
        format!("{field}.fill")
    } else {
        format!("{field}.line")
    };
    let refused = |message: String| {
        let option = if graphic.fill.is_some() { "fill" } else { "line" };
        ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from(option))).at(at.clone())
    };
    let address = format!("{}.{}", found.sheet, found.local);
    // (its colours resolved against the sheet's colour map, its media kept or shared as no
    // other shape of the sheet shows it: the sheet read whole, with its relationships)
    working.depends_on(&found.part);
    working.depends_on(&rels_for(&found.part));
    working.reads_design(&found.part);
    let vector = vector_of(working, found)?;
    let Some(frame) = resolved_frame(working.deck(), working.office(), &found.part, &found.local) else {
        return Err(refused(format!(
            "{address}: the picture has no size to draw the SVG at"
        )));
    };
    let deck = working.deck_now()?;
    let context = SheetContext::new(&deck, working.office(), &found.part)
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?
        .ok_or_else(|| ToolError::internal(format!("{} is no sheet", found.part), WHERE))?;
    let colour = |spec: &str, stroke: bool| graphic_colour(spec, stroke, &context).map_err(|e| e.at(at.clone()));
    let fill = graphic.fill.as_deref().map(|f| colour(f, false)).transpose()?;
    let stroke = graphic.line.as_deref().map(|l| colour(l, true)).transpose()?;
    let stroke_width = match graphic.line_width {
        Some(width) if width < 0 => return Err(refused("line_width must be 0 or more".to_owned())),
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        Some(width) => Some(width as f64 * stroke_units(&vector, frame.cx, frame.cy).map_err(|e| refused(e.0))?),
        None => None,
    };
    // A weight alone strokes shapes that had none in PowerPoint's default outline colour,
    // Text 1 (PowerPoint for Mac, 2026-10-15, oracle2/results.md E2).
    let default = colour("tx1", true)?;
    let given = Recolour {
        fill,
        stroke,
        stroke_width,
        default_stroke: (default.colour, default.class),
    };
    let svg: Arc<[u8]> = Arc::from(recolour(&vector, &given).map_err(|e| refused(e.0))?);
    #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
    let pixels = fallback_pixels(
        (
            frame.cx as f64 * FALLBACK_DPI / EMU_PER_INCH,
            frame.cy as f64 * FALLBACK_DPI / EMU_PER_INCH,
        ),
        1.0,
    );
    let png = fallback(&svg, pixels, pictures).map_err(refused)?;
    working.mutating(&found.part, &found.local)?;
    write(working, found, Holder::Svg, &svg)?;
    write(working, found, Holder::Image, &png)?;
    Ok(())
}

/// The Graphics Fill `fill` as the sheet `part` shows it, for SVGs still to be placed there: what
/// [`recoloured`] draws a picture's in.
///
/// # Errors
/// A colour that is not one, or a transparency other than `alpha`, at no argument.
pub(in crate::shapes) fn fill_on(working: &mut Working, part: &str, fill: &str) -> Result<Recolour, ToolError> {
    working.depends_on(part);
    working.reads_design(part);
    let deck = working.deck_now()?;
    let context = SheetContext::new(&deck, working.office(), part)
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?
        .ok_or_else(|| ToolError::internal(format!("{part} is no sheet"), WHERE))?;
    Ok(Recolour {
        fill: Some(graphic_colour(fill, false, &context)?),
        stroke: None,
        stroke_width: None,
        default_stroke: (String::new(), None),
    })
}

/// A Graphics Fill or Outline colour (0.1's `_graphic_color`): `#RRGGBB` resolved against
/// the sheet, PowerPoint's class for a theme colour with no modifier but its transparency,
/// and the opacity `alpha` gives.
fn graphic_colour(spec: &str, stroke: bool, context: &SheetContext<'_>) -> Result<Paint, ToolError> {
    let parsed = deck_colour(spec).map_err(colour_refusal)?;
    let (mut alpha, mut others) = (None, false);
    for (name, value) in parsed.modifiers() {
        match (*name, value) {
            ("alpha", Some(value)) => alpha = Some(*value),
            (name, _) if name.starts_with("alpha") => {
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    "give an SVG picture's transparency as alpha=50%",
                    WayOut::one(Value::from(format!("{} alpha=50%", parsed.value()))),
                ))
            }
            _ => others = true,
        }
    }
    let class = (parsed.kind() == SpecKind::Scheme && !others)
        .then(|| theme_class(parsed.value(), stroke))
        .flatten();
    #[allow(clippy::cast_precision_loss, reason = "a percentage's thousandths")]
    let opacity = alpha.map_or(1.0, |a| (a as f64 / 100_000.0).clamp(0.0, 1.0));
    let a_name = ooxml_xml::QName::new(Some("a"), "srgbClr", Some(A));
    let element = ooxml_drawingml::text_format::colour_element(&Arc::new(a_name), &parsed).close();
    let resolved = ooxml_drawingml::read::colour::colour_node(&element)
        .and_then(|source| context.colours().resolve(&source).ok().flatten());
    let Some(resolved) = resolved else {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("cannot resolve the colour {spec}"),
            WayOut::one(Value::from("accent1")),
        ));
    };
    let [r, g, b] = resolved.rgb;
    Ok(Paint {
        colour: format!("#{r:02X}{g:02X}{b:02X}"),
        class,
        opacity,
    })
}

/// Which of a picture's blips a part is written for: its SVG or the image shown.
#[derive(Debug, Clone, Copy)]
enum Holder {
    Svg,
    Image,
}

/// The picture's blip in `pic`, and its SVG blip.
fn blips(pic: &Element) -> Option<(&Element, Option<&Element>)> {
    let blip = child(child(pic, "blipFill")?, "blip")?;
    let svg = child(blip, "extLst").and_then(|list| {
        list.child_elements()
            .filter(|ext| ext.attribute(None, "uri") == Some(ooxml_drawingml::svg_picture::SVG_BLIP_EXT_URI))
            .find_map(|ext| ext.child_elements().find(|e| e.name().is(Some(ASVG_NS), "svgBlip")))
            .map(AsRef::as_ref)
    });
    Some((blip, svg))
}

/// The picture's element in `tree`.
fn picture<'t>(tree: &'t Tree, local: &str) -> Option<&'t Element> {
    let index = ShapeIndex::of_part(tree.root());
    shape_at(tree.root(), &index.find(local)?.path)
}

/// The bytes of the SVG the picture shows.
fn vector_of(working: &mut Working, found: &Found) -> Result<Arc<[u8]>, ToolError> {
    svg_of(working, (&found.part, &found.local))?
        .ok_or_else(|| ToolError::internal(format!("{}.{} shows no SVG", found.sheet, found.local), WHERE))
}

/// The bytes of the SVG the picture `local` of `part` shows; `None` where it shows none.
///
/// # Errors
/// The part, or the SVG's.
pub(crate) fn svg_of(working: &mut Working, (part, local): (&str, &str)) -> Result<Option<Arc<[u8]>>, ToolError> {
    let internal = |m: String| ToolError::internal(m, WHERE);
    let tree = working.tree(part)?;
    let package = working.package_now()?;
    let svg = picture(&tree, local).and_then(blips).and_then(|(_, svg)| svg);
    let Some(id) = svg.and_then(|svg| svg.attribute(Some(R), "embed")) else {
        return Ok(None);
    };
    let rels = package.relationships(part).map_err(|e| internal(e.to_string()))?;
    let part = rels
        .get(id)
        .and_then(|r| r.target_part.clone())
        .ok_or_else(|| internal(format!("{id} relates to no part")))?;
    working.depends_on(&part);
    package
        .read(&part)
        .map_err(|e| internal(e.to_string()))?
        .map(Some)
        .ok_or_else(|| internal(format!("the deck has no part {part}")))
}

/// `data` written for the picture's `holder`: over its part where only this sheet shows
/// it (0.1's `_rewrite_own`), else stored (one holding the same bytes reused) and related,
/// the holder's `r:embed` pointed at it.
fn write(working: &mut Working, found: &Found, holder: Holder, data: &Arc<[u8]>) -> Result<(), ToolError> {
    let internal = |e: OpcError| ToolError::internal(e.to_string(), WHERE);
    let tree = working.tree(&found.part)?;
    let svg = matches!(holder, Holder::Svg);
    let (content_type, template) = match holder {
        Holder::Svg => (SVG_CONTENT_TYPE, "ppt/media/image{n}.svg"),
        Holder::Image => ("image/png", "ppt/media/image{n}.png"),
    };
    let package = working.package_now()?;
    let rewritten = rewritten_own(
        &package,
        &found.part,
        tree.root(),
        (&found.local, svg),
        data,
        content_type,
        template,
    )
    .map_err(internal)?;
    if let Some(Rewritten { package, media, root }) = rewritten {
        // (another picture that shows it since would change with this one)
        working.depends_on_references([], [&media]);
        working.adopt(&package)?;
        if let Some(root) = root {
            working.put(&found.part, tree.with_root(Arc::new(root)));
        }
        return Ok(());
    }
    let bitmap = (!svg).then_some(("png", "image/png"));
    let id = working.show_image(&found.part, data, bitmap)?;
    let tree = working.tree(&found.part)?;
    let root = ooxml_slides::pictures::with_embed(tree.root(), &found.local, svg, &id)
        .ok_or_else(|| ToolError::internal("the picture went missing", WHERE))?;
    working.put(&found.part, tree.with_root(Arc::new(root)));
    Ok(())
}

#[cfg(test)]
#[path = "recolour_tests.rs"]
mod tests;
