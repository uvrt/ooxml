//! Owns: a deck's pictures as pptx-agent 0.1 writes them (its `Slide.add_picture`,
//! `Shape.replace_image` and `Shape.insert_picture`): an image stored once under `ppt/media`
//! ([`with_media`]: a part holding the same bytes, of the same type, reused, else
//! `imageN.<ext>` with its type declared as `add_part` declares one), an SVG beside it
//! ([`with_svg_media`]), the image's format by its signature ([`media_kind`],
//! `sniff_image_extension`); a new `p:pic` ([`picture`]: "Picture N" with its aspect locked, or
//! for an SVG "Graphic N" unlocked as PowerPoint names an inserted SVG, its blip stretched
//! over its frame, the SVG behind the blip's extension); a picture shown another image
//! ([`reimaged`]: the blip's image and SVG replaced, its crop dropped); and an empty picture
//! placeholder filled ([`filling`]: the picture taking the placeholder's `p:ph`, id, name and
//! place, cropped to its box by [`crop`]); a picture's media rewritten in place where only
//! its sheet shows it ([`rewritten_own`], 0.1's `_rewrite_own`) or pointed at a part of its own
//! ([`with_embed`]).
//!
//! Must not: draw an SVG's fallback (the tool hands it in), draw an id (the ledger's), decide
//! a frame, or release a relationship (the edit settles its parts).

use crate::ids::ShapeIndex;
use crate::new_parts::{a, p, A, R};
use crate::new_shapes::adopt_placeholder;
use crate::reshape::{element_at, node_path, replaced_at, shape_at, with_shape};
use ooxml_drawingml::shape_props::{preset_geometry, xfrm, Transform};
use ooxml_drawingml::svg_picture::{ASVG_NS, SVG_BLIP_EXT_URI, SVG_CONTENT_TYPE};
use ooxml_opc::write::{part_with_bytes, unused_name, with_declared, with_relationship};
use ooxml_opc::{OpcError, Package};
use ooxml_xml::owned::Owned;
use ooxml_xml::view::child;
use ooxml_xml::{Element, Name, Node, QName};
use std::sync::Arc;

/// The relationship type of a picture (an SVG's too, as PowerPoint writes it).
pub const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
/// Where a deck keeps its pictures.
const MEDIA: &str = "ppt/media";

/// An image's extension and content type by its signature (0.1's `sniff_image_extension`
/// and `IMAGE_CONTENT_TYPES`): PNG, JPEG, GIF, BMP or TIFF; `None` for any other.
#[must_use]
pub fn media_kind(data: &[u8]) -> Option<(&'static str, &'static str)> {
    const KINDS: [(&[u8], &str, &str); 7] = [
        (b"\x89PNG\r\n\x1a\n", "png", "image/png"),
        (b"\xff\xd8\xff", "jpeg", "image/jpeg"),
        (b"GIF87a", "gif", "image/gif"),
        (b"GIF89a", "gif", "image/gif"),
        (b"BM", "bmp", "image/bmp"),
        (b"II*\x00", "tiff", "image/tiff"),
        (b"MM\x00*", "tiff", "image/tiff"),
    ];
    KINDS
        .iter()
        .find(|(signature, _, _)| data.starts_with(signature))
        .map(|(_, extension, kind)| (*extension, *kind))
}

/// `package` with `data` stored under `ppt/media` as 0.1's `add_image` stores it: a part
/// there holding the same bytes, of `kind`'s type, reused; else `imageN.<ext>`, the lowest
/// number free for that name, its type declared. The package and the part's name.
///
/// # Errors
/// When a part cannot be read, or the content types are not XML.
pub fn with_media(
    package: &Package,
    data: &Arc<[u8]>,
    (extension, content_type): (&str, &str),
) -> Result<(Package, String), OpcError> {
    stored(package, data, extension, content_type)
}

/// `package` with the SVG `data` stored under `ppt/media` as 0.1's `svgpicture.store` stores
/// it: a part there holding the same bytes, of the SVG type, reused; else `imageN.svg`.
///
/// # Errors
/// As [`with_media`].
pub fn with_svg_media(package: &Package, data: &Arc<[u8]>) -> Result<(Package, String), OpcError> {
    stored(package, data, "svg", SVG_CONTENT_TYPE)
}

