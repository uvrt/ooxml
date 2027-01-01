//! What single elements of made-up SVGs are read as.

use super::*;
use crate::svg_picture::parse_svg;

fn theme(spec: &str) -> Option<[u8; 3]> {
    match spec {
        "accent1" => Some([0x44, 0x72, 0xC4]),
        "accent1 lumMod=75%" => Some([0x2F, 0x54, 0x96]),
        "tx1" => Some([0; 3]),
        _ => None,
    }
}

/// The images there are: `b1`, a square icon, `photo`, a bitmap twice as wide as high, and `bare`, an
/// SVG that states no size.
pub(super) fn images(address: &str) -> Result<Known, Cow<'static, str>> {
    let known = |size, vector| Ok(Known { size, vector });
    match address {
        "b1" => known(Some((24.0, 24.0)), true),
        "photo" => known(Some((200.0, 100.0)), false),
        "bare" => known(None, true),
        _ => Err("no such image".into()),
    }
}

/// `inner` in an SVG 400 by 200, on a box as large.
pub(super) fn read_in(inner: &str) -> Result<Design, SvgError> {
    read_with(inner, &mut |blocks| Some(super::flow::tests::sized(blocks)))
}

pub(super) fn read_with(inner: &str, measure: Measure<'_>) -> Result<Design, SvgError> {
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 400 \
         200\">{inner}</svg>"
    );
    read(
        parse_svg(svg.as_bytes())?.root(),
        (0.0, 0.0, 400.0, 200.0),
        Given {
            theme: &theme,
            images: &images,
            values: &|_| None,
            objects: super::used::tests::SLIDE,
            looks: &super::looks::tests::looks,
        },
        measure,
    )
}

pub(super) fn design(inner: &str) -> Design {
    read_in(inner).unwrap()
}

pub(super) fn shape(inner: &str) -> Shape {
    match design(inner).items.remove(0).made {
        Made::Shape(shape) => *shape,
        other => panic!("{other:?}"),
    }
}

fn preset(inner: &str) -> (&'static str, [f64; 4], f64, Option<i64>) {
    match shape(inner).form {
        Form::Preset {
            name,
            frame,
            degrees,
            corner,
            ..
        } => (
            name,
            frame.map(|v| (v * 100.0).round() / 100.0),
            (degrees * 100.0).round() / 100.0,
            corner,
        ),
        other => panic!("{other:?}"),
    }
}

fn solid(inner: &str) -> (String, f64) {
    match shape(inner).fill {
        Some(Fill::Solid(c)) => {
            let [r, g, b] = c.rgb;
            (
                c.theme.unwrap_or_else(|| format!("{r:02X}{g:02X}{b:02X}")),
                (c.alpha * 100.0).round() / 100.0,
            )
        }
        other => panic!("{other:?}"),
    }
}

