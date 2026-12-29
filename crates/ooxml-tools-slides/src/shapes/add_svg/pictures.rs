//! Owns: the images a drawing names (an `image`'s `href`) and the pictures made of them. Each image is
//! found before the edit ([`Shown::of`]): an image blob of the session or an asset of the application's
//! catalogue. A name of either that is not there refuses the call, all such names at once with those
//! nearest; any other address is told, since nothing here fetches or opens one, and the rest is made. In
//! the edit an image is stored and related once for each colour and size ([`Shown::stored`]), at most
//! [`PIXELS`] of fallbacks in all, and each picture's element made ([`element`]).
//!
//! Must not: fetch anything, find a place or a size, or recolour or draw an SVG itself.

use super::super::add_picture::{drawn_pixels, Image, Placing, Related};
use super::super::glued::drawingml_like;
use super::super::{emu, icon};
use super::{paint, Kind, Node, WHERE};
use crate::call::DeckCall;
use crate::edit::Working;
use crate::FIND_ASSET;
use ooxml_drawingml::shape_props::{set_adjustments, set_preset, Transform};
use ooxml_drawingml::svg_design::{addresses, Alt, Known, Note, Picture, MAX_SHAPES};
use ooxml_schema::orders::local::BLIP_FILL;
use ooxml_slides::pictures::{media_kind, picture, NewPicture};
use ooxml_tools::assets::{Assets, Wanted, MAX_QUERIES};
use ooxml_tools::blobs::Blob;
use ooxml_tools::{ErrorCode, Refusal, ToolError, TryCall, WayOut};
use ooxml_tools_pictures::PictureInputs;
use ooxml_xml::owned::Owned;
use ooxml_xml::Element;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The most pixels the PNG fallbacks of a drawing come to: about three seconds' drawing.
const PIXELS: f64 = 64e6;
/// The most names a refusal gives (no more are looked for), the nearest it gives for each, and how much of
/// a name is looked for, in characters.
const LISTED: usize = MAX_QUERIES;
const NEAREST: usize = 4;
const LONGEST: usize = 60;