fn stored(
    package: &Package,
    data: &Arc<[u8]>,
    extension: &str,
    content_type: &str,
) -> Result<(Package, String), OpcError> {
    if let Some(found) = part_with_bytes(package, data, MEDIA)? {
        if package.content_types()?.of(&found) == Some(content_type) {
            return Ok((package.clone(), found));
        }
    }
    let name = unused_name(package, &format!("{MEDIA}/image{{n}}.{extension}"));
    let made = with_declared(&package.with_bytes(&name, Arc::clone(data)), &name, content_type)?;
    Ok((made, name))
}

/// `package` with an image relationship from `source` to `media` (one already there
/// reused) and its id.
///
/// # Errors
/// When the relationships part is not XML.
pub fn with_image_relationship(package: &Package, source: &str, media: &str) -> Result<(Package, String), OpcError> {
    with_relationship(package, source, REL_IMAGE, media)
}

/// What a new picture is.
#[derive(Debug, Clone, Copy)]
pub struct NewPicture<'a> {
    /// Its `cNvPr@id`, from the ledger.
    pub id: u64,
    /// Its name ([`picture_name`] where the call gives none).
    pub name: &'a str,
    /// Its text for screen readers (`descr`).
    pub description: Option<&'a str>,
    /// Its place and size.
    pub frame: Transform,
    /// The relationship of the image it shows (an SVG's PNG fallback).
    pub embed: &'a str,
    /// The relationship of the SVG it is, where it is one.
    pub svg: Option<&'a str>,
}

/// The name PowerPoint gives a new picture whose `cNvPr@id` is `id`: "Picture N", an SVG
/// "Graphic N" (N one below the id).
#[must_use]
pub fn picture_name(id: u64, svg: bool) -> String {
    format!("{} {}", if svg { "Graphic" } else { "Picture" }, id.saturating_sub(1))
}

/// A new picture (0.1's `add_picture`): no stamp (0.1 writes none on a picture it adds); its
/// aspect locked, unless it is an SVG (PowerPoint leaves an inserted SVG's unlocked); its blip
/// stretched over the frame; a rectangle.
#[must_use]
pub fn picture(new: &NewPicture<'_>) -> Element {
    let mut properties = p("cNvPr")
        .with_attr("id", &new.id.to_string())
        .with_attr("name", new.name);
    if let Some(description) = new.description.filter(|d| !d.is_empty()) {
        properties.set_attr("descr", description);
    }
    let locks = if new.svg.is_some() {
        a("picLocks")
    } else {
        a("picLocks").with_attr("noChangeAspect", "1")
    };
    let non_visual = p("nvPicPr")
        .with(properties)
        .with(p("cNvPicPr").with(locks))
        .with(p("nvPr"));
    let mut blip = a("blip").with_ns_attr(("r", R), "embed", new.embed);
    if let Some(svg) = new.svg {
        attach_svg(&mut blip, svg);
    }
    let fill = p("blipFill").with(blip).with(a("stretch").with(a("fillRect")));
    let a_name: Name = Arc::new(QName::new(Some("a"), "a", Some(A)));
    let shape_properties = p("spPr")
        .with(xfrm(&a_name, &a_name, "xfrm", &new.frame))
        .with(preset_geometry(&a_name, "rect", &[]));
    p("pic").with(non_visual).with(fill).with(shape_properties).close()
}

