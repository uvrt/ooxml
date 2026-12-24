//! Owns: one slide's (or template view's, [`crate::template`]) SVG document, as pptx2svg
//! 0.3.10's `render/svg.py` writes it (`render_slide_to_svg`): the slide's size in pixels as its `viewBox`, its output size (one
//! of width and height given, the other follows the slide's proportions), the resources its
//! elements reference in one `defs`, its background -- the stated fill over the whole slide (a
//! picture stretched over it, over the slide's white base where it is not opaque), else white -- and its elements, each painted by `ooxml-render` under
//! PowerPoint's rules with a fresh painting pass per slide, so ids stay stable and resources
//! scoped to their document. SVG 1.1 with presentation attributes only.
//!
//! Must not: lower or resolve (the lowering has), or rasterise.

use crate::fonts::SlideFonts;
use crate::lower::{lower_sheet, Lowered};
use ooxml_drawingml::drawable::{BlipEffects, Element as DrawableElement, Fill, Meta};
use ooxml_drawingml::units::emu_to_px;
use ooxml_numfmt::{Locale, EN_US};
use ooxml_render::effect::render_blip_effects;
use ooxml_render::fill::fill_attrs;
use ooxml_render::{render_element, Painter, POWERPOINT};
use ooxml_scene::drawing_num;
use ooxml_scene::feed::FeedPicture;
use ooxml_scene::markup::{Attr, Child, Element, PictureRefs, Tag, Value};
use ooxml_slides::{Deck, Sheet, SlideEntry, SlidesError};
use ooxml_slides_layout::faces::slide_families;
use ooxml_slides_layout::fields::Clock;
use ooxml_slides_layout::{resolve_slide, Fitting, SheetParts};
use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::Arc;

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
    /// How a chart's numbers and dates are written: the caller's locale's separators, date
    /// order and month names, en-US unless given.
    pub numbers: Locale,
    /// Draw a hyperlink as an `a` element around what it covers.
    pub hyperlinks: bool,
    /// Mark the document for an editor (0.3.10's `edit_marks`): each member's resources
    /// scoped to it, its source layer (`data-pptx-source`) beside its id, and the slide's size
    /// in points on the root.
    pub edit_marks: bool,
    /// Write each picture as a reference into [`SlideSvg::pictures`] instead of as a `data:`
    /// URI: the document is for a rasteriser handed the pictures beside it
    /// ([`crate::SlideRaster::png_slide`]), never for anyone who reads SVG.
    pub pictures_by_reference: bool,
    /// Write each picture by its content address (`picture:<hash>`) into its member's
    /// [`Drawn::pictures`]: the members are for the changes feed, which sends the bytes
    /// beside them. Ahead of [`RenderOptions::pictures_by_reference`].
    pub pictures_by_address: bool,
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
            numbers: EN_US,
            hyperlinks: true,
            edit_marks: false,
            pictures_by_reference: false,
            pictures_by_address: false,
        }
    }
}

/// One slide drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlideSvg {
    /// The document.
    pub svg: String,
    /// The document by part, for a caller that keeps a slide's members apart (a live view
    /// redrawing one shape): `svg` is `root`, `<defs>` with every member's resources where any,
    /// the background and the members, then `</svg>`.
    pub parts: SlideParts,
    /// The pictures the document names by reference, where it was asked to
    /// ([`RenderOptions::pictures_by_reference`]); else empty.
    pub pictures: PictureRefs,
    /// The families its text and bullets name (`ooxml_slides_layout::faces::slide_families`):
    /// which of the deck's embedded faces a raster needs to draw it.
    pub families: BTreeSet<String>,
}

/// A slide document's parts ([`SlideSvg::parts`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SlideParts {
    /// The root's start tag.
    pub root: String,
    /// The background, and the resources it references.
    pub background: Drawn,
    /// Each member of the slide, its layout and its master, in drawing order.
    pub elements: Vec<Drawn>,
}

/// One member drawn: its markup and the resources (`defs` children) its drawing added.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Drawn {
    /// `data-pptx-id`, where the member has one.
    pub id: Option<String>,
    /// `data-pptx-path`, where the member has one.
    pub path: Option<String>,
    /// The markup.
    pub markup: String,
    /// The resources it references, each a `defs` child.
    pub defs: Vec<String>,
    /// The pictures it draws by content address, where asked
    /// ([`RenderOptions::pictures_by_address`]); else empty.
    pub pictures: Vec<FeedPicture>,
}

