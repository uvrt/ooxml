//! Owns: `ppt_add_picture` (pptx-agent 0.1's): an image blob or a catalogue asset inserted
//! on a slide, a layout or a master (its box, else its native size at the content area's top
//! left: 0.1's `Slide.add_picture`), shown in a picture in place of its image (`target`,
//! 0.1's `Shape.replace_image`: its frame, height or width kept, the rest following the new
//! image from `anchor`), or filling an empty picture placeholder (0.1's
//! `Shape.insert_picture`: cropped to its box); an SVG kept as one, with its PNG fallback
//! drawn at the placed size and 300 dpi (`ooxml_tools_pictures::fallback`, the faces the host
//! hands over), as 0.1 draws it; the DrawingML and the media as `ooxml_slides::pictures`
//! writes them.
//!
//! Must not: write DrawingML or a package part itself, read the machine's fonts, check the
//! deck after the edit or commit (the call's editor does).

use super::frames::{transform_of, whole};
use super::moving::followed;
use super::picture_fill::{picture_filled, Filled};
use super::set_shape::kind_name;
use super::set_shape::recolour::{self, Graphic};
use super::{change_shape, describe_shape, emu, shape_at};
use crate::args::{AddPicture, AddPictureAnchor, AddPictureKeep};
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::place::{host_at, Host};
use crate::read::describe::{content_area, slide_content_area};
use crate::read::geometry::media_of;
use crate::read::sheet::{box_pt, Frame};
use crate::shapes::fit::resolved_frame;
use crate::text::Found;
use crate::FIND_ASSET;
use ooxml_drawingml::picture_header::image_pixel_size;
use ooxml_drawingml::shape_props::Transform;
use ooxml_drawingml::svg_picture::{self, looks_like_svg};
use ooxml_drawingml::transform::{set_extent, set_offset};
use ooxml_slides::new_shapes::with_shape_added;
use ooxml_slides::pictures::{
    crop, filling, has_blip, media_kind, picture, picture_name, reimaged, stilled, with_image_relationship, with_media,
    with_svg_media, NewPicture,
};
use ooxml_slides::reshape::with_shape;
use ooxml_slides::{Deck, LedgerKey, ShapeIndex, Sheet};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_tools_pictures::{fallback, fallback_pixels, image_blob, PictureInputs};
use ooxml_xml::view::{child, local};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};
use std::sync::Arc;

mod items;

/// Where its internal errors say they came from.
const WHERE: &str = "tools-slides:add_picture";
/// The resolution an SVG's fallback is drawn at, at its placed size (0.1's `fallback_dpi`).
const FALLBACK_DPI: f64 = 300.0;
/// EMU per inch.
const EMU_PER_INCH: f64 = 914_400.0;
/// EMU per pixel at 96 dpi.
const EMU_PER_PIXEL: i64 = 9_525;
/// The formats 0.1 stores, as its refusal of any other names them.
const FORMATS: &str = "bmp, gif, jpeg, jpg, png, tif, tiff";

/// `ppt_add_picture`.
pub fn add_picture(args: &AddPicture, call: &DeckCall<'_>) -> ToolResult {
    let items = args.items.as_deref().unwrap_or_default();
    if !items.is_empty() {
        return items::placed(args, items, call).map_or_else(ToolResult::failed, ToolResult::done);
    }
    one_picture(args, call)
}