/// The blip's SVG extension pointed at `rel` (0.1's `attach`): the `asvg:svgBlip` there given
/// it, else one written as PowerPoint writes it (`xmlns:asvg` on the `svgBlip`) in a new
/// extension, last in the blip's `a:extLst` (made where it has none).
fn attach_svg(blip: &mut Owned, rel: &str) {
    let a_name = blip.name().clone();
    if let Some(list) = blip.child("extLst") {
        for (place, _) in list.elements() {
            let Some(ext) = list.at(place) else { continue };
            if ext.attr("uri") != Some(SVG_BLIP_EXT_URI) {
                continue;
            }
            let held = ext
                .elements()
                .into_iter()
                .find(|(at, _)| ext.read(*at).is_some_and(|e| e.name().is(Some(ASVG_NS), "svgBlip")));
            if let Some(found) = held.and_then(|(at, _)| ext.at(at)) {
                found.set_ns_attr(("r", R), "embed", rel);
                return;
            }
        }
    }
    let svg_blip = Owned::named(Some("asvg"), "svgBlip", Some(ASVG_NS))
        .declaring("asvg", ASVG_NS)
        .with_ns_attr(("r", R), "embed", rel);
    let ext = Owned::like(&a_name, "ext")
        .with_attr("uri", SVG_BLIP_EXT_URI)
        .with(svg_blip);
    blip.child_or_insert("extLst", None, || Owned::like(&a_name, "extLst"))
        .push(ext);
}

/// The blip's SVG extension removed, and an `a:extLst` it leaves empty (0.1's `drop`).
fn drop_svg(blip: &mut Owned) {
    let Some(at) = blip.place("extLst") else { return };
    let Some(list) = blip.at(at) else { return };
    for (place, _) in list.elements().into_iter().rev() {
        if list
            .read(place)
            .is_some_and(|e| e.attribute(None, "uri") == Some(SVG_BLIP_EXT_URI))
        {
            list.remove(place);
        }
    }
    if list.elements().is_empty() {
        blip.remove(at);
    }
}

/// A shape's picture fill of the image `embed`, stretched over its frame, as PowerPoint keeps
/// one (`crates/ooxml-oracle/powerpoint/observations/media-fill.json`, `Stretched`: saved as
/// written); `a` names DrawingML's namespace as the shape's properties spell it.
#[must_use]
pub fn picture_fill(a: &Name, embed: &str) -> Owned {
    Owned::like(a, "blipFill")
        .with_attr("dpi", "0")
        .with_attr("rotWithShape", "1")
        .with(Owned::like(a, "blip").with_ns_attr(("r", R), "embed", embed))
        .with(Owned::like(a, "srcRect"))
        .with(Owned::like(a, "stretch").with(Owned::like(a, "fillRect")))
}

/// A picture fill (`a:blipFill`) showing the image `embed` in place of its own: the blip's
/// `r:embed` that, its `r:link` and SVG extension gone; how it is stretched or tiled and its
/// crop kept. `false` where it has no blip.
pub fn refilled(fill: &mut Owned, embed: &str) -> bool {
    let Some(blip) = fill.child("blip") else {
        return false;
    };
    blip.set_ns_attr(("r", R), "embed", embed);
    blip.remove_ns_attr(R, "link");
    drop_svg(blip);
    true
}

/// The media a picture's non-visual properties name (`p:nvPr`'s children).
const MEDIA_FILES: [&str; 5] = ["videoFile", "quickTimeFile", "audioFile", "wavAudioFile", "audioCd"];
/// The extension of `p:nvPr` that embeds a picture's media (`p14:media`).
const MEDIA_EXT_URI: &str = "{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}";

/// The picture `pic` as a still picture (round 63: its image replaced): the media its
/// `p:nvPr` links and embeds and its click action that plays them gone; `None` where it plays
/// none. The timing nodes that play it are the slide's ([`crate::timing`]); the parts only it
/// used go as the edit settles.
#[must_use]
pub fn stilled(pic: &Element) -> Option<Element> {
    let mut owned = Owned::open(pic);
    let nv = owned.child("nvPicPr")?;
    let mut changed = false;
    if let Some(info) = nv.child("cNvPr") {
        if let Some(at) = info.place("hlinkClick") {
            if info
                .read(at)
                .and_then(|h| h.attribute(None, "action").map(str::to_owned))
                .as_deref()
                == Some("ppaction://media")
            {
                info.remove_with_space(at);
                changed = true;
            }
        }
    }
    let properties = nv.child("nvPr")?;
    for (place, name) in properties.elements().into_iter().rev() {
        if MEDIA_FILES.contains(&name.as_str()) {
            properties.remove_with_space(place);
            changed = true;
        }
    }
    if let Some(at) = properties.place("extLst") {
        if let Some(list) = properties.at(at) {
            for (place, _) in list.elements().into_iter().rev() {
                if list
                    .read(place)
                    .is_some_and(|e| e.attribute(None, "uri") == Some(MEDIA_EXT_URI))
                {
                    list.remove_with_space(place);
                    changed = true;
                }
            }
            if list.elements().is_empty() {
                properties.remove_with_space(at);
            }
        }
    }
    changed.then(|| owned.close())
}