/// The page a slide of `size` (EMU) is drawn on, in pixels at 96 dpi: its size in whole points,
/// halves up, as PowerPoint pages it (decision slide-page-whole-points-2026-12-10, observation
/// `slide-size-powerpoint.json`: the PDF of a 595.25 x 841.875 pt slide is a 595 x 842 pt
/// page, of a 595.5 x 842.5 pt one 596 x 843, its members at their own place and size from the
/// top left and its background over the whole page). It is the document's `viewBox`, its size
/// where none is asked and the proportions an asked width or height keeps; a slide of whole
/// points (every size PowerPoint offers) is its own page.
#[must_use]
pub fn page_px((cx, cy): (i64, i64)) -> (f64, f64) {
    #[allow(clippy::cast_precision_loss)]
    let points = |emu: i64| (emu as f64 / 12_700.0).round().max(1.0);
    (emu_to_px(points(cx) * 12_700.0), emu_to_px(points(cy) * 12_700.0))
}

/// `svg`, a slide's document ([`SlideSvg::svg`]), with its root's size set as [`draw`] sets it
/// for `width` and `height` from the size it has: the drawing scaled, not redrawn (borrowed
/// where neither is asked or the size is already that). `None` where the document's root
/// states no size in pixels.
#[must_use]
pub fn resized(svg: &str, width: Option<f64>, height: Option<f64>) -> Option<Cow<'_, str>> {
    if width.is_none() && height.is_none() {
        return Some(Cow::Borrowed(svg));
    }
    let start = svg.find("<svg ")?;
    let end = start + svg[start..].find('>')?;
    let root = &svg[start..end];
    let value = |name: &str| -> Option<(std::ops::Range<usize>, f64)> {
        let key = format!(" {name}=\"");
        let from = root.find(&key)? + key.len();
        let to = from + root[from..].find('"')?;
        let number = root[from..to]
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n > 0.0)?;
        Some((start + from..start + to, number))
    };
    let ((w_at, w), (h_at, h)) = (value("width")?, value("height")?);
    let (out_w, out_h) = output_size((w, h), width, height);
    let (out_w, out_h) = (drawing_num(out_w), drawing_num(out_h));
    if svg[w_at.clone()] == out_w && svg[h_at.clone()] == out_h {
        return Some(Cow::Borrowed(svg));
    }
    // the width comes first on the root ([`draw`]), so the height's place is the later
    let (first, second) = if w_at.start < h_at.start {
        ((w_at, out_w), (h_at, out_h))
    } else {
        ((h_at, out_h), (w_at, out_w))
    };
    let mut out = String::with_capacity(svg.len() + 16);
    out.push_str(&svg[..first.0.start]);
    out.push_str(&first.1);
    out.push_str(&svg[first.0.end..second.0.start]);
    out.push_str(&second.1);
    out.push_str(&svg[second.0.end..]);
    Some(Cow::Owned(out))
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

/// What a slide is drawn on, beneath a background that is not opaque: white, whatever the
/// theme, the colour map or the application's appearance, as PowerPoint composites a slide
/// (decision slide-base-white-2026-12-09, observation slide-base-powerpoint-2026-12-09).
pub const SLIDE_BASE: &str = "#FFFFFF";

/// The background, over the slide's white base ([`SLIDE_BASE`]) where it lets any of it show
/// ([`opaque`]): both in one `g`, so a caller that redraws the background redraws its base.
fn background(lowered: &Lowered, width: f64, height: f64, painter: &mut Painter<'_>) -> Element {
    let drawn = stated_background(lowered, width, height, painter);
    // no fill at all is drawn as the white itself
    if lowered.background.as_ref().is_none_or(opaque) {
        return drawn;
    }
    let base = Element::empty(Tag::Rect)
        .num("width", width)
        .num("height", height)
        .word("fill", SLIDE_BASE);
    Element::open(Tag::G).holding(vec![base, drawn])
}

/// Whether `fill` covers the slide with no pixel to see through: a solid, gradient or pattern
/// of opaque colours, or a JPEG (which has no alpha) its effects leave opaque; not a picture
/// that may hold transparent pixels, nor no fill.
fn opaque(fill: &Fill) -> bool {
    match fill {
        Fill::Solid(colour) => colour.alpha >= 1.0,
        Fill::Gradient(gradient) => {
            !gradient.stops.is_empty() && gradient.stops.iter().all(|stop| stop.colour.alpha >= 1.0)
        }
        Fill::Pattern {
            foreground, background, ..
        } => foreground.alpha >= 1.0 && background.alpha >= 1.0,
        Fill::Image { mime, effects, .. } => {
            matches!(mime.as_str(), "image/jpeg" | "image/jpg")
                && !effects.as_ref().is_some_and(BlipEffects::see_through)
        }
        Fill::None => false,
    }
}