fn texts(inner: &str) -> Vec<TextBlock> {
    fn all(items: Vec<Item>, out: &mut Vec<TextBlock>) {
        for item in items {
            match item.made {
                Made::Text(block) => out.push(block),
                Made::Group(members) => all(members, out),
                Made::Shape(_) | Made::Picture(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    all(design(inner).items, &mut out);
    out
}

fn lines(block: &TextBlock) -> Vec<String> {
    let line = |l: &Vec<Run>| l.iter().map(|r| r.text.as_str()).collect::<String>();
    block.lines.iter().map(line).collect()
}

pub(super) fn notes(inner: &str) -> Vec<(String, String, bool)> {
    design(inner)
        .notes
        .into_iter()
        .map(|n| (n.label, n.what.into_owned(), n.missing))
        .collect()
}

#[test]
fn a_rectangle_is_a_rectangle_however_it_is_written() {
    let whole = [10.0, 20.0, 100.0, 50.0];
    assert_eq!(
        preset("<rect x='10' y='20' width='100' height='50'/>"),
        ("rect", whole, 0.0, None)
    );
    assert_eq!(preset("<path d='M10 20h100v50h-100z'/>"), ("rect", whole, 0.0, None));
    assert_eq!(
        preset("<polygon points='110,20 110,70 10,70 10,20'/>"),
        ("rect", whole, 0.0, None)
    );
    assert_eq!(
        preset("<rect x='10' y='20' width='100' height='50' rx='5'/>"),
        ("roundRect", whole, 0.0, Some(10_000))
    );
    assert_eq!(
        preset("<rect width='25%' height='50%'/>"),
        ("rect", [0.0, 0.0, 100.0, 100.0], 0.0, None)
    );
    assert_eq!(
        preset("<polygon points='60,20 110,45 60,70 10,45'/>"),
        ("diamond", whole, 0.0, None)
    );
    assert_eq!(
        preset("<circle cx='60' cy='50' r='30'/>"),
        ("ellipse", [30.0, 20.0, 60.0, 60.0], 0.0, None)
    );
    // corners no preset has, and a slant, are freeforms
    for inner in [
        "<rect width='100' height='50' rx='20' ry='5'/>",
        "<rect width='9' height='9' transform='skewX(20)'/>",
    ] {
        assert!(matches!(shape(inner).form, Form::Path(_)), "{inner}");
    }
}

#[test]
fn transforms_move_turn_and_enlarge() {
    let turned =
        "<g transform='translate(100 100)'><rect x='-20' y='-10' width='40' height='20' transform='rotate(D)'/></g>";
    let at = |degrees: &str| preset(&turned.replace('D', degrees));
    assert_eq!(at("30"), ("rect", [80.0, 90.0, 40.0, 20.0], 30.0, None));
    assert_eq!(at("90"), ("rect", [90.0, 80.0, 20.0, 40.0], 0.0, None));
    assert_eq!(at("180"), ("rect", [80.0, 90.0, 40.0, 20.0], 0.0, None));
    assert_eq!(at("-45").2, -45.0);
    let grown = shape("<g transform='scale(2)'><rect width='10' height='10' stroke='red' stroke-width='3'/></g>");
    assert_eq!(grown.stroke.unwrap().width, 6.0);
    let same = "<rect width='10' height='10' stroke='red' stroke-width='3' vector-effect='non-scaling-stroke' transform='scale(2)'/>";
    assert_eq!(shape(same).stroke.unwrap().width, 3.0);
    // a mirrored line keeps its ends
    assert_eq!(
        shape("<line x1='10' y1='5' x2='30' y2='5' stroke='red' transform='scale(-1 1) translate(-100 0)'/>").form,
        Form::Line((90.0, 5.0), (70.0, 5.0))
    );
}

#[test]
fn styles_cascade_and_theme_colours_keep_their_names() {
    let css =
        "<style>/* a */ :root{--main:#112233;--deep:var(--main)} rect{fill:red} .b{fill:var(--deep)} #c{fill:blue} \
               g > .d{fill:lime!important}</style>";
    let of = |inner: &str| {
        let made = design(&format!("{css}{inner}")).items.remove(0).made;
        let Made::Shape(s) = made else { panic!() };
        let Some(Fill::Solid(c)) = s.fill else { panic!() };
        c.rgb
    };
    assert_eq!(of("<rect width='9' height='9' fill='black'/>"), [255, 0, 0]);
    assert_eq!(of("<rect class='a b' width='9' height='9'/>"), [0x11, 0x22, 0x33]);
    assert_eq!(of("<rect class='b' id='c' width='9' height='9'/>"), [0, 0, 255]);
    assert_eq!(
        of("<g><rect class='d' id='c' style='fill:white' width='9' height='9'/></g>"),
        [0, 255, 0]
    );
    let fill = |f: &str| solid(&format!("<rect width='9' height='9' {f}/>"));
    assert_eq!(fill("fill='var(--accent1)'"), ("accent1".to_owned(), 1.0));
    assert_eq!(
        fill("fill='var(--accent1, #333)' opacity='.5'"),
        ("accent1".to_owned(), 0.5)
    );
    assert_eq!(
        fill("fill='accent1 lumMod=75%'"),
        ("accent1 lumMod=75%".to_owned(), 1.0)
    );
    assert_eq!(fill("style='--x:#0a0b0c;fill:var(--x)'"), ("0A0B0C".to_owned(), 1.0));
    assert_eq!(fill("fill='var(--brand, tomato)'"), ("FF6347".to_owned(), 1.0));
    assert_eq!(
        fill("color='#ABCDEF' fill='currentColor' fill-opacity='40%'"),
        ("ABCDEF".to_owned(), 0.4)
    );
    assert_eq!(fill(""), ("000000".to_owned(), 1.0));
}

#[test]
fn a_gradient_runs_as_the_svg_draws_it() {
    let gradient = |def: &str, shape_: &str| {
        let Some(Fill::Gradient { stops, way }) = shape(&format!("{def}<g transform='rotate(0)'>{shape_}</g>")).fill
        else {
            panic!("no gradient")
        };
        let stops: Vec<(f64, [u8; 3])> = stops
            .iter()
            .map(|(o, c)| ((o * 1000.0).round() / 1000.0, c.rgb))
            .collect();
        let way = match way {
            Way::Along(degrees) => Way::Along(degrees.round()),
            other => other,
        };
        (stops, way)
    };
    let stops = "<stop offset='0' stop-color='#000'/><stop offset='1' stop-color='#fff'/>";
    let across = format!("<linearGradient id='g'>{stops}</linearGradient>");
    let paint = "<rect width='100' height='50' fill='url(#g)'/>";
    assert_eq!(
        gradient(&across, paint),
        // (two stops alone PowerPoint mixes in linear light: the last is there twice)
        (vec![(0.0, [0; 3]), (1.0, [255; 3]), (1.0, [255; 3])], Way::Along(0.0))
    );
    // corner to corner of a wide box: SVG's bands follow the box's other diagonal
    let corner = format!("<linearGradient id='g' x2='1' y2='1'>{stops}</linearGradient>");
    assert_eq!(gradient(&corner, paint).1, Way::Along(63.0));
    // longer than the shape: only the part the shape shows
    let long =
        format!("<linearGradient id='g' gradientUnits='userSpaceOnUse' x1='0' x2='200'>{stops}</linearGradient>");
    assert_eq!(gradient(&long, paint).0[..2], [(0.0, [0; 3]), (1.0, [128; 3])]);
    // made after another, and circles to the corners
    let after = format!("{across}<radialGradient id='r' xlink:href='#g'/>");
    let (circles, way) = gradient(&after, "<rect width='100' height='100' fill='url(#r)'/>");
    assert_eq!(
        (circles, way),
        (vec![(0.0, [0; 3]), (0.707, [255; 3]), (1.0, [255; 3])], Way::Circles)
    );
}

#[test]
fn outlines_have_dashes_ends_and_arrowheads() {
    let arrow = "<marker id='m'><path d='M0 0L10 5L0 10z'/></marker><marker id='o'><polyline points='0 0 5 5 0 9' fill='none'/></marker>";
    let line = shape(&format!(
        "{arrow}<line x2='90' stroke='red' stroke-width='2' stroke-dasharray='8 6' stroke-linecap='butt' \
         marker-start='url(#o)' marker-end='url(#m)'/>"
    ));
    let stroke = line.stroke.unwrap();
    let dash = |name: &str| Some(Dash::Preset(name.to_owned()));
    assert_eq!((stroke.dash, stroke.cap, stroke.join), (dash("dash"), None, "miter"));
    assert_eq!(stroke.heads.map(|h| h.unwrap().kind), ["arrow", "triangle"]);
    let dots = "<path d='M0 0H90L50 9' fill='none' stroke='red' stroke-width='3' stroke-dasharray='0 6' stroke-linecap='round'/>";
    let dots = shape(dots).stroke.unwrap();
    assert_eq!((dots.dash, dots.cap), (dash("sysDot"), Some("rnd")));
    // (what is no number says nothing)
    let odd = "<marker id='n' refX='NaN'><path d='M0 0h9'/></marker><line x2='9' stroke='red' marker-end='url(#n)'/>";
    assert!(matches!(shape(odd).form, Form::Line(_, (x, _)) if x.is_finite()));
}

#[test]
fn a_drop_shadow_is_one_whichever_way_it_is_written() {
    let shadow = |filter: &str, used: &str| {
        shape(&format!(
            "<filter id='f'>{filter}</filter><rect width='9' height='9' filter='{used}'/>"
        ))
        .shadow
    };
    let is = |s: Option<Shadow>| {
        let s = s.unwrap();
        (s.offset, s.deviation, s.colour.rgb, (s.colour.alpha * 100.0).round())
    };
    let whole = ((0.0, 2.0), 3.0, [0; 3], 30.0);
    let drop = "<feDropShadow dx='0' dy='2' stdDeviation='3' flood-opacity='.3'/>";
    assert_eq!(is(shadow(drop, "url(#f)")), whole);
    let chain = "<feGaussianBlur in='SourceAlpha' stdDeviation='3'/><feOffset dy='2'/><feComponentTransfer><feFuncA \
                 type='linear' slope='.3'/></feComponentTransfer><feMerge><feMergeNode/><feMergeNode in='SourceGraphic'/></feMerge>";
    assert_eq!(is(shadow(chain, "url(#f)")), whole);
    assert_eq!(is(shadow("", "drop-shadow(0 2px 3px rgba(0,0,0,.3))")), whole);
    assert_eq!(shadow("<feGaussianBlur stdDeviation='3'/>", "url(#f)"), None);
}

#[test]
fn parts_that_cover_each_other_are_shapes_of_their_own() {
    let count = |inner: &str| design(inner).items.len();
    let two = "<path R d='M0 0H50V50H0ZM25 25H75V75H25Z'/>";
    assert_eq!(count(&two.replace('R', "")), 2);
    assert_eq!(count(&two.replace('R', "fill-rule='evenodd'")), 1);
    // a hole is drawn the other way round
    assert_eq!(count("<path d='M0 0H50V50H0ZM10 10V40H40V10Z'/>"), 1);
    // with an id both are its group
    let grouped = design(&two.replace('R', "id='p'")).items;
    assert!(matches!(&grouped[..], [Item { made: Made::Group(m), .. }] if m.len() == 2));
}

#[test]
fn text_is_its_lines() {
    let one = texts("<text x='10' y='40'>\n  Two\n  words <tspan font-weight='bold'>bold</tspan>\n</text>");
    assert_eq!(lines(&one[0]), ["Two words bold"]);
    assert_eq!((one[0].at, one[0].pitch), ((10.0, 40.0), None));
    assert!(!one[0].lines[0][0].bold && one[0].lines[0][1].bold);
    let several = texts("<text x='10' y='40' font-size='10'>One<tspan x='10' dy='1.2em'>two</tspan> <tspan x='10' dy='12'>three</tspan></text>");
    assert_eq!(several.len(), 1);
    assert_eq!(
        (lines(&several[0]), several[0].pitch),
        (vec!["One".into(), "two".into(), "three".into()], Some(12.0))
    );
    // columns are not lines of one text
    let columns = texts("<text y='40'><tspan x='10'>left</tspan><tspan x='90'>right</tspan></text>");
    assert_eq!(columns.len(), 2);
    let turned = texts("<text transform='translate(50 60) rotate(-90)' text-anchor='middle'>Up</text>");
    assert_eq!(
        (turned[0].side, turned[0].at, turned[0].degrees),
        (0, (50.0, 60.0), -90.0)
    );
    let sized = texts(
        "<g font-size='20'><text x='0' y='50' dominant-baseline='middle' text-transform='uppercase'>a b</text></g>",
    );
    assert_eq!(
        (lines(&sized[0]), sized[0].lines[0][0].size),
        (vec!["A B".to_owned()], 20.0)
    );
    assert!((sized[0].at.1 - 55.2).abs() < 0.01);
}

#[test]
fn a_width_and_breaks_are_kept_with_the_lines() {
    let one = |more: &str| {
        texts(&format!(
            "<g transform='scale(2)'><text x='10' y='40' {more}</text></g>"
        ))
        .remove(0)
    };
    let wide = one("font-size='10' style='inline-size:12em;line-height:1.5'>One two");
    assert_eq!((wide.width, wide.pitch), (Some(240.0), Some(30.0)));
    assert_eq!(one("inline-size='50%'>One").width, Some(400.0));
    for none in [
        "inline-size='0'>One",
        "inline-size='90' white-space='nowrap'>One",
        ">One",
        "line-height='2'>One",
    ] {
        assert_eq!((one(none).width, one(none).pitch), (None, None), "{none}");
    }
    let broken = texts("<text x='10' y='40' font-size='10' style='white-space:pre-line'>One  two\nthree</text>");
    assert_eq!(
        (lines(&broken[0]), broken[0].pitch),
        (vec!["One two".into(), "three".into()], Some(12.0))
    );
    // where it wraps, lines further apart are one text still, in letters of two sizes too
    let parts = "<text x='10' y='40' font-size='20' inline-size='90'>Head<tspan x='10' dy='30' font-size='12'>and \
                 body</tspan><tspan x='10' dy='16' font-size='12'>and more</tspan></text>";
    assert_eq!(texts(parts).len(), 1);
    assert_eq!(texts(&parts.replace("inline-size='90'", "")).len(), 2);
}

#[test]
fn titles_and_descriptions_stay_with_what_they_are_in() {
    let alt = |inner: &str| {
        let items = design(inner).items;
        assert_eq!(items.len(), 1, "{inner}");
        let Alt { title, desc } = items[0].alt.clone();
        (title.unwrap_or_default(), desc.unwrap_or_default())
    };
    let rect = "<rect width='9' height='9'";
    let both = format!("{rect}><title> A\n mill </title><desc>By a pond</desc><title>No</title></rect>");
    assert_eq!(alt(&both), ("A mill".to_owned(), "By a pond".to_owned()));
    assert_eq!(alt("<text><title>T</title>Words</text>").0, "T");
    // a group of one is that one, with the words of both
    assert_eq!(alt(&format!("<g><title>Outer</title>{both}</g>")).0, "Outer; A mill");
    let several = design(&format!("<g><title>Two</title>{rect}/>{rect}/></g>")).items;
    assert!(matches!(&several[0].made, Made::Group(m) if m.len() == 2) && several[0].ids.is_empty());
    let said = notes(&format!("<title>All</title>{rect}/>"));
    assert_eq!(said[0].1, "the whole drawing has no shape for its title: give a g one");
}

#[test]
fn ids_name_what_they_are_given_to() {
    let items = design(
        "<defs><g id='star'><rect id='inner' width='9' height='9'/></g></defs><g id='card'><rect id='back' width='9' \
         height='9'/><text id='head'>A</text></g><g id='alone'><rect id='only' width='9' height='9'/></g><use id='first' \
         href='#star' x='40'/>",
    )
    .items;
    let ids: Vec<Vec<String>> = items.iter().map(|i| i.ids.clone()).collect();
    assert_eq!(ids, [vec!["card"], vec!["alone", "only"], vec!["first"]]);
    let Made::Shape(first) = &items[2].made else { panic!() };
    assert!(matches!(first.form, Form::Preset { frame: [x, ..], .. } if x == 40.0));
}

#[test]
fn what_is_not_made_is_said_by_element() {
    let said =
        notes("<image id='logo' width='9' height='9'/><rect id='r' width='9' height='9' clip-path='url(#c)'/><rect/>");
    assert_eq!(said[0], ("logo".to_owned(), "no such image".to_owned(), true));
    assert_eq!(
        said[1],
        (
            "r".to_owned(),
            "clip-path is not made: the shape is whole".to_owned(),
            true
        )
    );
    assert_eq!(
        said[2],
        ("rect 2".to_owned(), "draws nothing: it has no size".to_owned(), true)
    );
    assert_eq!(notes("<rect width='9' height='9'/><g display='none'><image/></g>"), []);
}

/// Each limit by itself: what is just past it is refused, in words that say which.
#[test]
fn a_drawing_past_a_limit_is_refused() {
    let refused = |inner: &str, why: &str| {
        let error = read_in(inner).unwrap_err().0;
        assert!(error.contains(why), "{why}: {error}");
    };
    let one = "<rect width='1' height='1'/>";
    assert_eq!(design(&one.repeat(MAX_SHAPES)).items.len(), MAX_SHAPES);
    refused(&one.repeat(MAX_SHAPES + 1), "more than 400 shapes");
    refused(&"<g/>".repeat(MAX_ELEMENTS), "more than 2000 elements");
    let deep = |n: usize, inner: &str| format!("{}{inner}{}", "<g>".repeat(n), "</g>".repeat(n));
    assert_eq!(design(&deep(MAX_DEPTH - 2, one)).items.len(), 1);
    refused(&deep(MAX_DEPTH, one), "nested more than 32 deep");
    // a use that draws itself, and uses of uses: counted as drawn, not as written
    refused("<g id='a'><use href='#a'/></g>", "nested more than 32 deep");
    let twenty = |of: &str, id: &str| format!("<g id='{id}'>{}</g>", format!("<use href='#{of}'/>").repeat(20));
    let several = format!(
        "<defs><g id='a'/>{}{}</defs>{}",
        twenty("a", "b"),
        twenty("b", "c"),
        twenty("c", "d")
    );
    refused(&several, "each one a use draws counted");
    let spans = format!("<defs><text id='t'>{}</text></defs>", "<tspan>a</tspan>".repeat(500));
    refused(&(spans + &"<use href='#t'/>".repeat(5)), "each one a use draws counted");
    let letters = format!("<defs><text id='t'>{}</text></defs>", "a ".repeat(MAX_TEXT / 4));
    assert_eq!(texts(&format!("{letters}<use href='#t'/>")).len(), 1);
    refused(
        &(letters + &"<use href='#t'/>".repeat(3)),
        "more than 100000 bytes of text",
    );
    // styles: their length, how many rules, and rules times elements
    refused(
        &format!("<style>{}</style>{one}", "a{b:c}".repeat(11_000)),
        "longer than 65536 bytes",
    );
    refused(
        &format!("<rect style='{}'/>", "b:c;".repeat(17_000)),
        "longer than 65536 bytes",
    );
    refused(
        &format!("<style>{}</style>{one}", "a{b:c}".repeat(501)),
        "more than 500 style rules",
    );
    let paths = "<path d='M0 0H1V1'/>".repeat(50);
    let nest = format!(
        "<style>p{} path{{fill:red}}</style>{}",
        " g".repeat(15),
        deep(28, &paths)
    );
    refused(&nest, "too long to match");
    refused("", "draws nothing");
}

/// What is too long for one element leaves that element out, or only that property.
#[test]
fn a_value_past_a_limit_costs_its_element_alone() {
    let one = "<rect width='1' height='1'/>";
    let said = |inner: &str| notes(&format!("{one}{inner}")).remove(0).1;
    let simplify = "a path of more than 1,000 steps or 10,000 characters is not made: simplify it";
    assert_eq!(said(&format!("<path d='M0 0{}'/>", "h1".repeat(1_001))), simplify);
    assert_eq!(said(&format!("<path d='M0 0{}h1'/>", " ".repeat(10_001))), simplify);
    assert_eq!(
        said(&format!("<polyline points='{}'/>", "1 2 3 4 ".repeat(100_000))),
        simplify
    );
    // path data a `use` draws again and again, though none of it makes a shape
    let data = format!(
        "<defs><polyline id='p' d='' points='{}'/></defs>",
        "9 9 9".repeat(MAX_OUTLINES / 20)
    );
    assert!(read_in(&(data.clone() + &"<use href='#p'/>".repeat(3))).is_ok());
    let past = read_in(&(data + &"<use href='#p'/>".repeat(5))).unwrap_err();
    assert!(past.0.contains("bytes of path data and points"), "{}", past.0);
    let far = "it lies more than 10,000 points out: use a viewBox about as large as the slide";
    for inner in [
        "<rect x='20000' width='9' height='9' transform='skewX(9)'/>",
        "<line x2='1e9' stroke='red'/>",
        "<text x='1e300' transform='scale(1e300)'>a</text>",
    ] {
        assert_eq!(said(inner), far, "{inner}");
    }
    let long = format!("<rect width='1' height='1' fill='{}'/>", "red ".repeat(2_000));
    assert_eq!(solid(&long).0, "000000");
    // custom properties that double without end end
    let doubled: String = (0..30)
        .map(|n| format!("--v{n}:var(--v{0}) var(--v{0});", n + 1))
        .collect();
    assert_eq!(
        design(&format!("<style>svg{{{doubled}}} rect{{fill:var(--v0)}}</style>{one}"))
            .items
            .len(),
        1
    );
}

/// Markup made to be slow is read (or refused) at once: nothing looks at the whole again for
/// each of its parts. The limit is far above what it takes, for a machine at work.
#[test]
fn a_hostile_drawing_takes_no_time() {
    let n = 200_000;
    let one = "<rect width='1' height='1'/>";
    let hostile = [
        format!("<rect style='{}'/>", "-".repeat(n)),
        format!("<style>{}</style>{one}", ";      --a:b".repeat(n / 12)),
        format!("<style>{}</style>{one}", "/*".repeat(n)),
        format!("<rect fill='{}'/>", "var(".repeat(n)),
        format!(
            "<defs><rect id='a' transform='{}'/></defs>{}",
            "scale(1)".repeat(n),
            "<use href='#a'/>".repeat(1_900)
        ),
        format!(
            "<defs><polygon id='a' points='{}'/></defs>{}",
            "1 2 ".repeat(n),
            "<use href='#a'/>".repeat(1_900)
        ),
        format!(
            "<defs><g id='a' font-family='{}'/></defs>{}",
            "a,".repeat(n),
            "<use href='#a'/>".repeat(900)
        ),
        format!("<path d='{}'/>", "M0 0h1v1z".repeat(300)),
        format!(
            "<defs><rect id='a' {}/></defs>{}",
            (0..5_000).map(|i| format!("n{i}='1' ")).collect::<String>(),
            "<use href='#a'/>".repeat(1_900)
        ),
    ];
    for inner in hostile {
        let begun = std::time::Instant::now();
        let _ = read_in(&inner);
        let took = begun.elapsed().as_secs_f64();
        assert!(took < 5.0, "{took} s: {}", inner.get(..60).unwrap());
    }
}

/// An element whose transform puts everything on a line is not drawn, nor what is in it, and is told
/// once: its outline would be 0 wide (`flat_group.svg`: the nightly fuzz's input, 31 December 2026).
#[test]
fn a_transform_onto_a_line_draws_nothing() {
    let one = "<rect width='9' height='9'/>";
    let bar = "<line x1='1' y1='1' x2='9' y2='9' stroke='red' stroke-width='4' vector-effect='non-scaling-stroke'/>";
    let flat = ["scale(0 2)", "scale(2 0)", "scale(0)", "matrix(1 2 2 4 0 0)"];
    for turn in flat {
        for inner in [
            format!("<g transform='{turn}'>{bar}{one}</g>"),
            format!("<g transform='{turn}' style='display:flex; width:90px'>{one}{bar}</g>"),
            format!("<g style='display:flex; width:90px'><g transform='{turn}'>{bar}</g></g>"),
        ] {
            let made = design(&format!("{one}{inner}"));
            assert_eq!(made.items.len(), 1, "{inner}");
            assert_eq!(made.notes.len(), 1, "{inner}: {:?}", made.notes);
            assert!(made.notes[0].missing && made.notes[0].what == "draws nothing: it has no size");
        }
    }
    let root = parse_svg(include_bytes!("flat_group.svg")).unwrap();
    let mut measure = |blocks: &[TextBlock]| Some(super::flow::tests::sized(blocks));
    let known = |_: &str| images("b1");
    let read = read(
        root.root(),
        (0.0, 0.0, 960.0, 540.0),
        Given {
            theme: &theme,
            images: &known,
            values: &|_| None,
            objects: Objects::NONE,
            looks: &|_, _| Ok(None),
        },
        &mut measure,
    );
    let made = read.unwrap();
    assert!(matches!(
        made.items.as_slice(),
        [Item {
            made: Made::Picture(_),
            ..
        }]
    ));
}

#[test]
fn nothing_outside_the_svg_is_read() {
    let made = design(
        "<style>@import url(https://example.com/a.css); @font-face{font-family:x;src:url(file:///etc/hosts)} rect{fill:red}</style>\
         <rect width='9' height='9'/><use href='https://example.com/a.svg#b'/><image href='file:///etc/hosts' width='1' height='1'/>",
    );
    assert_eq!(made.items.len(), 1);
    // the use, the picture and the @ rules
    assert_eq!(made.notes.len(), 3);
}