/// The picture `pic` showing the image `embed` and, where `svg` names one, that SVG (0.1's
/// `replace_image`): the blip's `r:embed` that, its `r:link` gone, its SVG extension dropped
/// and attached again for an SVG, the crop (`a:srcRect`) dropped; `None` where it has no blip.
#[must_use]
pub fn reimaged(pic: &Element, embed: &str, svg: Option<&str>) -> Option<Element> {
    let mut owned = Owned::open(pic);
    let fill = owned.child("blipFill")?;
    let blip = fill.child("blip")?;
    blip.set_ns_attr(("r", R), "embed", embed);
    blip.remove_ns_attr(R, "link");
    drop_svg(blip);
    if let Some(svg) = svg {
        attach_svg(blip, svg);
    }
    if let Some(at) = fill.place("srcRect") {
        fill.remove(at);
    }
    Some(owned.close())
}

/// What [`rewritten_own`] made: the package, and the part's root where other elements on it
/// were pointed at a copy of the original.
#[derive(Debug, Clone)]
pub struct Rewritten {
    /// The part rewritten: only the source related to it.
    pub media: String,
    /// The package with the part rewritten (and the copy stored and related).
    pub package: Package,
    /// The source part's root with its other references retargeted at the copy, where
    /// there were any.
    pub root: Option<Element>,
}

/// `data` written over the part that the picture `local` of `root` (the part `source`'s) shows
/// through its blip's `r:embed` (or, where `svg`, its SVG blip's), as 0.1's `_rewrite_own`
/// does: only where that part has `content_type` and only `source` relates to it. Any other
/// attribute of `root` that names it is given a copy of the original (named by `template`,
/// related as an image), as PowerPoint splits a shared picture; the relationships they leave
/// behind are the edit's to release. `None` where it does not rewrite (the caller then gives
/// the picture a part of its own).
///
/// The picture is found by its local id, never by node identity: the parser shares equal
/// small subtrees, so two pictures showing the same media may be one node.
///
/// # Errors
/// When a part cannot be read, or the content types or relationships are not XML.
pub fn rewritten_own(
    package: &Package,
    source: &str,
    root: &Element,
    (local, svg): (&str, bool),
    data: &Arc<[u8]>,
    content_type: &str,
    template: &str,
) -> Result<Option<Rewritten>, OpcError> {
    let Some(id) = embed_of(root, local, svg) else {
        return Ok(None);
    };
    let rels = package.relationships(source)?;
    let Some(part) = rels.get(id).and_then(|r| r.target_part.clone()) else {
        return Ok(None);
    };
    if !package.has_part(&part) || package.content_types()?.of(&part) != Some(content_type) {
        return Ok(None);
    }
    let sources = ooxml_opc::release::relationship_sources(package, &part);
    if sources.iter().any(|(from, _)| from != source) {
        return Ok(None);
    }
    let ids: Vec<&str> = sources.iter().map(|(_, id)| id.as_str()).collect();
    let mut package = package.clone();
    let mut retargeted = None;
    // (the picture's own embed is one of the names; any other is another element showing it)
    if naming(root, &ids) > 1 {
        let original = package.read(&part)?.unwrap_or_else(|| Arc::from(Vec::new()));
        let copy = unused_name(&package, template);
        let stored = with_declared(&package.with_bytes(&copy, original), &copy, content_type)?;
        let (related, copy_id) = with_image_relationship(&stored, source, &copy)?;
        package = related;
        // every name pointed at the copy, then the picture's own embed back (`pointed` builds
        // every node anew, so the picture is one node again)
        retargeted = with_embed(&pointed(root, &ids, &copy_id), local, svg, id);
        if retargeted.is_none() {
            return Ok(None);
        }
    }
    Ok(Some(Rewritten {
        media: part.clone(),
        package: package.with_bytes(&part, Arc::clone(data)),
        root: retargeted,
    }))
}