/// The background as stated: the slide's fill over its whole size, else white; a picture
/// stretched over it as an `<image>`, drawn with its blip's effects as a picture's are. A
/// tiled picture (`a:tile`) is the slide's rect filled as a shape's tiled picture fill is
/// (`ooxml_render::fill::tile_pattern`: the picture at its own size and dpi, scaled, offset,
/// aligned on the slide and mirrored), where 0.3.10's `_render_background` stretched it.
fn stated_background(lowered: &Lowered, width: f64, height: f64, painter: &mut Painter<'_>) -> Element {
    if let Some(Fill::Image {
        data,
        mime,
        effects,
        tile: None,
    }) = &lowered.background
    {
        let mut image = Element::empty(Tag::Image)
            .with(
                "href",
                Value::Data {
                    mime: mime.clone(),
                    bytes: Arc::clone(data),
                },
            )
            .num("width", width)
            .num("height", height)
            .word("preserveAspectRatio", "none");
        image.attrs.extend(render_blip_effects(effects.as_ref(), painter));
        return image;
    }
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
    let office = &fonts.measure.office;
    let Some(slide) = resolve_slide(deck, office, entry)? else {
        return Ok(None);
    };
    let mut fitting = Fitting::new(deck, entry, options.now, &fonts.measure, office);
    fitting.language = options.language.as_deref();
    fitting.numbers = &options.numbers;
    let parts = SheetParts::of_slide(entry);
    let lowered = lower_sheet(deck, parts, Sheet::Slide(entry.id), &slide, &fitting)?;
    let mut svg = draw(deck, &lowered, fonts, options, "");
    svg.families = slide_families(&slide);
    Ok(Some(svg))
}

/// `lowered`, a sheet of `deck` (a slide or a template view), drawn with `fonts`; `root_attrs`
/// (each attribute followed by a space) written on the root before its size.
pub(crate) fn draw(
    deck: &Deck,
    lowered: &Lowered,
    fonts: &SlideFonts,
    options: &RenderOptions,
    root_attrs: &str,
) -> SlideSvg {
    let (cx, cy) = deck.size();
    let (view_width, view_height) = page_px((cx, cy));
    let (out_width, out_height) = output_size((view_width, view_height), options.width, options.height);

    let mut painter = Painter::new(POWERPOINT, &fonts.measure, Arc::clone(&fonts.measure.office));
    painter.hyperlinks = options.hyperlinks;
    painter.edit_marks = options.edit_marks;
    painter.mapped_symbol_faces = fonts.absent_symbol_faces(&lowered.elements);
    painter.faces.clone_from(&fonts.measure.faces);
    let marks = options.edit_marks;
    let mut parts = SlideParts::default();
    // marked for an editor, each member mints its resources' ids under a scope of its own,
    // so they do not depend on what is drawn before it
    if marks {
        painter.scope_ids("bg-");
    }
    let mut pictures = PictureRefs::default();
    let mut write = |markup: &Element, defs: &[Element]| written(markup, defs, options, &mut pictures);
    let drawn = background(lowered, view_width, view_height, &mut painter);
    let (markup, defs, addressed) = write(&drawn, &painter.defs);
    parts.background = Drawn {
        markup,
        defs,
        pictures: addressed,
        ..Drawn::default()
    };
    let mut scopes = BTreeSet::new();
    for element in &lowered.elements {
        let meta = meta(element);
        if marks {
            let scope = id_scope(meta.element_id.as_deref(), meta.element_path.as_deref(), &mut scopes);
            painter.scope_ids(&scope);
        }
        let before = painter.defs.len();
        let mut markup = render_element(element, &mut painter);
        if marks {
            mark_sources(&mut markup);
        }
        let (markup, defs, addressed) = write(&markup, painter.defs.get(before..).unwrap_or_default());
        parts.elements.push(Drawn {
            id: meta.element_id.clone(),
            path: meta.element_path.clone(),
            markup,
            defs,
            pictures: addressed,
        });
    }

    // the slide's size in points, for an editor that works in them
    let size = if marks {
        #[allow(clippy::cast_precision_loss)]
        let (w, h) = (cx as f64 / 12_700.0, cy as f64 / 12_700.0);
        format!("data-pptx-size=\"{}x{}\" ", drawing_num(w), drawing_num(h))
    } else {
        String::new()
    };
    parts.root = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" {root_attrs}{size}viewBox=\"0 0 {} {}\" width=\"{}\" height=\"{}\">",
        drawing_num(view_width),
        drawing_num(view_height),
        drawing_num(out_width),
        drawing_num(out_height)
    );
    SlideSvg {
        svg: parts.document(),
        parts,
        pictures,
        families: BTreeSet::new(),
    }
}