/// The images a drawing names, by the address it gives each; for one that is not made, why.
pub(super) struct Shown(HashMap<String, Result<Image, Cow<'static, str>>>);

/// What an address names: an image, nothing that is opened here and why, or an image that is not there.
enum Found {
    Image(Image),
    Not(Cow<'static, str>),
    Missing(Missing),
}

/// The name of an image that is not there, whether it is an asset's, and the nearest there are.
struct Missing {
    name: String,
    asset: bool,
    nearest: Vec<String>,
}

/// What `address` names in the call's catalogue and among `blobs`, the session's images.
///
/// # Errors
/// An asset that is there and cannot be had.
fn find(address: &str, call: &DeckCall<'_>, blobs: &[Blob]) -> Result<Found, ToolError> {
    let (scheme, rest) = address.split_once(':').unwrap_or(("", address));
    let scheme = scheme.to_ascii_lowercase();
    let name = match scheme.as_str() {
        "asset" | "blob" => rest.trim(),
        _ => address,
    };
    let blob = blobs.iter().find(|b| b.handle == name || b.name == name);
    if let Some(blob) = blob.filter(|_| scheme != "asset") {
        return Ok(Found::Image(Image::read(blob.data.clone())));
    }
    let handle = scheme == "blob" || name.strip_prefix('b').is_some_and(|n| n.parse::<u32>().is_ok());
    // (a word that is no file's may be an asset's, as `ppt_add_picture` takes it)
    let word = scheme.is_empty() && !handle && !name.is_empty() && !name.contains(['.', '/']);
    let mut missing = Missing {
        name: name.chars().take(LONGEST).collect(),
        asset: true,
        nearest: Vec::new(),
    };
    if let Some(assets) = call.pictures.assets.filter(|_| word || scheme == "asset") {
        return match assets.fetch(name, "svg", FIND_ASSET) {
            Ok(found) => Ok(Found::Image(Image::read(found.data))),
            Err(error) if error.code() == ErrorCode::Refusal(Refusal::NotFound) => {
                missing.nearest = near(assets, &missing.name);
                Ok(Found::Missing(missing))
            }
            Err(error) => Err(error),
        };
    }
    if handle || scheme == "asset" {
        missing.asset = false;
        missing.nearest = blobs.iter().map(|b| b.handle.clone()).take(NEAREST).collect();
        return Ok(Found::Missing(missing));
    }
    let asset = if call.pictures.assets.is_some() {
        " or an asset (asset:ID)"
    } else {
        ""
    };
    let mut why = format!("no address is fetched or opened: name an image blob the application gives (b1){asset}");
    if scheme == "data" {
        why.push_str(", or place the whole SVG with ppt_add_picture");
    }
    Ok(Found::Not(why.into()))
}

/// The assets nearest `name`: those with its words, else with the catalogue's words most like them.
fn near(assets: &dyn Assets, name: &str) -> Vec<String> {
    let find = |words: String| {
        let (queries, limit) = (vec![words], NEAREST);
        let wanted = Wanted {
            queries,
            style: None,
            limit,
            listed: limit,
        };
        let found = assets.find(&wanted).unwrap_or_default().found;
        found.into_iter().next().unwrap_or_default()
    };
    let mut found = find(name.to_owned());
    if found.matches.is_empty() {
        found = find(found.closest.join(" "));
    }
    found
        .matches
        .into_iter()
        .map(|m| format!("asset:{}", m.asset.id))
        .collect()
}

/// The refusal of the names in `missing`, each with those nearest.
fn none_of(missing: &[Missing], call: &DeckCall<'_>, field: &str) -> ToolError {
    let each = missing.iter().map(|m| match m.nearest.as_slice() {
        [] => format!("{:?}", m.name),
        nearest => format!("{:?} (nearest: {})", m.name, nearest.join(", ")),
    });
    let mut message = format!(
        "the SVG names images that are not there: {}",
        each.collect::<Vec<_>>().join("; ")
    );
    if missing.len() == LISTED {
        message.push_str("; there may be more");
    }
    let assets: Vec<&str> = missing.iter().filter(|m| m.asset).map(|m| m.name.as_str()).collect();
    let (mut tool, mut arguments, mut fill) = (call.tool, call.arguments.clone(), vec![field.to_owned()]);
    // (the SVG is long: the call is given back without it)
    arguments.remove(field);
    if !assets.is_empty() {
        (tool, fill) = (FIND_ASSET, Vec::new());
        arguments = [("queries".to_owned(), Value::from(assets))].into_iter().collect();
    }
    let again = TryCall {
        tool: tool.to_owned(),
        arguments,
        fill,
    };
    let nearest: BTreeSet<&String> = missing.iter().flat_map(|m| &m.nearest).collect();
    let way_out = match WayOut::names(nearest.into_iter().cloned()) {
        Some(names) => names.and_call(again),
        None => WayOut::call(again),
    };
    ToolError::refusal(Refusal::NotFound, message, way_out).at(field)
}

impl Shown {
    /// The images the SVG `root` names, found for `call`, whose argument `field` it is.
    ///
    /// # Errors
    /// Names of images that are not there; an asset that is and cannot be had.
    pub(super) fn of(root: &Element, call: &DeckCall<'_>, field: &str) -> Result<Shown, ToolError> {
        let blobs = call.blobs.map_or_else(Vec::new, |blobs| {
            let all = blobs.listed().into_iter().filter_map(|(handle, _)| blobs.blob(&handle));
            all.filter(|b| b.mime.starts_with("image/")).collect()
        });
        let named = addresses(root).map_err(|e| {
            ToolError::refusal(Refusal::InvalidArguments, e.0, WayOut::one("ppt_add_picture".into())).at(field)
        })?;
        let (mut shown, mut missing) = (HashMap::new(), Vec::new());
        for address in named {
            let image = match find(address, call, &blobs).map_err(|e| e.at(field))? {
                Found::Image(image) => match image.own_size() {
                    Err(error) => Err(error.message().to_owned().into()),
                    Ok(_) if !image.is_svg() && media_kind(&image.data).is_none() => {
                        Err("its image is in no format a deck holds: PNG, JPEG, GIF, BMP or TIFF".into())
                    }
                    Ok(_) => Ok(image),
                },
                Found::Not(why) => Err(why),
                Found::Missing(name) => {
                    missing.push(name);
                    if missing.len() == LISTED {
                        break;
                    }
                    continue;
                }
            };
            shown.insert(address.to_owned(), image);
        }
        if missing.is_empty() {
            Ok(Shown(shown))
        } else {
            Err(none_of(&missing, call, field))
        }
    }

    /// What is known of the image at `address`, as the SVG's reader asks it.
    pub(super) fn known(&self, address: &str) -> Result<Known, Cow<'static, str>> {
        match self.0.get(address) {
            Some(Ok(image)) => Ok(Known {
                size: image.own_size().ok().flatten(),
                vector: image.is_svg(),
            }),
            Some(Err(why)) => Err(why.clone()),
            None => Err("it was not looked for".into()),
        }
    }

    /// Stores what each picture of `nodes` shows and relates it from the slide `part`. An SVG that takes no
    /// colour keeps its own, which `notes` say.
    ///
    /// # Errors
    /// Fallbacks of more than [`PIXELS`], at `field`; as [`Placing::related`].
    pub(super) fn stored(
        &self,
        working: &mut Working,
        (part, field): (&str, &str),
        pictures: PictureInputs<'_>,
        nodes: &mut [Node],
        notes: &mut Vec<Note>,
    ) -> Result<(), ToolError> {
        let mut all = Vec::new();
        each_picture(nodes, &mut all);
        within_pixels(&all).map_err(|e| e.at(field))?;
        let mut colours: HashMap<String, icon::Colour> = HashMap::new();
        let mut stored: HashMap<Key, Related> = HashMap::new();
        for (label, picture, related) in all {
            let key = key(picture);
            if !stored.contains_key(&key) {
                let (address, fill, size) = &key;
                let image = self.0.get(address).and_then(|found| found.as_ref().ok());
                let image = image.ok_or_else(|| ToolError::internal(format!("no image {address:?}"), WHERE))?;
                let mut own = None;
                if !fill.is_empty() {
                    let colour = match colours.entry(fill.clone()) {
                        Entry::Occupied(held) => held.into_mut(),
                        Entry::Vacant(free) => {
                            free.insert(icon::Colour::of(fill, true, working, part).map_err(|e| e.at(field))?)
                        }
                    };
                    own = colour.on(image).unwrap_or_else(|_| {
                        notes.push(Note {
                            label,
                            what: "its SVG takes no colour: the picture keeps its own".into(),
                            size: 0.0,
                            missing: false,
                        });
                        None
                    });
                }
                let image = own.as_ref().unwrap_or(image);
                let made = Placing { image, pictures }.related(working, part, *size);
                stored.insert(key.clone(), made.map_err(|e| e.at(field))?);
            }
            *related = stored.get(&key).cloned();
        }
        Ok(())
    }
}

/// What tells one stored image from another: its address, its colour, and how large it is on the slide with what
/// its frame leaves out, EMU, which its fallback is drawn at.
type Key = (String, String, (i64, i64));

fn key(picture: &Picture) -> Key {
    let ([left, top, right, bottom], [_, _, w, h]) = (picture.cut, picture.frame);
    let fill = picture.fill.as_ref().map(paint::written).unwrap_or_default();
    let size = (emu(w / (1.0 - left - right)), emu(h / (1.0 - top - bottom)));
    (picture.image.clone(), fill, size)
}

/// A picture among the nodes: its id or its image's address, what it is, and what it shows once stored.
type Made<'n> = (String, &'n mut Picture, &'n mut Option<Related>);

fn each_picture<'n>(nodes: &'n mut [Node], out: &mut Vec<Made<'n>>) {
    for node in nodes {
        match &mut node.kind {
            Kind::Picture(picture, related) => {
                out.push((node.ids.first().unwrap_or(&picture.image).clone(), picture, related));
            }
            Kind::Group(members) => each_picture(members, out),
            Kind::Shape(..) | Kind::Text(_) => {}
        }
    }
}

