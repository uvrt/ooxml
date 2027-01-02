//! Owns: which of an SVG's attributes and CSS properties are read, on which elements, and what is
//! said of the others: one table. A name that is not in it is said to be left out, so that none
//! is dropped without a word; what no slide can show anything of (a cursor, `aria-label`) is in
//! it as such.
//!
//! Must not: read a property (its reader does), or say more of a value than whether it is the
//! default or cannot be read.

use super::looks::takes;
use super::picture::is_image;
use super::tile::{Of, BOX};
use super::{flow, Reader};
use std::borrow::Cow;
use std::str::FromStr;
use svgtypes::{Length, TransformListParser};

/// Words said of an element.
pub(super) type Said = Cow<'static, str>;

/// The most names of one element said to be left out.
const NAMES: usize = 30;

/// What is read, by the elements it is read on (`""`: every one).
const READ: [(&str, &str); 18] = [
    ("", super::INHERITED),
    ("", "id style class transform opacity display filter href"),
    ("rect", "x y width height rx ry vector-effect pathLength"),
    ("circle", "cx cy r vector-effect pathLength"),
    ("ellipse", "cx cy rx ry vector-effect pathLength"),
    ("line", "x1 y1 x2 y2 vector-effect pathLength"),
    ("polyline", "points vector-effect pathLength"),
    ("polygon", "points vector-effect pathLength"),
    ("path", "d vector-effect pathLength"),
    ("text", "x y dx dy inline-size"),
    ("tspan", "x y dx dy"),
    ("svg", "x y width height viewBox preserveAspectRatio"),
    ("use", "x y width height"),
    (
        "image",
        "x y width height preserveAspectRatio object-fit src alt border-radius",
    ),
    (
        "linearGradient",
        "x1 y1 x2 y2 gradientUnits gradientTransform spreadMethod",
    ),
    (
        "radialGradient",
        "cx cy r fx fy gradientUnits gradientTransform spreadMethod",
    ),
    ("stop", "offset stop-color stop-opacity"),
    ("marker", "markerWidth markerUnits viewBox refX"),
];

/// What changes nothing a slide shows, or nothing on the element that says it.
const QUIET: &str = "baseProfile version lang role tabindex focusable cursor pointer-events touch-action user-select \
                     will-change shape-rendering text-rendering image-rendering color-rendering color-interpolation \
                     color-interpolation-filters color-scheme clip-rule enable-background isolation overflow \
                     transition target rel type download flood-color flood-opacity lighting-color stop-color \
                     stop-opacity orient refY markerHeight box-sizing max-width max-height min-width min-height \
                     margin zoomAndPan contentScriptType contentStyleType crossorigin";

/// Names that begin so say something to programs, not to eyes.
const QUIET_FAMILIES: [&str; 3] = ["aria-", "data-", "-inkscape-"];

/// What is left out, in words that help: the names, the values that change nothing, the words,
/// and whether something is missing (else it is there, not exactly). [`Reader::text`] and
/// [`super::paint`] say some of what is read only in part themselves.
const LEFT: [(&str, &str, &str, bool); 26] = [
    // (one read is taken apart as the styles are)
    ("font", "", "font is read in a style, with a size and a family", false),
    ("clip-path", "none", "clip-path is not made: the shape is whole", true),
    ("mask", "none", "mask is not made: the shape is whole", true),
    (
        "transform-origin transform-box",
        "",
        "transform-origin is not read: use rotate(angle x y)",
        true,
    ),
    ("mix-blend-mode", "normal", "mix-blend-mode is not made", true),
    (
        "translate rotate scale",
        "none",
        "translate, rotate and scale are read in transform only",
        true,
    ),
    (
        "background background-color background-image",
        "none transparent",
        "a background is not made: draw a rect first",
        true,
    ),
    (
        "onclick onload onmouseover animation animation-name",
        "none",
        STILL,
        true,
    ),
    ("word-spacing", "normal 0 0px 0em", "word-spacing is left out", false),
    (
        "textLength lengthAdjust",
        "",
        "textLength is not read: text has its own width",
        false,
    ),
    (
        "writing-mode",
        "horizontal-tb lr lr-tb",
        "text is made across, not down",
        false,
    ),
    (
        "baseline-shift alignment-baseline",
        "baseline auto 0",
        "a small shift within a line is not made",
        false,
    ),
    (
        "font-variant font-variant-caps font-variant-numeric font-variant-ligatures font-feature-settings",
        "normal none",
        "font-variant is left out (small capitals, special figures)",
        false,
    ),
    (
        "font-stretch font-width font-variation-settings",
        "normal 100%",
        "font-stretch is left out: name a narrow face",
        false,
    ),
    ("text-shadow", "none", "text is made without a shadow", true),
    (
        "text-align",
        "start left",
        "text-align is not read: text-anchor aligns, inline-size wraps",
        false,
    ),
    (
        "shape-inside shape-subtract shape-padding shape-margin",
        "none auto 0",
        "shape-inside is not read: inline-size wraps text",
        false,
    ),
    (
        "direction unicode-bidi",
        "ltr normal",
        "text is made left to right",
        false,
    ),
    ("text-overflow", "clip", "text is not cut off", false),
    ("stroke-miterlimit", "4 8 10", "stroke-miterlimit is left out", false),
    (
        "paint-order",
        "normal fill",
        "paint-order is left out: an outline is over the fill",
        false,
    ),
    (
        "fr",
        "0 0%",
        "fr is not read: a radial gradient begins at its focus",
        false,
    ),
    (
        "stroke-alignment",
        "center",
        "an outline is on the edge, half inside",
        false,
    ),
    ("backdrop-filter", "none", "backdrop-filter is not made", true),
    (
        "systemLanguage requiredFeatures requiredExtensions",
        "",
        "drawn for every reader",
        false,
    ),
    (
        "tab-size hyphens word-break overflow-wrap",
        "normal manual 8",
        "lines end between words",
        false,
    ),
];

