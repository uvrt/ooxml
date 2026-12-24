//! Owns: a placeholder named on its slide, for a call written before the slide's shape ids are
//! known (decision slide-placeholder-refs-2026-12-24): `s:257/title`, as `$page/title` reads
//! once `page` names the slide, is the shape's address (`257.2`), what follows kept
//! (`s:257/title/p1`), and `s:257.2` (`$page.2`) is `257.2` ([`named`]). The word after the
//! slide is read as a placeholder's type, then its idx, then its name, letter case apart.
//!
//! Must not: read an address of a slide's own parts (`s:257/notes`), or pick one placeholder
//! where the word names several.

use crate::read::sheet::{Shape, Sheet};
use ooxml_base::pyfmt::repr_str;
use ooxml_base::pystr::casefold;
use ooxml_slides::Deck;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::view::{attr, child, elements, local};

/// A slide's placeholder.
struct Holder {
    /// Its shape's address (`257.2`).
    address: String,
    /// Its type, `content` where it states none.
    kind: String,
    /// Its idx (0 where it states none).
    idx: String,
    name: String,
}

/// The address `value` stands for where it names a shape or a placeholder on a slide of
/// `deck`; `None` for any other value, which the tool reads as it is.
///
/// # Errors
/// `not_found` at `field` where the word names none of the slide's placeholders, or several,
/// listing them with their addresses; a slide that cannot be read, as an internal error.
pub fn named(deck: &Deck, value: &str, field: &str) -> Result<Option<String>, ToolError> {
    let bare = value.strip_prefix("s:").unwrap_or(value);
    let digits = bare.bytes().take_while(u8::is_ascii_digit).count();
    let (id, rest) = bare.split_at(digits);
    if rest.starts_with('.') && bare.len() < value.len() {
        return Ok(Some(bare.to_owned()));
    }
    let Some(rest) = rest.strip_prefix('/') else {
        return Ok(None);
    };
    let (word, steps) = rest.find('/').map_or((rest, ""), |at| rest.split_at(at));
    let slide = id.parse().ok().and_then(|id| deck.slide(id));
    let Some(slide) = slide.filter(|_| !word.is_empty() && word != "notes") else {
        return Ok(None);
    };
    let sheet =
        Sheet::of(deck, &slide.part).map_err(|e| ToolError::internal(e.to_string(), "tools-slides:placeholders"))?;
    let shapes = sheet.shapes();
    let holders: Vec<Holder> = shapes.iter().filter_map(|shape| holder(slide.id, shape)).collect();
    let found = matching(&holders, word);
    if let [one] = found.as_slice() {
        return Ok(Some(format!("{}{steps}", one.address)));
    }
    let listed: Vec<String> = holders
        .iter()
        .map(|h| format!("{} ({}, idx {}, {})", h.address, h.kind, h.idx, repr_str(&h.name)))
        .collect();
    let said = match (found.len(), listed.is_empty()) {
        (_, true) => "it has no placeholder".to_owned(),
        (0, _) => format!("its placeholders: {}", listed.join(", ")),
        (n, _) => format!(
            "{n} are {}: name one by its idx (s:{id}/{}); its placeholders: {}",
            repr_str(word),
            found.first().map_or("", |h| h.idx.as_str()),
            listed.join(", ")
        ),
    };
    let way_out = WayOut::names(holders.into_iter().map(|h| h.address));
    Err(ToolError::refusal(
        Refusal::NotFound,
        format!("slide s:{id} has no one placeholder {}; {said}", repr_str(word)),
        way_out.unwrap_or_else(|| WayOut::one("ppt_read_slides".into())),
    )
    .at(field))
}

/// `shape` as a placeholder of the slide `id`, where it is one with an address.
fn holder(id: u32, shape: &Shape<'_>) -> Option<Holder> {
    let ph = shape.placeholder.filter(|_| shape.top)?;
    let nv = elements(shape.element).find(|e| local(e).starts_with("nv"));
    let name = nv.and_then(|nv| child(nv, "cNvPr")).and_then(|c| attr(c, "name"));
    Some(Holder {
        address: format!("{id}.{}", shape.local.as_deref()?),
        kind: shape.placeholder_type().unwrap_or("content").to_owned(),
        idx: attr(ph, "idx").unwrap_or("0").to_owned(),
        name: name.unwrap_or_default().to_owned(),
    })
}

/// The placeholders `word` names: those of the type it is, else of the type it also stands
/// for, else of that idx, else of that name.
fn matching<'h>(holders: &'h [Holder], word: &str) -> Vec<&'h Holder> {
    let word = casefold(word.trim());
    // `body` and `content` are each what a slide's body text goes in, as ppt_add_slide's body
    let also: &[&str] = match word.as_str() {
        "title" => &["ctrtitle"],
        "body" => &["content", "obj"],
        "content" => &["obj", "body"],
        _ => &[],
    };
    let of = |wanted: &dyn Fn(&Holder) -> bool| -> Vec<&'h Holder> { holders.iter().filter(|h| wanted(h)).collect() };
    [
        of(&|h| casefold(&h.kind) == word),
        of(&|h| also.contains(&casefold(&h.kind).as_str())),
        of(&|h| h.idx == word),
        of(&|h| casefold(h.name.trim()) == word),
    ]
    .into_iter()
    .find(|found| !found.is_empty())
    .unwrap_or_default()
}
