//! Every attribute and property SVG 2 names, and what becomes of each.

use super::super::tests::{design, images, notes};
use super::*;

/// What SVG 2's and CSS's own lists name that an element drawn may state, by what becomes of it:
/// `read`, `quiet` (nothing a slide shows) or `said` (left out, in the reply). One a list gains is
/// added here; one nobody knows is `said` anyway ([`a_name_nobody_knows_is_said`]).
const NAMED: [(&str, &str); 3] = [
    (
        "read",
        "class color cx cy d display dominant-baseline fill fill-opacity fill-rule filter font-family font-size \
         font-style font-weight height href id letter-spacing line-height marker-end marker-mid marker-start opacity pathLength points \
         preserveAspectRatio r rx ry space stroke stroke-dasharray stroke-dashoffset stroke-linecap stroke-linejoin stroke-opacity \
         stroke-width style text-anchor text-decoration text-transform transform vector-effect viewBox visibility \
         white-space width x x1 x2 y y1 y2",
    ),
    (
        "quiet",
        "aria-hidden aria-label clip-rule color-interpolation color-interpolation-filters color-rendering cursor \
         data-name flood-color flood-opacity focusable image-rendering isolation lang lighting-color overflow \
         pointer-events role shape-rendering stop-color stop-opacity tabindex target text-rendering version will-change",
    ),
    (
        "said",
        "alignment-baseline animation background backdrop-filter baseline-shift border-radius box-shadow clip \
         clip-path direction dx dy font font-feature-settings font-kerning font-size-adjust font-stretch font-synthesis \
         font-variant font-variation-settings glyph-orientation-vertical inline-size kerning lengthAdjust \
         mask mix-blend-mode onclick outline paint-order requiredExtensions rotate scale \
         shape-inside shape-margin shape-padding shape-subtract stroke-miterlimit systemLanguage \
         text-align text-indent text-overflow text-shadow textLength transform-origin translate unicode-bidi \
         word-spacing writing-mode zoom",
    ),
];

#[test]
fn every_name_is_read_quiet_or_said() {
    // an element each name could stand on, where it is not every one
    let on = |name: &str| match name {
        "cx" | "cy" | "r" => "circle",
        "d" => "path",
        "points" => "polyline",
        "x1" | "x2" | "y1" | "y2" => "line",
        "viewBox" | "preserveAspectRatio" => "svg",
        _ => "rect",
    };
    for (verdict, names) in NAMED {
        for name in names.split(' ') {
            let value = if name == "transform" { "scale(2)" } else { "7" };
            let said = said_of(on(name), name, value).is_some();
            assert_eq!(said, verdict == "said", "{name}");
            let quiet = among(QUIET, name) || QUIET_FAMILIES.iter().any(|f| name.starts_with(f));
            assert_eq!(quiet, verdict == "quiet", "{name}");
        }
    }
}

/// What the table says is read does change what is made: with it and without it, the drawing
/// differs.
#[test]
fn what_is_read_changes_the_drawing() {
    let text = "<text x='9' y='30' AT>A b<tspan>c</tspan></text>";
    let line = "<line x1='1' y1='1' x2='90' y2='1' stroke='red' stroke-width='3' AT/>";
    let rect = "<rect width='60' height='40' AT/>";
    let cases = [
        (
            rect,
            "fill='red' fill-opacity='.5' x='5' y='5' rx='4' ry='4' opacity='.5' display='none' visibility='hidden' \
                transform='scale(2)' style='fill:red' filter='drop-shadow(0 2px 3px red)' stroke='red'",
        ),
        (
            "<g color='red'><rect width='6' height='4' fill='currentColor' AT/></g>",
            "color='blue'",
        ),
        ("<circle r='9' AT/>", "cx='3' cy='3'"),
        ("<ellipse rx='9' ry='4' AT/>", "cx='3' cy='3'"),
        (
            line,
            "stroke-dasharray='9' stroke-linecap='round' stroke-linejoin='round' stroke-opacity='.4' \
                marker-end='url(#m)' marker-start='url(#m)' vector-effect='non-scaling-stroke'",
        ),
        (
            "<line x2='90' stroke='red' stroke-dasharray='9 4' AT/>",
            "stroke-dashoffset='5' pathLength='30'",
        ),
        ("<path d='M0 0H50V50H0ZM25 25H75V75H25Z' AT/>", "fill-rule='evenodd'"),
        (
            text,
            "font-family='Arial' font-size='30' font-style='italic' font-weight='bold' text-anchor='end' \
                text-decoration='underline' text-transform='uppercase' dominant-baseline='middle' inline-size='50' \
                style='font:30px Arial' dx='4' dy='4' letter-spacing='2'",
        ),
        (
            "<text inline-size='50' AT>A\nb</text>",
            "line-height='2' white-space='pre-line'",
        ),
    ];
    let marker = "<marker id='m'><path d='M0 0L9 5L0 9z'/></marker>";
    for (element, stated) in cases {
        for one in stated.split("' ").map(|s| s.trim().trim_end_matches('\'')) {
            let made = |at: &str| {
                let drawn = element.replace("AT", at);
                design(&format!(
                    "{marker}<rect width='1' height='1'/><g transform='scale(2)'>{drawn}</g>"
                ))
                .items
            };
            assert_ne!(made(""), made(&format!("{one}'")), "{one}");
        }
    }
}