/// The call of one picture, as `ppt_add_picture` took it before `items`.
fn one_picture(args: &AddPicture, call: &DeckCall<'_>) -> ToolResult {
    let places = [("slide", args.slide.is_some()), ("target", args.target.is_some())];
    let images = [("image", args.image.is_some()), ("asset", args.asset.is_some())];
    // (with a catalogue 0.1's words stay: `image` or `asset`)
    let bare = call.pictures.assets.is_none() || !places.iter().any(|(_, given)| *given);
    if bare && !images.iter().any(|(_, given)| *given) {
        return match args.items {
            Some(_) => ToolResult::nothing_given("placed", "items"),
            None => ToolResult::failed(no_items(call)),
        };
    }
    if let Err(error) = one_of(places).and_then(|()| one_of(images)) {
        return ToolResult::failed(error);
    }
    let retry = TryCall {
        tool: call.tool.to_owned(),
        arguments: call.arguments.clone(),
        fill: vec!["image".to_owned()],
    };
    let image = match source_of((args.asset.as_deref(), args.image.as_deref()), call, &retry) {
        Ok(image) => image,
        Err(error) => return ToolResult::failed(error),
    };
    let editor = match call.editor() {
        Ok(editor) => editor,
        Err(error) => return ToolResult::failed(error),
    };
    let edit = PictureEdit {
        args,
        placing: Placing {
            image: &image,
            pictures: call.pictures,
        },
    };
    let edited = match editor.run(&edit) {
        Ok(edited) => edited,
        Err(error) => return ToolResult::failed(error),
    };
    let text = |key: &str| {
        edited
            .out
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let address = text("address");
    let verb = text("verb");
    let mut done = Done::new(if verb.ends_with("fill of") {
        format!("{verb} {address}")
    } else {
        format!("{verb} picture {address}")
    });
    done.warnings = edited
        .out
        .get("warnings")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    if args.target.is_some() {
        done.changed = vec![address.clone()];
    } else {
        done.created = vec![address.clone()];
    }
    if let Some(name) = args.ref_.clone().filter(|r| !r.is_empty()) {
        done.refs = vec![(name, address)];
    }
    done.data = edited.out.get("data").cloned().map(Into::into);
    ToolResult::done(done)
}

/// The bytes a call places, an SVG read as untrusted data.
pub(crate) struct Image {
    /// The bytes given.
    pub(crate) data: Arc<[u8]>,
    /// For an SVG, its own size in pixels at 96 dpi (`None`: it states none), or why it is
    /// not one 0.1 places; `None` for a bitmap.
    svg: Option<Result<Option<(f64, f64)>, String>>,
}

impl Image {
    /// `data`, an SVG among them read as untrusted data.
    pub(crate) fn read(data: Arc<[u8]>) -> Self {
        let svg = looks_like_svg(&data).then(|| svg_picture::read(&data).map_err(|e| e.0));
        Self { data, svg }
    }

    /// Whether it is an SVG.
    fn is_svg(&self) -> bool {
        self.svg.is_some()
    }

    /// This image in the colour `fill` on the sheet `part`, where `ppt_set_shape`'s fill colours the
    /// image itself: an SVG's shapes, by a colour. `None` where it is the fill of the picture around
    /// it (a bitmap's; `none`).
    ///
    /// # Errors
    /// A colour that is not one; an SVG that cannot be recoloured (`ppt_set_shape`'s refusals).
    pub(crate) fn coloured(&self, working: &mut Working, part: &str, fill: &str) -> Result<Option<Image>, ToolError> {
        if !self.is_svg() || Graphic::of(Some(fill), None, None).fill.is_none() {
            return Ok(None);
        }
        let svg = recolour::filled(working, part, &self.data, fill)?;
        Ok(Some(Image::read(Arc::from(svg))))
    }

    /// Its own size, pixels; `None` where it states none.
    ///
    /// # Errors
    /// An SVG that is none.
    pub(crate) fn own_size(&self) -> Result<Option<(f64, f64)>, ToolError> {
        let size = match self.svg_size()? {
            Some(native) => native,
            None => image_pixel_size(&self.data).map(|(w, h)| (f64::from(w), f64::from(h))),
        };
        Ok(size.filter(|(w, h)| *w > 0.0 && *h > 0.0))
    }

    /// For an SVG, its own size (`Some(None)`: it states none); `None` for a bitmap.
    ///
    /// # Errors
    /// The SVG's refusal (0.1 parses it as it places it: after the slide's and the target's).
    fn svg_size(&self) -> Result<Option<Option<(f64, f64)>>, ToolError> {
        match &self.svg {
            None => Ok(None),
            Some(Ok(native)) => Ok(Some(*native)),
            Some(Err(message)) => Err(library(message.clone(), "image")),
        }
    }
}

/// The refusal of a call that gives no picture at all, with one that would do.
fn no_items(call: &DeckCall<'_>) -> ToolError {
    let mut arguments = call.arguments.clone();
    let mut fill = vec!["items[0].image".to_owned()];
    arguments.insert("items".into(), json!([{"image": "b1"}]));
    if !["slide", "target"].iter().any(|place| arguments.contains_key(*place)) {
        arguments.insert("slide".into(), Value::from("s:256"));
        fill.insert(0, "slide".to_owned());
    }
    items::in_items(&mut arguments);
    let tool = call.tool.to_owned();
    let way_out = WayOut::call(TryCall { tool, arguments, fill });
    ToolError::refusal(Refusal::InvalidArguments, "give items, the pictures to place", way_out).at("items")
}

/// Of the two arguments `either`, each with whether it is given, one is.
///
/// # Errors
/// Neither, or both.
fn one_of(either: [(&'static str, bool); 2]) -> Result<(), ToolError> {
    let names = either.map(|(name, _)| name);
    let given: Vec<&str> = either
        .iter()
        .filter(|(_, given)| *given)
        .map(|(name, _)| *name)
        .collect();
    let at = match given.as_slice() {
        [_] => return Ok(()),
        [] => names[0],
        _ => names[1],
    };
    let mut message = format!("give exactly one of {}", names.join(", "));
    if !given.is_empty() {
        message.push_str(&format!("; got {}", given.join(", ")));
    }
    let way_out = WayOut::names(names).unwrap_or_else(|| WayOut::one(Value::from(at)));
    Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(at))
}

/// The bytes of the asset or the image blob the call names (0.1 reads them first), an SVG
/// among them read as untrusted data.
fn source_of(
    (asset, image): (Option<&str>, Option<&str>),
    call: &DeckCall<'_>,
    retry: &TryCall,
) -> Result<Image, ToolError> {
    let data = match asset {
        Some(asset) => {
            let Some(assets) = call.pictures.assets else {
                let what = "ppt_add_picture asset without the application's catalogue";
                return Err(ToolError::not_supported(what, WayOut::call(retry.clone())).at("asset"));
            };
            assets.fetch(asset, "asset", FIND_ASSET)?.data
        }
        None => {
            let Some(blobs) = call.blobs else {
                let what = "ppt_add_picture without the session's blobs";
                return Err(ToolError::not_supported(what, WayOut::call(retry.clone())).at("image"));
            };
            image_blob(blobs, image.unwrap_or_default(), retry)?
        }
    };
    Ok(Image::read(data))
}

/// A refusal of 0.1's library (`ArgumentError`, `invalid_arguments` with no field): its words,
/// and the argument to look at.
fn library(message: impl Into<String>, option: &str) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from(option)))
}

