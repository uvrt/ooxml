//! Owns: how a slide's text says that it takes no ligatures, as PowerPoint draws letters
//! (`powerpoint/observations/text-ligatures.json`): on each `<text>`, so that it goes where
//! a shape's drawing goes (the live view builds a page of its own) and no picture inherits
//! it; and `normal` on a span of a script whose letters join, whose faces may keep the forms
//! it needs among their standard ligatures.
//!
//! In `style`: browsers take the property from no attribute of its own.
//!
//! Must not: choose by face, or change where a line breaks (the layout measures letters one
//! by one).

use crate::rules::DrawingRules;
use ooxml_scene::markup::{Attr, Child, Element, Tag, Value};

/// Whether `ch` belongs to a script written with joined or stacked letters (Hebrew and
/// Arabic to the Indic scripts, Thai, Tibetan, Myanmar, Khmer and Mongolian), or joins an
/// emoji sequence.
pub(super) fn joins(ch: char) -> bool {
    matches!(u32::from(ch),
        0x0590..=0x109F | 0x1200..=0x137F | 0x1700..=0x18AF | 0x1900..=0x1AFF | 0x1B00..=0x1C7F
        | 0x1CD0..=0x1CFF | 0x200C..=0x200D | 0xA800..=0xA95F | 0xA980..=0xAAFF | 0xABC0..=0xABFF
        | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE | 0x10A00..=0x10FFF | 0x11000..=0x11FFF
        | 0x1E800..=0x1EFFF | 0x1F1E6..=0x1F1FF | 0x1F3FB..=0x1F3FF)
}

const KEPT: &str = "font-variant-ligatures:normal";
const NONE: &str = "font-variant-ligatures:none";
const UNKERNED: &str = "font-kerning:none";

/// `text`, a `<text>` element, taking no ligatures where `rules` say so; and where no span of it is
/// kerned ([`unkerned`]) saying so once, in their place.
pub fn apart(mut text: Element, rules: &DrawingRules) -> Element {
    if !rules.no_ligatures {
        return text;
    }
    let (mut unkerned, mut other) = (false, false);
    each_span(&mut text, &mut |span| {
        let says = span.attrs.iter().any(|a| says_unkerned(a).is_some());
        unkerned |= says;
        // (one character, or characters with a place each, are not kerned whatever is said)
        other |= !says && flows(span);
    });
    if !unkerned || other {
        return text.word("style", NONE);
    }
    each_span(&mut text, &mut |span| {
        for attr in &mut span.attrs {
            if let Some(rest) = says_unkerned(attr) {
                attr.value = Value::Word(rest);
            }
        }
        span.attrs
            .retain(|a| !matches!(&a.value, Value::Word(w) if a.name == "style" && w.is_empty()));
    });
    text.word("style", &format!("{NONE};{UNKERNED}"))
}

/// `each` done to every span under `element`, in a link too.
fn each_span(element: &mut Element, each: &mut dyn FnMut(&mut Element)) {
    for child in element.children.iter_mut().flatten() {
        if let Child::Element(child) = child {
            if child.tag == Tag::Tspan {
                each(child);
            }
            each_span(child, each);
        }
    }
}

/// What `attr` says beside that its span is not kerned, where it says that.
fn says_unkerned(attr: &Attr) -> Option<String> {
    let Value::Word(word) = &attr.value else { return None };
    let rest = word.strip_suffix(UNKERNED).filter(|_| attr.name == "style")?;
    Some(rest.trim_end_matches(';').to_owned())
}

/// Whether `span` holds two characters or more that a viewer sets one after the other.
fn flows(span: &Element) -> bool {
    let placed = span
        .attrs
        .iter()
        .any(|a| a.name == "x" && matches!(a.value, Value::Nums(_)));
    let mut characters = span.children.iter().flatten().map(|child| match child {
        Child::Text(text) => text.chars().count(),
        Child::Element(_) => 0,
    });
    !placed && characters.any(|n| n > 1)
}

/// What a span of `text` says to keep the ligatures its script needs.
pub fn kept(text: &str, rules: &DrawingRules) -> Option<Attr> {
    (rules.no_ligatures && text.chars().any(joins)).then(|| Attr {
        name: "style",
        value: Value::Word(KEPT.to_owned()),
    })
}

/// `styles`, a span's, saying that its letters are not kerned (in `style` too: browsers and the
/// raster read the property from no attribute of its own).
pub(super) fn unkerned(styles: &mut Vec<Attr>) {
    let keeps = styles.iter().any(|a| a.name == "style");
    styles.retain(|a| a.name != "style");
    let value = if keeps {
        format!("{KEPT};{UNKERNED}")
    } else {
        UNKERNED.to_owned()
    };
    styles.push(Attr {
        name: "style",
        value: Value::Word(value),
    });
}