/// A member's markup and resources as `options` has pictures written (by address, into the
/// list of references, or as `data:` URIs), and the pictures they draw by address.
fn written(
    markup: &Element,
    defs: &[Element],
    options: &RenderOptions,
    pictures: &mut PictureRefs,
) -> (String, Vec<String>, Vec<FeedPicture>) {
    let mut addressed = Vec::new();
    let mut one = |element: &Element| {
        if options.pictures_by_address {
            element.to_svg_addressed(&mut addressed)
        } else if options.pictures_by_reference {
            element.to_svg_referencing(pictures)
        } else {
            element.to_svg()
        }
    };
    let markup = one(markup);
    let defs = defs.iter().map(&mut one).collect();
    (markup, defs, addressed)
}

impl SlideParts {
    /// The document the parts make.
    #[must_use]
    pub fn document(&self) -> String {
        let members = std::iter::once(&self.background).chain(&self.elements);
        let defs: String = members.clone().flat_map(|d| &d.defs).map(String::as_str).collect();
        let mut svg = self.root.clone();
        if !defs.is_empty() {
            svg.push_str("<defs>");
            svg.push_str(&defs);
            svg.push_str("</defs>");
        }
        for drawn in members {
            svg.push_str(&drawn.markup);
        }
        svg.push_str("</svg>");
        svg
    }
}

/// What addresses a drawable.
fn meta(element: &DrawableElement) -> &Meta {
    match element {
        DrawableElement::Shape(e) => &e.meta,
        DrawableElement::Connector(e) => &e.meta,
        DrawableElement::Image(e) => &e.meta,
        DrawableElement::Table(e) => &e.meta,
        DrawableElement::Group(e) => &e.meta,
    }
}

/// The id scope of a top-level member (0.3.10's `liveview.id_scope`): `s` and its id, any
/// character an id may not hold made `_`, else `p` and its path; a scope already used gets
/// `_2`, `_3`... (`cNvPr@id` is not unique in every deck).
fn id_scope(id: Option<&str>, path: Option<&str>, used: &mut BTreeSet<String>) -> String {
    let base = match id.filter(|i| !i.is_empty()) {
        Some(id) => format!("s{id}"),
        None => format!("p{}", path.filter(|p| !p.is_empty()).unwrap_or("x")),
    };
    let base: String = base
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    let (mut scope, mut count) = (base.clone(), 1);
    while used.contains(&scope) {
        count += 1;
        scope = format!("{base}_{count}");
    }
    used.insert(scope.clone());
    format!("{scope}-")
}