/// The edit: the picture inserted, its image replaced or the placeholder filled.
struct PictureEdit<'a> {
    args: &'a AddPicture,
    placing: Placing<'a>,
}

/// What a placed picture was made of: its id and its element.
pub(crate) struct Placed {
    pub id: u64,
    pub element: Element,
}

impl DeckEdit for PictureEdit<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let mut warnings = Vec::new();
        let (address, verb, found) = match (self.args.slide.as_deref(), self.args.target.as_deref()) {
            (Some(slide), _) => self.insert(working, slide)?,
            (None, Some(target)) => self.on_target(working, target, &mut warnings)?,
            (None, None) => return Err(ToolError::internal("neither slide nor target", WHERE)),
        };
        describe_shape(working, &found.part, &found.local, self.args.alt_text.as_deref())?;
        if verb.ends_with("fill of") {
            return Ok(json!({ "address": address, "verb": verb, "warnings": warnings }));
        }
        let data = reply_data(working, &found, &address)?;
        Ok(json!({ "address": address, "verb": verb, "data": data, "warnings": warnings }))
    }
}

impl PictureEdit<'_> {
    /// A new picture on the slide, layout or master `slide` names (0.1's `add_picture`).
    fn insert(&self, working: &mut Working, slide: &str) -> Result<(String, &'static str, Found), ToolError> {
        let host = host_at(working.deck(), slide, "slide")?;
        let (offset, size) = match &self.args.box_ {
            Some(b) => ((emu(b.x), emu(b.y)), Some((emu(b.w), emu(b.h)))),
            None => {
                let (left, top, _, _) = host_area(working.deck(), &host)?;
                ((left, top), None)
            }
        };
        let placed = self.placing.placed(working, &host, offset, size)?;
        let tree = working.tree(&host.part)?;
        let root = with_shape_added(tree.root(), placed.element)
            .ok_or_else(|| ToolError::internal(format!("{} has no shape tree", host.part), WHERE))?;
        working.put(&host.part, tree.with_root(Arc::new(root)));
        let local = placed.id.to_string();
        let found = Found {
            part: host.part.clone(),
            sheet: host.sheet.clone(),
            local: local.clone(),
        };
        Ok((host.address(&local), "Inserted", found))
    }

    /// The picture `target` names shown the image, or the empty picture placeholder it names
    /// filled with it; a shape that is neither, and no placeholder, given the image as its
    /// picture fill (round 63, rule 1: what `ppt_set_shape` `fill` does), noted in `warnings`.
    fn on_target(
        &self,
        working: &mut Working,
        target: &str,
        warnings: &mut Vec<String>,
    ) -> Result<(String, &'static str, Found), ToolError> {
        let found = shape_at(working.deck(), target, "target")?;
        let element = found
            .element(working.deck())
            .ok_or_else(|| ToolError::internal(format!("{target} went missing"), WHERE))?;
        let kind = local(&element);
        if kind == "sp" && placeholder_type(&element) == Some("pic") {
            return self.fill(working, &found, &element);
        }
        let address = format!("{}.{}", found.sheet, found.local);
        if kind == "sp" && !is_placeholder(&element) {
            let filled = picture_filled(working, &found, kind, &self.placing.image.data, "image")?;
            warnings.push(match filled {
                Filled::New => format!(
                    "{address} is a shape, not a picture: the image fills it, stretched (ppt_set_shape fill takes \
                     an image blob too)"
                ),
                Filled::Replaced => format!(
                    "{address} is a shape, not a picture: its picture fill shows the image, stretched or tiled \
                     as before"
                ),
            });
            return Ok((address, "Gave a picture fill of", found));
        }
        if kind != "pic" {
            let message = format!("{target} is a {}, not a picture", kind_name(kind));
            return Err(
                ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from("slide"))).at("target"),
            );
        }
        self.replace(working, &found, &element, warnings)?;
        Ok((
            format!("{}.{}", found.sheet, found.local),
            "Replaced the image of",
            found,
        ))
    }
}

