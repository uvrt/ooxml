//! Owns: what a deck tool's slide argument names, as pptx-agent 0.1's tools read it -- the
//! slide (`s:256`, or the bare `256`: [`slide_at`]), or for new shapes a slide, a layout
//! (`L2`) or a master (`M0`) whose shapes every slide built on it shows ([`host_at`]) -- with
//! 0.1's refusals: `not_found` listing the slides (a bare number that is a position says which
//! slide is there, never taking it), or the layouts and masters.
//!
//! Must not: read a shape, or change the deck.

use ooxml_base::pyfmt::repr_str;
use ooxml_slides::{Deck, LedgerKey, Sheet, SlideEntry, Template};
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::Value;

/// Where new shapes go: a slide's, a layout's or a master's shape tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Host {
    /// Its part.
    pub part: String,
    /// Its sheet: what its shapes' addresses start with (`256`, `L2`, `M0`).
    pub sheet: Sheet,
    /// The ledger its new shape ids are drawn from.
    pub key: LedgerKey,
}

impl Host {
    /// Its address as a reply prints it: `s:256`, `L2` (0.1's `place`).
    pub(crate) fn place(&self) -> String {
        match self.sheet {
            Sheet::Slide(id) => format!("s:{id}"),
            _ => self.sheet.to_string(),
        }
    }

    /// The address of its shape `local`: `256.3`, `L2.7`.
    pub(crate) fn address(&self, local: &str) -> String {
        format!("{}.{local}", self.sheet)
    }

    /// This host found again on `deck`, the version a prepare runs on (another writer may
    /// have taken it out, or another editor's version moved it, since the call read the
    /// deck): its slide by id, its layout or master by key. A prepare finds its target again
    /// before it draws an id, so a host gone is refused with nothing drawn.
    ///
    /// # Errors
    /// `not_found` at `field` where it is gone ([`slide_again`], [`host_at`]).
    pub(crate) fn again(&self, deck: &Deck, field: &str) -> Result<Host, ToolError> {
        match self.sheet {
            Sheet::Slide(id) => Ok(Host {
                part: slide_again(deck, id, field)?.part.clone(),
                sheet: self.sheet.clone(),
                key: self.key.clone(),
            }),
            _ => host_at(deck, &self.sheet.to_string(), field),
        }
    }
}

/// The slide `id` a call named, found again on `deck`, the version a prepare runs on.
///
/// # Errors
/// `not_found` at `field` where another writer took it out after the call read it, as where
/// the call read it so (listing the slides there are).
pub(crate) fn slide_again<'d>(deck: &'d Deck, id: u32, field: &str) -> Result<&'d SlideEntry, ToolError> {
    deck.slide(id)
        .ok_or_else(|| crate::text::missing_slide(deck, &id.to_string(), &format!("s:{id}"), field))
}

/// The layout `part` a call chose, found again on `deck`, the version a prepare runs on.
///
/// # Errors
/// `not_found` at `field` where it was deleted after the call read the deck, listing the
/// layouts there are; a deck whose layouts cannot be read, as an internal error.
pub(crate) fn layout_again(deck: &Deck, part: &str, field: &str) -> Result<Template, ToolError> {
    let layouts = deck
        .layouts()
        .map_err(|e| ToolError::internal(e.to_string(), "tools-slides:place"))?;
    if let Some(found) = layouts.iter().find(|t| t.part == part) {
        return Ok(found.clone());
    }
    let options = layouts
        .iter()
        .take(50)
        .map(|t| Value::from(format!("{} ({})", t.key, t.name)))
        .collect();
    Err(ToolError::refusal(
        Refusal::NotFound,
        format!("the layout {} was deleted since the call read the deck", repr_str(part)),
        WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("describe"))),
    )
    .at(field))
}

/// The slide `address` names (`s:256`, or the bare `256`), as 0.1's `slide`; the refusal at
/// `field`.
///
/// # Errors
/// `not_found` listing the slides.
pub(crate) fn slide_at<'d>(deck: &'d Deck, address: &str, field: &str) -> Result<&'d SlideEntry, ToolError> {
    let text = address.trim();
    let head = text.strip_prefix("s:").unwrap_or(text).trim();
    let wanted = digits(head).then(|| head.parse::<u64>().ok()).flatten();
    if let Some(entry) = wanted.and_then(|w| deck.slides().iter().find(|s| u64::from(s.id) == w)) {
        return Ok(entry);
    }
    let ids: Vec<u32> = deck.slides().iter().map(|s| s.id).collect();
    let mut message = format!("no slide {}", repr_str(address));
    let position = digits(text).then(|| text.parse::<usize>().ok()).flatten();
    if let Some(id) = position.and_then(|n| n.checked_sub(1)).and_then(|k| ids.get(k)) {
        message = format!(
            "no slide id {text} (a bare number here is an id, s:{text}); slide {text} is s:{id}: write 's:{id}'"
        );
    }
    let options = ids.iter().take(50).map(|id| Value::from(format!("s:{id}"))).collect();
    let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    Err(ToolError::refusal(Refusal::NotFound, message, way_out).at(field))
}

/// Where new shapes go (0.1's `host`): the layout or master `address` starts with (`L2`,
/// `L2.5`), else the slide it names; the refusal at `field`.
///
/// # Errors
/// `not_found` listing the layouts and masters, or the slides ([`slide_at`]); a deck whose
/// layouts cannot be read, as an internal error.
pub(crate) fn host_at(deck: &Deck, address: &str, field: &str) -> Result<Host, ToolError> {
    let head = address.split('/').next().unwrap_or_default();
    let head = head.split('.').next().unwrap_or_default();
    let Some(sheet) = Sheet::parse(head).filter(Sheet::is_template) else {
        let entry = slide_at(deck, address, field)?;
        return Ok(Host {
            part: entry.part.clone(),
            sheet: Sheet::Slide(entry.id),
            key: LedgerKey::Slide(entry.id),
        });
    };
    let internal = |e: ooxml_slides::SlidesError| ToolError::internal(e.to_string(), "tools-slides:place");
    match deck.template(&sheet).map_err(internal)? {
        Some(template) => Ok(Host {
            key: LedgerKey::Part(template.part.clone()),
            part: template.part,
            sheet,
        }),
        None => {
            let masters = deck.masters().map_err(internal)?;
            let layouts = deck.layouts().map_err(internal)?;
            let options: Vec<Value> = masters
                .iter()
                .chain(&layouts)
                .take(50)
                .map(|t| Value::from(format!("{} ({})", t.key, t.name)))
                .collect();
            let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
            Err(ToolError::refusal(
                Refusal::NotFound,
                format!("no layout or master {}", repr_str(address)),
                way_out,
            )
            .at(field))
        }
    }
}

/// Whether `text` is one or more ASCII digits.
fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests;