/// Refuses pictures whose fallbacks come to more than [`PIXELS`], with the large ones and the size that would
/// do for each.
fn within_pixels(all: &[Made<'_>]) -> Result<(), ToolError> {
    let mut sizes = BTreeMap::new();
    for (label, picture, _) in all.iter().filter(|(_, picture, _)| picture.vector) {
        let key = key(picture);
        let ((w, h), less) = drawn_pixels(key.2);
        sizes.insert(key, (f64::from(w) * f64::from(h), (label, picture.frame, less)));
    }
    // (as many small ones as a drawing may have are within it)
    #[allow(clippy::cast_precision_loss, reason = "a few hundred")]
    let small = PIXELS / MAX_SHAPES as f64;
    let (large, small): (Vec<_>, Vec<_>) = sizes.into_values().partition(|(pixels, ..)| *pixels > small);
    let [large_all, small_all] = [&large, &small].map(|all| all.iter().map(|(pixels, ..)| pixels).sum::<f64>());
    if large_all + small_all <= PIXELS {
        return Ok(());
    }
    let times = ((PIXELS - small_all) / large_all).sqrt();
    let (mut own, mut would_do) = (Vec::new(), Vec::new());
    for (_, (label, [_, _, w, h], less)) in large.iter().take(LISTED) {
        let sized = |times: f64| format!("{label} {} x {} pt", (w * times).floor(), (h * times).floor());
        own.push(sized(1.0));
        would_do.push(sized(times * less));
    }
    let message = format!(
        "the PNGs behind the SVG's pictures come to {:.0} million pixels, at most {:.0}: {}; {} would do",
        (large_all + small_all) / 1e6,
        PIXELS / 1e6,
        own.join(", "),
        would_do.join(", ")
    );
    let way_out = WayOut::names(would_do).unwrap_or_else(|| WayOut::one("ppt_add_picture".into()));
    Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out))
}