/// The relationships of the image a picture shows, and of the SVG it is, where it is one.
pub(crate) type Related = (String, Option<String>);

/// The picture `id` filling `frame` (left, top, width, height, EMU) with the image `related`.
pub(crate) fn pictured(id: u64, (x, y, cx, cy): Frame, (embed, svg): &Related) -> Element {
    picture(&NewPicture {
        id,
        name: &picture_name(id, svg.is_some()),
        description: None,
        frame: Transform {
            x,
            y,
            cx,
            cy,
            ..Transform::default()
        },
        embed,
        svg: svg.as_deref(),
    })
}

/// A picture placed as 0.1's `add_picture` places one: the image (an SVG with its drawn
/// fallback) stored and related, its id drawn (`ppt_add_picture`, and `ppt_draft_slides`'s
/// pictures).
pub(crate) struct Placing<'a> {
    pub image: &'a Image,
    pub pictures: PictureInputs<'a>,
}

impl Placing<'_> {
    /// The picture 0.1's `add_picture` makes on `host` at `offset`, `size` EMU or its own
    /// size: an SVG's fallback drawn, the image and an SVG stored and related, its id drawn.
    pub(crate) fn placed(
        &self,
        working: &mut Working,
        host: &Host,
        (x, y): (i64, i64),
        size: Option<(i64, i64)>,
    ) -> Result<Placed, ToolError> {
        let (cx, cy) = match (self.image.svg_size()?, size) {
            (_, Some(size)) => size,
            (Some(Some((w, h))), None) => (natural(w), natural(h)),
            (Some(None), None) => {
                return Err(library(
                    "the SVG states no size (width, height or viewBox): pass width and height",
                    "box",
                ))
            }
            (None, None) => match image_pixel_size(&self.image.data).filter(|(w, h)| *w > 0 && *h > 0) {
                Some((w, h)) => (i64::from(w) * EMU_PER_PIXEL, i64::from(h) * EMU_PER_PIXEL),
                None => return Err(library("cannot read this image's size; pass width and height", "box")),
            },
        };
        let related = self.related(working, &host.part, (cx, cy))?;
        let id = working
            .new_shape_ids(&host.key, &host.part, 1)?
            .first()
            .copied()
            .ok_or_else(|| ToolError::internal("the ledger drew no id", WHERE))?;
        let element = pictured(id, (x, y, cx, cy), &related);
        Ok(Placed { id, element })
    }

    /// The image as a picture of `size` EMU on `part` shows it, an SVG's fallback drawn, stored and
    /// related from there.
    pub(crate) fn related(&self, working: &mut Working, part: &str, size: (i64, i64)) -> Result<Related, ToolError> {
        let png = if self.image.is_svg() {
            self.drawn(size)?
        } else {
            Arc::clone(&self.image.data)
        };
        self.stored(working, part, &png)
    }

    /// `png` (the image shown) stored and related from `part`, then the SVG where it is one:
    /// their relationships (0.1's order: the image's first).
    fn stored(&self, working: &mut Working, part: &str, png: &Arc<[u8]>) -> Result<Related, ToolError> {
        let Some(kind) = media_kind(png) else {
            return Err(library(
                format!("unsupported image format; expected one of {FORMATS}"),
                "image",
            ));
        };
        let internal = |e: ooxml_opc::OpcError| ToolError::internal(e.to_string(), WHERE);
        let package = working.package_now()?;
        let (package, media) = with_media(&package, png, kind).map_err(internal)?;
        let (mut package, embed) = with_image_relationship(&package, part, &media).map_err(internal)?;
        let mut svg = None;
        if self.image.is_svg() {
            let (stored, media) = with_svg_media(&package, &self.image.data).map_err(internal)?;
            let (related, rel) = with_image_relationship(&stored, part, &media).map_err(internal)?;
            package = related;
            svg = Some(rel);
        }
        working.adopt(&package)?;
        Ok((embed, svg))
    }

    /// The SVG's PNG fallback for a frame of `size` EMU, at [`FALLBACK_DPI`] (0.1's
    /// `svgpicture.rasterise`).
    fn drawn(&self, (cx, cy): (i64, i64)) -> Result<Arc<[u8]>, ToolError> {
        #[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
        let pixels = fallback_pixels(
            (
                cx as f64 * FALLBACK_DPI / EMU_PER_INCH,
                cy as f64 * FALLBACK_DPI / EMU_PER_INCH,
            ),
            1.0,
        );
        fallback(&self.image.data, pixels, &self.pictures).map_err(|m| library(m, "image"))
    }
}