/// The `r:embed` of the picture `local`'s blip (or, where `svg`, its SVG blip) in `root`.
fn embed_of<'r>(root: &'r Element, local: &str, svg: bool) -> Option<&'r str> {
    let index = ShapeIndex::of_part(root);
    let pic = shape_at(root, &index.find(local)?.path)?;
    let blip = child(child(pic, "blipFill")?, "blip")?;
    let holder = if svg {
        child(blip, "extLst")?
            .child_elements()
            .filter(|ext| ext.attribute(None, "uri") == Some(SVG_BLIP_EXT_URI))
            .find_map(|ext| ext.child_elements().find(|e| e.name().is(Some(ASVG_NS), "svgBlip")))
            .map(AsRef::as_ref)?
    } else {
        blip
    };
    holder.attribute(Some(R), "embed")
}

/// How many attributes of `element` and its descendants name one of `ids`.
fn naming(element: &Element, ids: &[&str]) -> usize {
    element.attributes().iter().filter(|a| ids.contains(&&*a.value)).count()
        + element.child_elements().map(|c| naming(c, ids)).sum::<usize>()
}

/// `element` with every attribute naming one of `ids` naming `copy` instead, every node
/// built anew.
fn pointed(element: &Element, ids: &[&str], copy: &str) -> Element {
    let attributes = element
        .attributes()
        .iter()
        .map(|a| {
            let mut a = a.clone();
            if ids.contains(&&*a.value) {
                a.value = copy.into();
            }
            a
        })
        .collect();
    let children = element
        .children()
        .iter()
        .map(|node| match node {
            Node::Element(child) => Node::Element(Arc::new(pointed(child, ids, copy))),
            other => other.clone(),
        })
        .collect();
    Element::new(
        element.name().clone(),
        element.namespaces().to_vec(),
        attributes,
        children,
    )
}

/// `root` with the picture `local`'s blip (or, where `svg`, its SVG blip) showing the
/// relationship `id`; `None` where there is no such picture or blip.
#[must_use]
pub fn with_embed(root: &Element, local: &str, svg: bool, id: &str) -> Option<Element> {
    with_shape(root, local, |pic| {
        let mut owned = Owned::open(pic);
        let blip = owned.child("blipFill")?.child("blip")?;
        if svg {
            let list = blip.child("extLst")?;
            let at = list
                .elements()
                .into_iter()
                .find(|(at, name)| {
                    name == "ext"
                        && list
                            .read(*at)
                            .is_some_and(|e| e.attribute(None, "uri") == Some(SVG_BLIP_EXT_URI))
                })?
                .0;
            list.at(at)?.child("svgBlip")?.set_ns_attr(("r", R), "embed", id);
        } else {
            blip.set_ns_attr(("r", R), "embed", id);
        }
        Some(owned.close())
    })
}

/// Whether `pic` has a blip (0.1's `_blip`: an image to replace).
#[must_use]
pub fn has_blip(pic: &Element) -> bool {
    child(pic, "blipFill").and_then(|f| child(f, "blip")).is_some()
}