/// The alternative text of `node`; of a group that is a picture on its tile the picture's, where it has none:
/// PowerPoint reads a group out as one object, by its own.
pub(super) fn alt_of(node: &Node) -> &Alt {
    match &node.kind {
        Kind::Group(members) if node.alt == Alt::default() => match members.as_slice() {
            [tile, icon] if matches!((&tile.kind, &icon.kind), (Kind::Shape(_, None), Kind::Picture(..))) => &icon.alt,
            _ => &node.alt,
        },
        _ => &node.alt,
    }
}

/// The element of the picture `node`, `made`, that shows `related`.
pub(super) fn element(node: &Node, made: &Picture, (embed, svg): &Related) -> Element {
    let [flip_h, flip_v] = made.flips;
    let element = picture(&NewPicture {
        id: node.id,
        name: &node.name,
        description: None,
        frame: Transform {
            flip_h,
            flip_v,
            ..paint::framed(made.frame, made.degrees)
        },
        embed,
        svg: svg.as_deref(),
    });
    let a = drawingml_like(&element);
    let share = |v: f64| paint::whole(v * 100_000.0);
    let mut owned = Owned::open(&element);
    if let Some(properties) = owned.child("spPr") {
        set_preset(properties, &a, made.outline);
        if let Some(corner) = made.corner {
            // (a rounded rectangle has this one)
            let _ = set_adjustments(properties, &a, made.outline, &[("adj".to_owned(), corner)]);
        }
    }
    if let Some(fill) = owned.child("blipFill") {
        if let Some(blip) = fill.child("blip").filter(|_| made.alpha < 0.9995) {
            blip.insert(
                0,
                Owned::like(&a, "alphaModFix").with_attr("amt", &share(made.alpha).to_string()),
            );
        }
        let sides = ["l", "t", "r", "b"].into_iter().zip(made.cut.map(share));
        let cut: Vec<_> = sides.filter(|(_, part)| *part > 0).collect();
        if !cut.is_empty() {
            let one = |rect: Owned, (side, part): (&str, i64)| rect.with_attr(side, &part.to_string());
            fill.insert_ordered(Some(BLIP_FILL), cut.into_iter().fold(Owned::like(&a, "srcRect"), one));
        }
    }
    owned.close()
}