impl PictureEdit<'_> {
    /// The empty picture placeholder `found` (`element`) filled with the picture (0.1's
    /// `insert_picture`): on a slide only, empty, with a box to fill.
    fn fill(
        &self,
        working: &mut Working,
        found: &Found,
        element: &Element,
    ) -> Result<(String, &'static str, Found), ToolError> {
        let address = format!("{}.{}", found.sheet, found.local);
        let Sheet::Slide(slide) = found.sheet else {
            let kind = if matches!(found.sheet, Sheet::Master(_)) {
                "master"
            } else {
                "layout"
            };
            return Err(library(
                format!("{address} is on a {kind}; fill the placeholder on a slide made on it"),
                "target",
            ));
        };
        if holds_text(element) {
            return Err(library(
                format!("{address} holds text; a picture placeholder takes a picture only when empty"),
                "target",
            ));
        }
        let Some(frame) = resolved_frame(working.deck(), working.office(), &found.part, &found.local) else {
            return Err(library(
                format!("{address} has no box to fill, its own or its layout's"),
                "target",
            ));
        };
        let host = Host {
            part: found.part.clone(),
            sheet: found.sheet.clone(),
            key: LedgerKey::Slide(slide),
        };
        let placed = self
            .placing
            .placed(working, &host, (frame.x, frame.y), Some((frame.cx, frame.cy)))?;
        let cut = crop((frame.cx, frame.cy), image_pixel_size(&self.placing.image.data));
        let tree = working.tree(&found.part)?;
        let index = ShapeIndex::of_part(tree.root());
        let path = index
            .find(&found.local)
            .map(|e| e.path.clone())
            .ok_or_else(|| ToolError::internal(format!("{address} went missing"), WHERE))?;
        let root = filling(tree.root(), &path, &placed.element, cut.as_ref())
            .ok_or_else(|| ToolError::internal(format!("{address} went missing"), WHERE))?;
        working.put(&found.part, tree.with_root(Arc::new(root)));
        let id = child(element, "nvSpPr")
            .and_then(|nv| child(nv, "cNvPr"))
            .and_then(|c| c.attribute(None, "id"))
            .map_or_else(|| placed.id.to_string(), str::to_owned);
        let filled = Found {
            part: found.part.clone(),
            sheet: found.sheet.clone(),
            local: id.clone(),
        };
        Ok((format!("{}.{id}", found.sheet), "Filled placeholder with", filled))
    }

    /// The picture `found` (`element`) shown the image (0.1's `replace_image`): its frame kept,
    /// or its height or width with the rest following the image from the anchor, or none.
    fn replace(
        &self,
        working: &mut Working,
        found: &Found,
        element: &Element,
        warnings: &mut Vec<String>,
    ) -> Result<(), ToolError> {
        let address = format!("{}.{}", found.sheet, found.local);
        if !has_blip(element) {
            return Err(library(
                format!("{address}: a picture has no image to replace"),
                "target",
            ));
        }
        let svg = self.placing.image.svg_size()?;
        let pixels: Option<(f64, f64)> = match svg {
            Some(native) => native,
            None => image_pixel_size(&self.placing.image.data).map(|(w, h)| (f64::from(w), f64::from(h))),
        };
        let bounds = resolved_frame(working.deck(), working.office(), &found.part, &found.local);
        let keep = self.args.keep.unwrap_or(AddPictureKeep::Frame);
        let frame = if keep == AddPictureKeep::Frame {
            None
        } else {
            let Some((pw, ph)) = pixels.filter(|(w, h)| *w != 0.0 && *h != 0.0) else {
                return Err(library(
                    "cannot read this image's size; keep='frame' needs none",
                    "keep",
                ));
            };
            let Some(b) = bounds else {
                return Err(library(format!("{address}: the picture has no frame to keep"), "keep"));
            };
            Some(kept_frame(
                &b,
                (pw, ph),
                keep,
                self.args.anchor.unwrap_or(AddPictureAnchor::TopLeft),
            ))
        };
        let png = match svg {
            Some(_) => {
                let size = match (&frame, &bounds) {
                    (Some(f), _) => (f.cx, f.cy),
                    (None, Some(b)) => (b.cx, b.cy),
                    (None, None) => {
                        return Err(library(
                            format!("{address}: the picture has no size to draw the SVG at"),
                            "target",
                        ))
                    }
                };
                self.placing.drawn(size)?
            }
            None => Arc::clone(&self.placing.image.data),
        };
        working.mutating(&found.part, &found.local)?;
        let (embed, svg) = self.placing.stored(working, &found.part, &png)?;
        let tree = working.tree(&found.part)?;
        if let Some(root) = with_shape(tree.root(), &found.local, |pic| reimaged(pic, &embed, svg.as_deref())) {
            working.put(&found.part, tree.with_root(Arc::new(root)));
        }
        if let Some(media) = media_of(working.deck(), &found.part, element) {
            self.stilled(working, found, element)?;
            warnings.push(format!(
                "{address} played {}: it is a still picture now, its {media} and its playback gone",
                if media == "video" { "a video" } else { "a sound" }
            ));
        }
        if let Some(frame) = frame {
            let inherited = bounds.unwrap_or_default();
            change_shape(working, &found.part, &found.local, |shape, a| {
                set_offset(transform_of(shape, a)?, a, Some(frame.x), Some(frame.y), &inherited);
                Some(())
            })?;
            followed(working, found, true)?;
            change_shape(working, &found.part, &found.local, |shape, a| {
                set_extent(transform_of(shape, a)?, a, Some(frame.cx), Some(frame.cy), &inherited);
                Some(())
            })?;
            followed(working, found, true)?;
        }
        Ok(())
    }
}

