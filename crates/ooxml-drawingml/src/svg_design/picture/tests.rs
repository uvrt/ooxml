//! Images as pictures: `b1` is a square icon of 24, `photo` a bitmap of 200 by 100, `bare` an SVG without a
//! size. A case is what is written and, after `=>`, what is read of it.

use super::super::tests::{design, read_in};
use super::super::Made;
use super::*;

/// The pictures of `inner`: each its image, its frame and what else it has; then the size that a group too
/// small needs, and what was noted.
fn read(inner: &str) -> String {
    fn all(items: &[Item], out: &mut Vec<String>) {
        for item in items {
            match &item.made {
                Made::Group(members) => all(members, out),
                Made::Picture(picture) => out.push(said(picture)),
                _ => {}
            }
        }
    }
    let made = design(inner);
    let mut out = Vec::new();
    all(&made.items, &mut out);
    let needs = made.overflow.iter();
    out.extend(needs.map(|o| format!("needs {} {}", o.needs.0, o.needs.1)));
    out.extend(made.notes.iter().map(|n| n.what.to_string()));
    out.join(", ")
}

fn said(p: &Picture) -> String {
    let short = |v: f64| ((v * 10.0).round() / 10.0).to_string();
    let several = |all: [f64; 4]| all.map(short).join(" ");
    let mut out = format!("{} {}", p.image, several(p.frame));
    let corner = p.corner.map_or(String::new(), |c| format!(" {c}"));
    let colour = |c: &Colour| format!(" {} {}", c.theme.clone().unwrap_or(format!("{:?}", c.rgb)), c.alpha);
    for (has, what) in [
        (p.degrees != 0.0, format!(" turned {}", short(p.degrees))),
        (p.flips[0], " flipped across".to_owned()),
        (p.flips[1], " flipped down".to_owned()),
        (p.cut != [0.0; 4], format!(" cut {}", several(p.cut.map(|c| c * 100.0)))),
        (p.outline != "rect", format!(" {}{corner}", p.outline)),
        (p.fill.is_some(), p.fill.as_ref().map_or(String::new(), colour)),
        (p.alpha < 1.0, format!(" shows {}", p.alpha)),
    ] {
        out.push_str(if has { &what } else { "" });
    }
    out
}

/// Holds `cases` to what is read of each, a line each: an SVG's inside, or after a style in brackets that of
/// a flex group 200 wide.
fn are(cases: &str) {
    for case in cases.trim().lines() {
        let (written, expected) = case.trim().split_once(" => ").unwrap();
        let inner = match written.strip_prefix('[').and_then(|g| g.split_once("] ")) {
            Some((more, inner)) => format!("<g style='display:flex; width:200px; {more}'>{inner}</g>"),
            None => written.to_owned(),
        };
        assert_eq!(read(&inner), expected, "{written}");
    }
}