/// The properties that are one length, or several.
const LENGTHS: &str =
    "x y dx dy width height rx ry cx cy r x1 y1 x2 y2 inline-size font-size letter-spacing stroke-width";

fn among(names: &str, name: &str) -> bool {
    names.split(' ').any(|n| n == name)
}

/// What is said of `name`, which an element `tag` states as `value`; `None` for nothing.
pub(super) fn said_of(tag: &str, name: &str, value: &str) -> Option<(Said, bool)> {
    let tag = if is_image(tag) { "image" } else { tag };
    if (tag, name) == ("image", "clip-path") && value != "none" {
        let round = "clip-path is not made on a picture: border-radius rounds one, 50% to an ellipse";
        return Some((round.into(), true));
    }
    // (what is inherited is read, and left out in part: its row is looked at first)
    if let Some((_, plain, words, missing)) = LEFT.iter().find(|(names, ..)| among(names, name)) {
        let own = name == "rotate" && matches!(tag, "text" | "tspan");
        return match (own, among(plain, value) || value == "inherit") {
            (true, _) => Some(("letters are not turned one by one".into(), false)),
            (_, true) => None,
            _ => Some(((*words).into(), *missing)),
        };
    }
    let other = ["overline", "blink", "wavy", "dotted", "dashed", "double"];
    if name == "text-decoration" && other.iter().any(|v| value.contains(v)) {
        return Some((
            "text is underlined or struck through by a plain line only".into(),
            false,
        ));
    }
    if READ
        .iter()
        .any(|(on, names)| (on.is_empty() || *on == tag) && among(names, name))
    {
        return unreadable(name, value).then(|| {
            let words = format!("{name} cannot be read: write numbers, in no unit or px, em, pt or %");
            (words.into(), false)
        });
    }
    if among(QUIET, name) || QUIET_FAMILIES.iter().any(|f| name.starts_with(f)) {
        return None;
    }
    if name == "look" && takes(tag) {
        return None;
    }
    let words = match (tag, name) {
        (_, "look") => "a look is for a shape, an image, a text or a g".into(),
        ("text" | "tspan", "width" | "inline-size") => "a text's width is its inline-size, stated on the text".into(),
        _ => {
            let name: String = name.chars().take(40).collect();
            format!("{name} is left out").into()
        }
    };
    Some((words, false))
}

/// Whether `name` is read on an element `tag` to draw it (not as a name of it, nor as the words an
/// image has).
pub(super) fn reads(tag: &str, name: &str) -> bool {
    let tag = if is_image(tag) { "image" } else { tag };
    let on = |(on, names): &(&str, &str)| (on.is_empty() || *on == tag) && among(names, name);
    !matches!(name, "id" | "class" | "alt") && READ.iter().any(on)
}

/// Whether nothing can be made of `value`, which `name` has.
fn unreadable(name: &str, value: &str) -> bool {
    if matches!(value, "inherit" | "initial" | "unset" | "auto" | "none") {
        return false;
    }
    match name {
        "transform" => TransformListParser::from(value).any(|t| t.is_err()),
        "letter-spacing" if value == "normal" => false,
        "font-size" if matches!(value, "smaller" | "larger") => false,
        _ if among(LENGTHS, name) => value
            .split([',', ' ', '\n', '\t'])
            .filter(|v| !v.is_empty())
            .any(|v| Length::from_str(v).is_err()),
        _ => false,
    }
}

/// Why nothing moves.
const STILL: &str = "scripts and animations are not made: the drawing stands still";

/// Why an element `tag`, which no shape is like, is not made.
pub(super) fn foreign(tag: &str) -> Cow<'static, str> {
    match tag {
        "foreignObject" => "HTML is not made: use text and shapes".into(),
        "script" | "set" | "animate" | "animateMotion" | "animateTransform" => STILL.into(),
        _ => format!(
            "{} is not an element made into a shape",
            tag.chars().take(40).collect::<String>()
        )
        .into(),
    }
}

impl Reader<'_, '_> {
    /// Notes what `at` states that is not read, or that no shape has.
    pub(super) fn unread(&mut self, at: usize, label: &str) {
        // (an element a `use` draws many times is looked through once)
        let found = match self.unread.get(&at) {
            Some(found) => found.clone(),
            None => {
                let mut found: Vec<(Said, bool)> = Vec::new();
                if let Some(node) = self.document.node(at) {
                    let mut names: Vec<&str> = node.names().collect();
                    names.sort_unstable();
                    let placed = node.parent.is_some_and(|p| flow::holds(&self.document, p));
                    let roles = (flow::holds(&self.document, at), placed);
                    // (an icon that is its tile has what a box has)
                    let tile = self.dressings.tile(at).is_some_and(|tile| tile.of == Of::Image);
                    let all = names.into_iter().filter(|n| !(tile && among(BOX, n))).filter_map(|n| {
                        let value = node.get(n)?;
                        flow::said_of(roles, n, value).unwrap_or_else(|| said_of(node.tag(), n, value))
                    });
                    for said in all.take(NAMES) {
                        if !found.contains(&said) {
                            found.push(said);
                        }
                    }
                }
                self.unread.insert(at, found.clone());
                found
            }
        };
        for (what, missing) in found {
            self.note(label, what, missing);
        }
    }
}

#[cfg(test)]
mod tests;