impl PictureEdit<'_> {
    /// The media picture `found` (`element` as it was) made a still picture (round 63): the
    /// media it links and embeds unlinked, the slide's timing nodes that play it gone; the media
    /// parts nothing else uses go as the edit settles (no orphan part).
    fn stilled(&self, working: &mut Working, found: &Found, element: &Element) -> Result<(), ToolError> {
        let tree = working.tree(&found.part)?;
        if let Some(root) = with_shape(tree.root(), &found.local, stilled) {
            working.put(&found.part, tree.with_root(Arc::new(root)));
        }
        let raw = child(element, "nvPicPr")
            .and_then(|nv| child(nv, "cNvPr"))
            .and_then(|c| c.attribute(None, "id"));
        if let Some(raw) = raw {
            let tree = working.tree(&found.part)?;
            let gone = std::collections::BTreeSet::from([raw.to_owned()]);
            if let Some(root) = ooxml_slides::timing::without_targets(tree.root(), &gone) {
                working.put(&found.part, tree.with_root(Arc::new(root)));
            }
        }
        Ok(())
    }
}

/// A picture's new frame for an image of `pixels` (0.1's `replace_image`): its height or its
/// width kept and the other in the image's proportions, or neither (the image at 96 dpi); the
/// frame's point `anchor` staying put. Rounded half to even, as 0.1 rounds.
#[allow(clippy::cast_precision_loss, reason = "EMU are far below 2^52")]
fn kept_frame(bounds: &Transform, (pw, ph): (f64, f64), keep: AddPictureKeep, anchor: AddPictureAnchor) -> Transform {
    let round = super::frames::whole;
    let (width, height) = (bounds.cx as f64, bounds.cy as f64);
    let (new_w, new_h) = match keep {
        AddPictureKeep::Height => (round(height * pw / ph), bounds.cy),
        AddPictureKeep::Width => (bounds.cx, round(width * ph / pw)),
        _ => (round(pw * EMU_PER_INCH / 96.0), round(ph * EMU_PER_INCH / 96.0)),
    };
    let (fx, fy) = anchor_point(anchor);
    Transform {
        x: round(bounds.x as f64 + (width - new_w as f64) * fx),
        y: round(bounds.y as f64 + (height - new_h as f64) * fy),
        cx: new_w,
        cy: new_h,
        ..Transform::default()
    }
}