/// The crop that fills a box `(width, height)` with an image of `pixels`, centred (0.1's
/// outline `_crop`, a picture placeholder's way): `a:srcRect`'s `l` and `r` (a wider image),
/// or `t` and `b`; none where either is unknown or they share their proportions.
#[must_use]
pub fn crop((width, height): (i64, i64), pixels: Option<(u32, u32)>) -> Option<[(&'static str, String); 2]> {
    let (w, h) = pixels.filter(|(w, h)| *w > 0 && *h > 0)?;
    if width == 0 || height == 0 {
        return None;
    }
    #[allow(clippy::cast_precision_loss)]
    let (image, frame) = (f64::from(w) / f64::from(h), width as f64 / height as f64);
    if (image - frame).abs() < 1e-6 {
        return None;
    }
    #[allow(clippy::cast_possible_truncation)]
    let cut = |share: f64| ((1.0 - share) * 100_000.0 / 2.0).round_ties_even() as i64;
    Some(if image > frame {
        let cut = cut(frame / image).to_string();
        [("l", cut.clone()), ("r", cut)]
    } else {
        let cut = cut(image / frame).to_string();
        [("t", cut.clone()), ("b", cut)]
    })
}

/// `pic` (a new picture) cropped by `crop`: an `a:srcRect` before its stretch (0.1's
/// outline `_add_picture` and `insert_picture`); `None` where it has no blip fill.
pub fn cropped(pic: &mut Owned, crop: &[(&'static str, String); 2]) -> Option<()> {
    let fill = pic.child("blipFill")?;
    let a_name = fill.read_child("blip").map(|b| b.name().clone())?;
    let mut rect = Owned::like(&a_name, "srcRect");
    for (side, value) in crop {
        rect.set_attr(side, value);
    }
    if let Some(at) = fill.place("stretch") {
        fill.insert(at, rect);
    }
    Some(())
}

/// `root` (a slide's part) with the empty picture placeholder at `path` (a `p:sp`) replaced
/// by `pic` (0.1's `insert_picture`): `pic` cropped to its box by `crop` (an `a:srcRect`
/// before its stretch), taking the placeholder's `p:ph` (its type and idx, first in its
/// `p:nvPr`), its picture locks `noGrp` and `noChangeAspect` (0.1's `_adopt_placeholder`), and
/// the placeholder's `cNvPr@id` and `name`, in its place; `None` where `path` names no shape.
#[must_use]
pub fn filling(
    root: &Element,
    path: &[usize],
    pic: &Element,
    crop: Option<&[(&'static str, String); 2]>,
) -> Option<Element> {
    let nodes = node_path(root, path)?;
    let old = element_at(root, &nodes)?;
    let old_properties = child(old, "nvSpPr").and_then(|nv| child(nv, "cNvPr"));
    let ph = child(old, "nvSpPr")
        .and_then(|nv| child(nv, "nvPr"))
        .and_then(|nv| child(nv, "ph"));
    let mut owned = Owned::open(pic);
    if let Some(crop) = crop {
        cropped(&mut owned, crop)?;
    }
    // 0.1 keeps an idx only where it is a number (`int(idx)`, written back as `str`)
    let idx = ph
        .and_then(|ph| ph.attribute(None, "idx"))
        .filter(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|i| i.parse::<i64>().ok());
    let kind = ph.and_then(|ph| ph.attribute(None, "type"));
    adopt_placeholder(&mut owned, kind, idx)?;
    let non_visual = owned.child("nvPicPr")?;
    if let (Some(old), Some(properties)) = (old_properties, non_visual.child("cNvPr")) {
        for name in ["id", "name"] {
            if let Some(value) = old.attribute(None, name) {
                properties.set_attr(name, value);
            }
        }
    }
    replaced_at(root, &nodes, owned.close())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_known_by_its_signature() {
        assert_eq!(media_kind(b"\x89PNG\r\n\x1a\nrest"), Some(("png", "image/png")));
        assert_eq!(media_kind(b"\xff\xd8\xff\xe0"), Some(("jpeg", "image/jpeg")));
        assert_eq!(media_kind(b"MM\x00*"), Some(("tiff", "image/tiff")));
        assert_eq!(media_kind(b"<svg"), None);
    }

    #[test]
    fn a_placeholder_crops_the_image_to_its_box() {
        // a tall image in a wide box: top and bottom cut, as 0.1's `_crop`
        assert_eq!(
            crop((6_172_200, 4_873_625), Some((20, 60))),
            Some([("t", "36840".to_owned()), ("b", "36840".to_owned())])
        );
        assert_eq!(
            crop((100, 100), Some((64, 32))),
            Some([("l", "25000".to_owned()), ("r", "25000".to_owned())])
        );
        assert_eq!(crop((100, 50), Some((64, 32))), None);
        assert_eq!(crop((100, 50), None), None);
    }

    /// `root` with `children` appended to its shape tree.
    fn with_shapes(root: &Element, shapes: Vec<Element>) -> Element {
        let rebuilt = |e: &Element, children: Vec<Node>| {
            Element::new(
                e.name().clone(),
                e.namespaces().to_vec(),
                e.attributes().to_vec(),
                children,
            )
        };
        let common = child(root, "cSld").unwrap();
        let tree = child(common, "spTree").unwrap();
        let mut kids = tree.children().to_vec();
        kids.extend(shapes.into_iter().map(|s| Node::Element(Arc::new(s))));
        let in_common = |n: &Node| match n.as_element() {
            Some(e) if std::ptr::eq(&**e, tree) => Node::Element(Arc::new(rebuilt(tree, kids.clone()))),
            _ => n.clone(),
        };
        let common = rebuilt(common, common.children().iter().map(in_common).collect());
        let mut common = Some(common);
        let in_root = |n: &Node| match n.as_element() {
            Some(e) if e.name().local() == "cSld" => Node::Element(Arc::new(common.take().unwrap())),
            _ => n.clone(),
        };
        let children = root.children().iter().map(in_root).collect();
        rebuilt(root, children)
    }

    /// Two pictures showing one SVG whose blip fill is one node (the parser shares equal small
    /// subtrees): the one rewritten keeps its part, the other is given a copy of the original.
    #[test]
    fn a_picture_sharing_its_node_with_another_is_still_told_apart() {
        const DECK: &[u8] = include_bytes!("../tests/fixtures/authoring-integration.pptx");
        let package = Package::open(Arc::from(DECK), &ooxml_opc::Limits::default()).unwrap();
        let slide = crate::Deck::read(package.clone()).unwrap().slides()[0].part.clone();
        let root = Arc::clone(package.tree(&slide).unwrap().unwrap().root());
        let (old, new): (Arc<[u8]>, Arc<[u8]>) = (Arc::from(&b"<svg/>"[..]), Arc::from(&b"<svg id='new'/>"[..]));
        let (stored, svg) = with_svg_media(&package, &old).unwrap();
        let (package, svg_id) = with_image_relationship(&stored, &slide, &svg).unwrap();
        let frame = Transform::default();
        let new_picture = |id| NewPicture {
            id,
            name: "Graphic",
            description: None,
            frame,
            embed: "rId999",
            svg: Some(&svg_id),
        };
        let first = picture(&new_picture(901));
        let second = picture(&new_picture(902));
        // the second's blip fill the very node of the first's
        let second = Element::new(
            second.name().clone(),
            second.namespaces().to_vec(),
            second.attributes().to_vec(),
            second
                .children()
                .iter()
                .zip(first.children().iter())
                .map(|(own, theirs)| match own.as_element() {
                    Some(e) if e.name().local() == "blipFill" => theirs.clone(),
                    _ => own.clone(),
                })
                .collect(),
        );
        let root = with_shapes(&root, vec![first, second]);
        let svg_embed = |root: &Element, local: &str| embed_of(root, local, true).map(str::to_owned);
        let fill = |local: &str| {
            let index = ShapeIndex::of_part(&root);
            child(shape_at(&root, &index.find(local).unwrap().path).unwrap(), "blipFill").unwrap() as *const Element
        };
        assert_eq!(fill("901"), fill("902"), "one node");

        let made = rewritten_own(
            &package,
            &slide,
            &root,
            ("901", true),
            &new,
            SVG_CONTENT_TYPE,
            "ppt/media/image{n}.svg",
        )
        .unwrap()
        .unwrap();
        let after = made.root.expect("the other picture pointed at a copy");
        assert_eq!(svg_embed(&after, "901").as_deref(), Some(svg_id.as_str()));
        let copy_id = svg_embed(&after, "902").unwrap();
        assert_ne!(copy_id, svg_id);
        let rels = made.package.relationships(&slide).unwrap();
        let copy = rels.get(&copy_id).and_then(|r| r.target_part.clone()).unwrap();
        assert_eq!(made.package.read(&svg).unwrap().unwrap(), new);
        assert_eq!(made.package.read(&copy).unwrap().unwrap(), old);
    }

    #[test]
    fn a_new_picture_is_named_by_its_kind() {
        assert_eq!(picture_name(6, false), "Picture 5");
        assert_eq!(picture_name(6, true), "Graphic 5");
    }
}
