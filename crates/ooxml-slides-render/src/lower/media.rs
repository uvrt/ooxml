//! Owns: the pictures a slide's drawables carry, loaded from the package: a picture bullet's
//! image (`a:buBlip`), which `ooxml_slides_layout::Fitting::drawable` leaves as its media type
//! with no data, read through its relationship -- in the part that states it, else the layer's
//! -- and embedded as base64.
//!
//! Must not: decide whether a picture is drawable (the fitting does: a picture of a type
//! pptx2svg 0.3.10 cannot embed, or one that cannot be read, is no bullet there).

use ooxml_drawingml::drawable::{Bullet, TextBody};
use ooxml_slides::Deck;
use ooxml_slides_layout::text::ResolvedBody;

/// The bytes of the part relationship `rel` of `part` names.
fn related(deck: &Deck, part: &str, rel: &str) -> Option<std::sync::Arc<[u8]>> {
    let package = deck.package();
    let target = package.relationships(part).ok()?.get(rel)?.target_part.clone()?;
    package.read(&target).ok()?
}

/// Each picture bullet of `body` (drawn from `resolved`, its paragraphs one for one) given its
/// image, read in `part` where its paragraph's style does not name its own.
pub fn picture_bullets(deck: &Deck, resolved: &ResolvedBody, part: Option<&str>, body: &mut TextBody) {
    for (source, paragraph) in resolved.paragraphs.iter().zip(&mut body.paragraphs) {
        let (Some((rel, owner)), Some(Bullet::Picture { data, .. })) =
            (&source.picture_bullet, paragraph.properties.bullet.as_mut())
        else {
            continue;
        };
        if let Some(bytes) = owner.as_deref().or(part).and_then(|at| related(deck, at, rel)) {
            data.clear();
            ooxml_scene::base64::encode_into(&bytes, data);
        }
    }
}