/// Where in the frame an anchor is, as fractions of its width and height (0.1's `_ANCHORS`).
fn anchor_point(anchor: AddPictureAnchor) -> (f64, f64) {
    match anchor {
        AddPictureAnchor::TopLeft => (0.0, 0.0),
        AddPictureAnchor::Top => (0.5, 0.0),
        AddPictureAnchor::TopRight => (1.0, 0.0),
        AddPictureAnchor::Left => (0.0, 0.5),
        AddPictureAnchor::Center => (0.5, 0.5),
        AddPictureAnchor::Right => (1.0, 0.5),
        AddPictureAnchor::BottomLeft => (0.0, 1.0),
        AddPictureAnchor::Bottom => (0.5, 1.0),
        AddPictureAnchor::BottomRight => (1.0, 1.0),
    }
}

/// An SVG's own size in pixels as EMU (0.1's `size_emu`: `round(native * 914400 / 96)`).
fn natural(pixels: f64) -> i64 {
    super::frames::whole(pixels * EMU_PER_INCH / 96.0)
}

/// The content area of `host` (0.1's `content_area`): a slide's from its layout; a layout's
/// or a master's has no layout to read (0.1's `layout` is `None` there).
fn host_area(deck: &Deck, host: &Host) -> Result<(i64, i64, i64, i64), ToolError> {
    match deck.slides().iter().find(|e| e.part == host.part) {
        Some(entry) => slide_content_area(deck, entry).map_err(|e| ToolError::internal(e.to_string(), WHERE)),
        None => Ok(content_area(deck.size(), &[], &[])),
    }
}