/// A side left out follows the image's proportions; the address is read however it is written; the image
/// is fitted in its frame, stretched only where `none` says so, and `slice` fills the frame and cuts it.
#[test]
fn an_image_is_as_large_as_it_says_and_fitted() {
    are("<image href='photo' x='5' y='6'/> => photo 5 6 200 100
        <image href='photo' width='50'/> => photo 0 0 50 25
        <image href='photo' width='auto' height='50'/> => photo 0 0 100 50
        <image href='bare' width='30' height='40'/> => bare 0 0 30 40
        <image href='bare' width='30' height='auto'/> => it states no size of its own: give it a width and a height
        <image href='b1' width='0'/> => draws nothing: it has no size
        <image href=' b1 '/> => b1 0 0 24 24
        <image xlink:href='x' href='b1'/> => b1 0 0 24 24
        <image xlink:href='b1'/><img src='b1' x='9'/> => b1 0 0 24 24, b1 9 0 24 24
        <image href='gone' width='9' height='9'/> => no such image
        <image href='photo' width='100' height='100'/> => photo 0 25 100 50
        <image href='photo' width='100' height='100' preserveAspectRatio='xMidYMax meet'/> => photo 0 50 100 50
        <image href='photo' width='100' height='100' preserveAspectRatio='none'/> => photo 0 0 100 100
        <image href='photo' width='100' height='100' preserveAspectRatio='xMidYMid slice'/> => photo 0 0 100 100 cut 25 0 25 0
        <image href='photo' width='100' height='100' preserveAspectRatio='xMinYMid slice'/> => photo 0 0 100 100 cut 0 0 50 0
        <image href='photo' width='100' height='100' style='object-fit:cover'/> => photo 0 0 100 100 cut 25 0 25 0");
    assert_eq!(read("<image href='b1' x='1e9'/>"), FAR);
    // (a text that its group places so far out is not made either)
    let far = design("<g transform='scale(1 1e9)' style='display:flex'><text>a</text></g>");
    assert!(far.items.is_empty() && far.notes.iter().any(|n| n.what == FAR && n.missing));
}

/// Half a turn shows, unlike a rectangle's.
#[test]
fn a_picture_turns_and_mirrors_with_its_group() {
    let cases = "rotate(30 30 20) => photo 10 10 40 20 turned 30
        rotate(180 30 20) => photo 10 10 40 20 turned 180
        translate(60) scale(-1 1) => photo 10 10 40 20 flipped across
        translate(0 40) scale(1 -1) => photo 10 10 40 20 flipped down
        rotate(20 30 20) translate(60) scale(-1 1) => photo 10 10 40 20 turned 20 flipped across
        scale(2 1) => photo 20 10 80 20";
    for (transform, expected) in cases.lines().map(|case| case.trim().split_once(" => ").unwrap()) {
        let drawn = format!("<g transform='{transform}'><image href='photo' x='10' y='10' width='40'/></g>");
        assert_eq!(read(&drawn), expected, "{transform}");
    }
    assert!(read("<image href='b1' transform='skewX(20)'/>").ends_with("a slanted picture is made upright"));
}

/// Its colour is its own alone, and an SVG's; its corners, what shows through and its words are as in HTML.
#[test]
fn colour_corners_and_words_are_the_images_own() {
    are("<image href='b1' fill='var(--accent1)'/> => b1 0 0 24 24 accent1 1
        <style>image{fill:#010203}</style><image href='b1' fill-opacity='.5'/> => b1 0 0 24 24 [1, 2, 3] 0.5
        <g fill='red'><image href='b1' fill='none'/><image href='b1'/></g> => b1 0 0 24 24, b1 0 0 24 24
        <g opacity='.5'><image href='b1' opacity='.5'/></g> => b1 0 0 24 24 shows 0.25
        <image href='photo' fill='red'/> => photo 0 0 200 100, fill colours an SVG alone: a bitmap keeps its colours
        <image href='b1' fill='url(#g)'/> => b1 0 0 24 24, its fill is not one colour: the picture keeps its own
        <image href='b1' filter='drop-shadow(0 2px 3px red)'/> => b1 0 0 24 24, a picture is made without a shadow
        <image href='photo' width='80' height='80' preserveAspectRatio='none' style='border-radius:8px'/> => photo 0 0 80 80 roundRect 10000
        <image href='photo' width='80' height='80' preserveAspectRatio='none' style='border-radius:999px'/> => photo 0 0 80 80 ellipse
        <image href='photo' width='80' style='border-radius:50%'/> => photo 0 0 80 40 ellipse
        <image href='photo' width='80' style='border-radius:999px'/> => photo 0 0 80 40 roundRect 50000");
    assert!(read("<image href='b1' clip-path='url(#c)'/>").contains("border-radius rounds one"));
    let words = |inner: &str| design(inner).items.remove(0).alt.title.unwrap_or_default();
    assert_eq!(words("<image href='b1' aria-label='A key' alt='x'/>"), "A key");
    assert_eq!(words("<image href='b1' alt='x'><title>Lock</title></image>"), "Lock");
    // (a shape's are a program's, as before)
    assert_eq!(words("<rect width='9' height='9' aria-label='x'/>"), "");
}

/// In a group: beside its text, with gaps and margins, on the line it is aligned to, never stretched. Turned
/// by itself it takes the box it is drawn in; one that is not made takes none.
#[test]
fn a_group_places_a_picture_like_any_child() {
    are("[gap:8px] <text font-size='10'>aaaa</text><image href='b1'/> => b1 28 0 24 24
        [height:60px] <image href='b1'/> => b1 0 0 24 24
        [height:60px; align-items:stretch] <image href='b1'/> => b1 0 0 24 24
        [height:60px; align-items:center] <image href='b1'/> => b1 0 18 24 24
        [flex-direction:column] <image href='b1'/> => b1 0 0 24 24
        [align-items:baseline] <text font-size='40'>a</text><image href='b1'/> => b1 20 16 24 24
        [] <image href='b1' width='12' style='margin:3px 0 0 5px'/> => b1 5 3 12 12
        [] <image href='photo' width='40' transform='rotate(90)'/><image href='b1'/> => photo -10 10 40 20 turned 90, b1 20 0 24 24
        [] <image href='gone' width='30' height='30'/><image href='b1'/> => b1 0 0 24 24, no such image");
    let placed = read("<g style='display:flex'><image href='b1' x='50' y='5'/><image href='b1'/></g>");
    assert!(placed.starts_with("b1 50 5 24 24, b1 0 0 24 24, children with a place of their own"));
}

/// A picture with a share of the room is as wide as that makes it, its height after it; in a card it takes the
/// height the text leaves. One as large as the group is behind the others; one larger is told, as a text is.
#[test]
fn a_picture_takes_its_share_of_the_room() {
    are("[flex-direction:column; padding:20px] <image href='photo' width='100%'/> => photo 20 20 160 80
        [gap:10px] <image href='photo' style='flex:1'/><rect height='9' style='flex:1'/> => photo 0 0 95 47.5
        [display:grid; grid-template-columns:1fr 1fr] <image href='photo' width='100%'/><rect/> => photo 0 0 100 50
        [flex-direction:column; height:50px] <image href='photo' width='100%' height='100%' preserveAspectRatio='none'/><text>a</text> => photo 0 0 200 50
        [flex-direction:column; padding:20px] <image href='photo'/> => photo 20 20 200 100, needs 240 140
        [flex-direction:column; height:90px] <image href='photo' width='300' style='flex:1'/> => photo 60 0 180 90, needs 300 90
        [height:30px] <image href='photo' style='flex:1'/> => photo 0 0 200 100, needs 200 100");
    let card = "<image href='photo' width='100%' preserveAspectRatio='xMidYMid slice' style='flex:1'/><text font-size='10'>a</text>";
    are(&format!(
        "[flex-direction:column; height:92px] {card} => photo 0 0 200 80 cut 0 10 0 10"
    ));
    are(&format!("[flex-direction:column] {card} => photo 0 0 200 100"));
}

/// The addresses are found before the SVG is read, each once, one too long for a property among them; and
/// no more pictures are made than shapes, those a `use` draws counted.
#[test]
fn addresses_are_found_and_pictures_counted() {
    let of = |inner: &str| {
        let svg = format!("<svg xmlns='{SVG_NS}' xmlns:xlink='http://www.w3.org/1999/xlink'>{inner}</svg>");
        let tree = crate::svg_picture::parse_svg(svg.as_bytes()).unwrap();
        addresses(tree.root()).map(|all| all.join(" "))
    };
    let long = format!("data:image/png;base64,{}", "A".repeat(5_000));
    let several = "<defs><image href='b1'/></defs><img src='photo'/><image xlink:href='b1'/>";
    let told = format!("<image href='{long}' width='9' height='9'/>");
    assert_eq!(of(&format!("{several}{told}")).unwrap(), format!("b1 photo {long}"));
    assert_eq!(read(&told), "no such image");
    let many: String = (0..=MAX_SHAPES).map(|n| format!("<image href='i{n}'/>")).collect();
    assert_eq!(of(&many).unwrap_err().0, "the SVG names more than 400 images");
    let copies = "<use href='#i'/>".repeat(MAX_SHAPES + 1);
    let copies = read_in(&format!("<defs><image id='i' href='b1'/></defs>{copies}"));
    assert!(copies.unwrap_err().0.contains("more than 400 shapes"));
}