/// `data-pptx-source` after every `data-pptx-id` in `element`: `layout` for a layout's member
/// (`lay:`), `master` for a master's (`mst:`), `slide` for the rest (0.3.10's
/// `liveview.mark_sources`).
fn mark_sources(element: &mut Element) {
    if let Some((at, id)) = element.attrs.iter().enumerate().find(|(_, a)| a.name == "data-pptx-id") {
        let source = match &id.value {
            Value::Text(id) if id.starts_with("lay:") => "layout",
            Value::Text(id) if id.starts_with("mst:") => "master",
            _ => "slide",
        };
        element.attrs.insert(
            at + 1,
            Attr {
                name: "data-pptx-source",
                value: Value::Text(source.to_owned()),
            },
        );
    }
    for child in element.children.iter_mut().flatten() {
        if let Child::Element(e) = child {
            mark_sources(e);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{output_size, page_px, render_slide, resized, RenderOptions, SlideParts, SlideSvg};
    use crate::fonts::SlideFonts;
    use ooxml_opc::{Limits, Package};
    use ooxml_slides::Deck;
    use ooxml_slides_layout::fields::Clock;
    use std::sync::Arc;

    const SAMPLE: &[u8] = include_bytes!("../../ooxml-oracle/frozen/pptx2svg/decks/vrt/sample.pptx");
    const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
    /// The sample master's own background: the theme's first background fill in `bg1`.
    const STATED: &str = r#"<p:bg><p:bgRef idx="1001"><a:schemeClr val="bg1"/></p:bgRef></p:bg>"#;
    const LIGHT_MAP: &str = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2""#;
    const DARK_MAP: &str = r#"<p:clrMap bg1="dk1" tx1="lt1" bg2="dk2" tx2="lt2""#;

    const MASTER_RELS: &str = "ppt/slideMasters/_rels/slideMaster1.xml.rels";
    /// A 2 x 2 opaque red PNG, the master's `rIdRed` (`ppt/media/red.png`).
    pub(crate) const RED: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0, 114, 182,
        13, 36, 0, 0, 0, 17, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 31, 132, 25, 96, 12, 0, 71, 202, 7, 249,
        103, 89, 110, 183, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    /// A 6 x 6 PNG of no stated density (144 dpi, so 3 pt, 4 px square), its left half red
    /// and its right half blue: the master's `rIdStripes` (`ppt/media/stripes.png`).
    const STRIPES: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 6, 0, 0, 0, 6, 8, 6, 0, 0, 0, 224, 204,
        239, 72, 0, 0, 0, 21, 73, 68, 65, 84, 120, 218, 99, 248, 207, 192, 240, 31, 134, 145, 152, 255, 25, 6, 82, 2,
        0, 224, 206, 71, 185, 72, 97, 248, 211, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];

    /// The sample deck's slide 1 drawn, its master's background `background` (none where
    /// empty) and its colour map `map`, the master holding [`RED`] as `rIdRed` and [`STRIPES`]
    /// as `rIdStripes`.
    pub(crate) fn sample_slide(background: &str, map: &str) -> SlideSvg {
        sample_slide_holding(background, map, b"")
    }

    /// The sample deck's slide 1 over the SVG picture `svg`, stretched.
    pub(crate) fn slide_over_svg(svg: &[u8]) -> SlideSvg {
        let background = red_background("").replace("rIdRed", "rIdDrawn");
        sample_slide_holding(&background, LIGHT_MAP, svg)
    }

    /// [`sample_slide`], the master holding `svg` as `rIdDrawn`.
    fn sample_slide_holding(background: &str, map: &str, svg: &[u8]) -> SlideSvg {
        let deck = Deck::read(sample_package(background, map, svg)).unwrap();
        let fonts = SlideFonts::of_deck(&deck, ooxml_fonts::testing::repo_office());
        let options = RenderOptions::at(Clock::from_unix(1_769_850_000));
        let entry = &deck.slides()[0];
        render_slide(&deck, entry, &fonts, &options).unwrap().unwrap()
    }

    /// The package [`sample_slide_holding`] draws.
    pub(crate) fn sample_package(background: &str, map: &str, svg: &[u8]) -> Package {
        let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
        let read = |name: &str| String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap();
        let master = read(MASTER);
        assert!(master.contains(STATED) && master.contains(LIGHT_MAP));
        let master = master.replace(STATED, background).replace(LIGHT_MAP, map);
        let rels = read(MASTER_RELS).replace(
            "</Relationships>",
            r#"<Relationship Id="rIdRed" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/red.png"/><Relationship Id="rIdStripes" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/stripes.png"/><Relationship Id="rIdDrawn" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="../media/drawn.svg"/></Relationships>"#,
        );
        package
            .with_bytes(MASTER, Arc::from(master.into_bytes()))
            .with_bytes(MASTER_RELS, Arc::from(rels.into_bytes()))
            .with_bytes("ppt/media/red.png", Arc::from(RED))
            .with_bytes("ppt/media/stripes.png", Arc::from(STRIPES))
            .with_bytes("ppt/media/drawn.svg", Arc::from(svg))
    }

    /// The sample deck's slide 1 drawn on a slide `cx` x `cy` EMU, `width` pixels wide where
    /// given.
    pub(crate) fn sized_slide(cx: i64, cy: i64, width: Option<f64>) -> SlideSvg {
        let package = Package::open(Arc::from(SAMPLE), &Limits::default()).unwrap();
        let name = "ppt/presentation.xml";
        let presentation = String::from_utf8(package.read(name).unwrap().unwrap().to_vec()).unwrap();
        let start = presentation.find("<p:sldSz ").unwrap();
        let end = start + presentation[start..].find("/>").unwrap() + 2;
        let presentation = format!(
            r#"{}<p:sldSz cx="{cx}" cy="{cy}"/>{}"#,
            &presentation[..start],
            &presentation[end..]
        );
        let deck = Deck::read(package.with_bytes(name, Arc::from(presentation.into_bytes()))).unwrap();
        let fonts = SlideFonts::of_deck(&deck, ooxml_fonts::testing::repo_office());
        let options = RenderOptions {
            width,
            ..RenderOptions::at(Clock::from_unix(1_769_850_000))
        };
        render_slide(&deck, &deck.slides()[0], &fonts, &options)
            .unwrap()
            .unwrap()
    }

    /// The root's start tag.
    fn root(svg: &SlideSvg) -> &str {
        let end = svg.svg.find('>').unwrap();
        &svg.svg[..=end]
    }

    /// A slide is drawn on its size in whole points, halves up, as PowerPoint pages it
    /// (decision slide-page-whole-points-2026-12-10): an A4 slide (595 x 842 pt) is its own
    /// page; one of 595.25 x 841.875 pt a 595 x 842 pt page, one of 595.5 x 842.5 pt 596 x 843.
    #[test]
    fn a_slide_is_drawn_on_its_size_in_whole_points() {
        let points = |emu| {
            let (w, h) = page_px(emu);
            (
                (w * 0.75 * 1000.0).round() / 1000.0,
                (h * 0.75 * 1000.0).round() / 1000.0,
            )
        };
        assert_eq!(page_px((12_192_000, 6_858_000)), (1280.0, 720.0));
        assert_eq!(points((7_556_500, 10_693_400)), (595.0, 842.0));
        assert_eq!(points((7_559_675, 10_691_813)), (595.0, 842.0));
        assert_eq!(points((7_562_850, 10_699_750)), (596.0, 843.0));
        assert_eq!(points((100, 100)), (1.0, 1.0));
        let quarters = sized_slide(7_559_675, 10_691_813, None);
        assert!(
            root(&quarters).ends_with(r#"viewBox="0 0 793.333 1122.67" width="793.333" height="1122.67">"#),
            "{}",
            root(&quarters)
        );
    }

    /// An A4 slide drawn 1240 px wide (150 dpi, where its height is 1754.2 px) states its height
    /// in the page's proportions, 1754.76 px, which a rasteriser draws 1755 px tall, as
    /// PowerPoint's page is at 150 dpi.
    #[test]
    fn a_width_keeps_the_page_proportions() {
        let a4 = sized_slide(7_556_500, 10_693_400, Some(1240.0));
        assert!(
            root(&a4).ends_with(r#"viewBox="0 0 793.333 1122.67" width="1240" height="1754.76">"#),
            "{}",
            root(&a4)
        );
    }

    /// A document's root resized: the asked width with the height in proportion, the drawing
    /// unchanged; the same size borrowed; no size in pixels, `None`.
    #[test]
    fn a_root_is_resized_in_proportion() {
        let natural = sized_slide(7_556_500, 10_693_400, None).svg;
        let wide = sized_slide(7_556_500, 10_693_400, Some(1240.0)).svg;
        assert_eq!(resized(&natural, Some(1240.0), None).unwrap(), wide);
        assert!(matches!(
            resized(&wide, Some(1240.0), None),
            Some(std::borrow::Cow::Borrowed(_))
        ));
        let tall = resized(&natural, None, Some(1755.0)).unwrap();
        assert!(
            tall.starts_with("<svg ") && tall.contains(r#"width="1240.17" height="1755">"#),
            "{tall}"
        );
        assert!(resized(r#"<svg width="100%" height="100%"/>"#, Some(10.0), None).is_none());
    }

    /// [`sample_slide`]'s background parts.
    fn slide_ground(background: &str, map: &str) -> SlideParts {
        sample_slide(background, map).parts
    }

    /// The master's background: [`RED`] stretched, its blip holding `effects`.
    pub(crate) fn red_background(effects: &str) -> String {
        format!(
            r#"<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rIdRed">{effects}</a:blip><a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>"#
        )
    }

    /// A picture background's blip effects are drawn as a picture's are (`a:alphaModFix` as
    /// the filter's alpha, `a:grayscl` as its luma), over the slide's white base where they
    /// let it show through (observation slide-base-powerpoint-2026-12-09, picture-alpha-50).
    #[test]
    fn a_picture_background_draws_its_blip_effects() {
        let half = slide_ground(&red_background(r#"<a:alphaModFix amt="50000"/>"#), LIGHT_MAP);
        let markup = &half.background.markup;
        assert!(
            markup.starts_with(r##"<g><rect width="1280" height="720" fill="#FFFFFF"/><image "##),
            "{markup}"
        );
        assert!(markup.contains(r#"filter="url(#"#), "{markup}");
        let defs = half.background.defs.concat();
        assert!(
            defs.contains(r#"<feFuncA type="linear" slope="0.5" intercept="0"/>"#),
            "{defs}"
        );
        // an effect that keeps it opaque: the filter, the picture's pixels deciding the base
        let grey = slide_ground(&red_background("<a:grayscl/>"), LIGHT_MAP);
        assert!(grey.background.markup.contains(r#"filter="url(#"#));
        assert!(!grey.background.defs.concat().contains("feFuncA"));
        // none: as before
        let plain = slide_ground(&red_background(""), LIGHT_MAP);
        assert!(
            !plain.background.markup.contains("filter="),
            "{}",
            plain.background.markup
        );
    }

    /// The master's background: [`STRIPES`] tiled, `a:tile` holding `tile` (its attributes).
    pub(crate) fn striped_background(tile: &str) -> String {
        format!(
            r#"<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1"><a:blip r:embed="rIdStripes"/><a:srcRect/><a:tile {tile}/></a:blipFill><a:effectLst/></p:bgPr></p:bg>"#
        )
    }

    /// A tiled picture background is the slide's rect filled with the tile pattern a shape's
    /// tiled picture fill has: the picture at its own size (6 px at 144 dpi, 4 px here) from
    /// the slide's top left, over the white base (a PNG may hold transparent pixels); 0.3.10
    /// stretched it over the slide as one `<image>`.
    #[test]
    fn a_tiled_picture_background_repeats_the_picture() {
        let tiled = slide_ground(
            &striped_background(r#"tx="0" ty="0" sx="100000" sy="100000" flip="none" algn="tl""#),
            LIGHT_MAP,
        );
        let markup = &tiled.background.markup;
        assert!(
            markup.starts_with(
                r##"<g><rect width="1280" height="720" fill="#FFFFFF"/><rect width="1280" height="720" fill="url(#"##
            ),
            "{markup}"
        );
        assert!(!markup.contains("<image"), "{markup}");
        let defs = tiled.background.defs.concat();
        assert!(
            defs.contains(r#"patternUnits="userSpaceOnUse" x="0" y="0" width="4" height="4"><image "#),
            "{defs}"
        );
        assert_eq!(defs.matches("<image ").count(), 1, "{defs}");
        // scaled to half, aligned bottom right and mirrored across: the doubled cell's copies
        // end at the slide's right and bottom edges
        let mirrored = slide_ground(
            &striped_background(r#"tx="0" ty="0" sx="50000" sy="50000" flip="x" algn="br""#),
            LIGHT_MAP,
        );
        let defs = mirrored.background.defs.concat();
        assert!(
            defs.contains(r#"patternUnits="userSpaceOnUse" x="1278" y="718" width="4" height="2">"#),
            "{defs}"
        );
        assert_eq!(defs.matches("<image ").count(), 2, "{defs}");
        // the same picture stretched: one `<image>` over the slide, as before
        let stretched = slide_ground(&red_background(""), LIGHT_MAP).background;
        assert!(
            stretched
                .markup
                .contains(r#"width="1280" height="720" preserveAspectRatio="none""#),
            "{}",
            stretched.markup
        );
        assert!(!stretched.defs.concat().contains("<pattern"));
    }

    /// An opaque background is one rect, drawn on nothing else.
    #[test]
    fn an_opaque_background_is_one_rect() {
        let parts = slide_ground(STATED, LIGHT_MAP);
        assert!(
            parts.background.markup.starts_with("<rect "),
            "{}",
            parts.background.markup
        );
        assert_eq!(parts.background.markup.matches("<rect ").count(), 1);
    }

    /// A background PowerPoint lets show through (pptarena-033's master: alpha 0) is drawn over
    /// the slide's white base, both in one `g`, even with a dark colour map (decision
    /// slide-base-white-2026-12-09).
    #[test]
    fn a_background_that_is_not_opaque_is_drawn_over_white() {
        let clear = r#"<p:bg><p:bgPr><a:solidFill><a:schemeClr val="bg1"><a:alpha val="0"/></a:schemeClr></a:solidFill><a:effectLst/></p:bgPr></p:bg>"#;
        for map in [LIGHT_MAP, DARK_MAP] {
            let markup = slide_ground(clear, map).background.markup;
            assert!(
                markup.starts_with(r##"<g><rect width="1280" height="720" fill="#FFFFFF"/><rect "##),
                "{markup}"
            );
            assert!(markup.contains(r#"fill-opacity="0""#), "{markup}");
        }
    }

    /// No background stated anywhere: the colour map's `bg1`, black with a dark map, as
    /// PowerPoint shows it (decision slide-implicit-background-bg1-2026-12-09); white with the
    /// usual map.
    #[test]
    fn no_stated_background_is_bg1() {
        let dark = slide_ground("", DARK_MAP).background.markup;
        assert!(dark.contains(r##"fill="#000000""##), "{dark}");
        assert!(!dark.contains("<g>"), "{dark}");
        let light = slide_ground("", LIGHT_MAP).background.markup;
        assert!(light.to_ascii_uppercase().contains(r##"FILL="#FFFFFF""##), "{light}");
    }

    /// One size given, the other follows the slide's proportions; neither, the slide's own.
    #[test]
    fn the_output_keeps_the_slide_proportions() {
        assert_eq!(output_size((960.0, 540.0), None, None), (960.0, 540.0));
        assert_eq!(output_size((960.0, 540.0), Some(480.0), None), (480.0, 270.0));
        assert_eq!(output_size((960.0, 540.0), None, Some(1080.0)), (1920.0, 1080.0));
        assert_eq!(output_size((960.0, 540.0), Some(100.0), Some(100.0)), (100.0, 100.0));
    }

    /// The sample's slide 1 as one text box whose run, Calibri with `a:sym` Wingdings 2, holds
    /// `A`, U+F098 and `b`, drawn holding a copy of Wingdings 2 or not.
    fn symbol_slide(held: bool) -> String {
        let pua = '\u{f098}';
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Severity"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="3657600" cy="914400"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="1800"><a:latin typeface="Calibri"/><a:sym typeface="Wingdings 2" charset="2"/></a:rPr><a:t>A{pua}b</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#
        );
        let package = Package::open(Arc::from(SAMPLE), &Limits::default())
            .unwrap()
            .with_bytes("ppt/slides/slide1.xml", Arc::from(xml.into_bytes()));
        let deck = Deck::read(package).unwrap();
        let mut fonts = SlideFonts::of_deck(&deck, ooxml_fonts::testing::repo_office());
        if held {
            let office = ooxml_fonts::testing::repo_office();
            let table = Arc::clone(&office.bundle_faces()["lato"]);
            let embedded = [("wingdings 2".to_owned(), table)].into();
            let faces = ooxml_fonts::FaceResolver::new(embedded, Arc::clone(office), None);
            fonts = SlideFonts::of_faces(&Arc::new(faces), office);
        }
        let options = RenderOptions::at(Clock::from_unix(1_769_850_000));
        render_slide(&deck, &deck.slides()[0], &fonts, &options)
            .unwrap()
            .unwrap()
            .svg
    }

    /// `powerpoint/observations/symbol-font.json` (symbol-font-sym-2026-12-15): the run's
    /// private-use character is drawn in its `a:sym` face alone -- where the drawing holds no
    /// copy of it, as the Unicode it stands for (Wingdings 2's U+F098 is U+25CF) in the faces
    /// that draw such symbols -- and its other characters in its Latin face.
    #[test]
    fn a_runs_private_use_character_is_drawn_in_its_symbol_face() {
        let held = symbol_slide(true);
        let at = held.find('\u{f098}').unwrap();
        let span = &held[held[..at].rfind('<').unwrap()..at];
        assert!(span.contains("Wingdings 2") && !span.contains("Calibri"), "{span}");
        assert!(held.contains(">A<") && held.contains(">b<"), "{held}");
        let absent = symbol_slide(false);
        assert!(!absent.contains('\u{f098}'), "{absent}");
        let at = absent.find('\u{25cf}').unwrap();
        let span = &absent[absent[..at].rfind('<').unwrap()..at];
        assert!(span.contains("Segoe UI Symbol") && !span.contains("Calibri"), "{span}");
    }
}