/// A shape's placeholder type (`p:nvSpPr/p:nvPr/p:ph@type`).
fn placeholder_type(shape: &Element) -> Option<&str> {
    child(shape, "nvSpPr")
        .and_then(|nv| child(nv, "nvPr"))
        .and_then(|nv| child(nv, "ph"))
        .and_then(|ph| ph.attribute(None, "type"))
}

/// Whether a shape is a placeholder (`p:nvSpPr/p:nvPr/p:ph`).
fn is_placeholder(shape: &Element) -> bool {
    child(shape, "nvSpPr")
        .and_then(|nv| child(nv, "nvPr"))
        .and_then(|nv| child(nv, "ph"))
        .is_some()
}

/// Whether a shape holds text other than white space (0.1's `(self.text or "").strip()`).
fn holds_text(shape: &Element) -> bool {
    fn any_text(element: &Element) -> bool {
        (local(element) == "t" && !ooxml_xml::view::text(element).trim().is_empty())
            || element.child_elements().any(|c| any_text(c))
    }
    child(shape, "txBody").is_some_and(any_text)
}

/// The reply's data for the picture `found` as the edit has left it (`address`): its box,
/// its image's own size in pixels (an SVG's, rounded), whether it is an SVG.
fn reply_data(working: &Working, found: &Found, address: &str) -> Result<Value, ToolError> {
    let deck = working.deck_now()?;
    let frame = resolved_frame(&deck, working.office(), &found.part, &found.local).map(|t| (t.x, t.y, t.cx, t.cy));
    let element = found
        .element(&deck)
        .ok_or_else(|| ToolError::internal(format!("{address} went missing"), WHERE))?;
    let blip = child(&element, "blipFill").and_then(|f| child(f, "blip"));
    let embed = |e: &Element| {
        e.attributes()
            .iter()
            .find(|a| a.name.local() == "embed" && a.name.namespace() == Some(R))
            .map(|a| a.value.to_string())
    };
    let svg_blip = blip.and_then(|b| {
        child(b, "extLst")?
            .child_elements()
            .filter(|ext| ext.attribute(None, "uri") == Some(svg_picture::SVG_BLIP_EXT_URI))
            .find_map(|ext| {
                ext.child_elements()
                    .find(|e| e.name().is(Some(svg_picture::ASVG_NS), "svgBlip"))
            })
    });
    let package = deck.package();
    let relationships = package
        .relationships(&found.part)
        .map_err(|e| ToolError::internal(e.to_string(), WHERE))?;
    let bytes = |id: Option<String>| -> Option<Arc<[u8]>> {
        let part = relationships.get(&id?)?.target_part.clone()?;
        package.read(&part).ok().flatten()
    };
    let (native, svg) = match svg_blip.and_then(|s| bytes(embed(s))) {
        Some(svg) => {
            let native = svg_picture::read(&svg).ok().flatten();
            (native.map_or(Value::Null, |(w, h)| json!([whole(w), whole(h)])), true)
        }
        None => {
            let size = blip.and_then(|b| bytes(embed(b))).and_then(|b| image_pixel_size(&b));
            (size.map_or(Value::Null, |(w, h)| json!([w, h])), false)
        }
    };
    let mut data = Map::new();
    data.insert("address".into(), Value::from(address));
    data.insert("box".into(), box_pt(frame));
    data.insert("native_px".into(), native);
    if svg {
        data.insert("svg".into(), Value::Bool(true));
    }
    Ok(Value::Object(data))
}

/// Relationships' namespace.
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

#[cfg(test)]
mod tests;