#[test]
fn a_name_nobody_knows_is_said() {
    let said = |inner: &str| -> Vec<String> { notes(inner).into_iter().map(|n| n.1).collect() };
    let rect = |more: &str| said(&format!("<rect width='9' height='9' {more}/>"));
    assert_eq!(
        rect("wobble='3' style='sheen:gold'"),
        ["sheen is left out", "wobble is left out"]
    );
    assert_eq!(rect("d='M0 0'"), ["d is left out"]);
    assert_eq!(
        rect("x='calc(3px)'")[0],
        "x cannot be read: write numbers, in no unit or px, em, pt or %"
    );
    assert_eq!(rect("transform='turn(3)'").len(), 1);
    let lined = |v: &str| said(&format!("<text x='9' y='9' text-decoration='{v}'>a</text>")).len();
    assert_eq!(
        ["underline", "underline line-through", "overline", "underline wavy"].map(lined),
        [0, 0, 1, 1]
    );
    // a default, a program's own and an editor's own are nothing to say
    assert_eq!(
        rect("stroke-dashoffset='3' data-a='1' xmlns:e='urn:e' e:label='1'"),
        [] as [&str; 0]
    );
    // each once by element, whatever is copied; and what no element drawn says
    let copied = "<defs><rect id='a' width='9' height='9' zig='1'/></defs><use href='#a'/><use href='#a'/>";
    assert_eq!(said(copied), ["zig is left out"]);
    let styled = "<style>@media print{rect{fill:red}} rect:nth-child(2){fill:red}</style><rect width='9' height='9'/>";
    assert_eq!(said(styled).len(), 2, "{:?}", said(styled));
    let shade =
        "<radialGradient id='g' fx='.2' fr='.1'><stop offset='0'/></radialGradient><rect width='9' height='9'/>";
    assert_eq!(said(shade), ["fr is not read: a radial gradient begins at its focus"]);
    // the svg element's own
    let own = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9' style='background:#eee'><rect width='9' height='9'/></svg>";
    let tree = crate::svg_picture::parse_svg(own.as_bytes()).unwrap();
    let read = super::super::read(
        tree.root(),
        (0.0, 0.0, 9.0, 9.0),
        super::super::Given {
            theme: &|_| None,
            images: &images,
            values: &|_| None,
            objects: super::super::Objects::NONE,
            looks: &|_, _| Ok(None),
        },
        &mut |_| None,
    )
    .unwrap();
    assert_eq!(read.notes[0].what, "a background is not made: draw a rect first");
    // (which alone draws nothing)
    let own = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 9 9' style='background:#eee'/>";
    let tree = crate::svg_picture::parse_svg(own.as_bytes()).unwrap();
    assert!(super::super::read(
        tree.root(),
        (0.0, 0.0, 9.0, 9.0),
        super::super::Given {
            theme: &|_| None,
            images: &images,
            values: &|_| None,
            objects: super::super::Objects::NONE,
            looks: &|_, _| Ok(None),
        },
        &mut |_| None,
    )
    .is_err());
}

/// The elements that take most of the slide are said to do so.
#[test]
fn a_note_knows_how_large_its_element_is() {
    let made = design(
        "<rect width='9' height='9' zig='1'/><rect width='90' height='9' zig='1'/><image width='50' height='4'/>",
    );
    let sizes: Vec<f64> = made.notes.iter().map(|n| n.size).collect();
    assert_eq!(sizes, [81.0, 810.0, 200.0]);
}
