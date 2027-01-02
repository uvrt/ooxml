//! Groups that place their children, each letter half its size wide and each line 1.2 times its
//! size tall.

use super::super::tests::{design as reading, images, read_in, read_with};
use super::super::{Design, Form, Item, Made, Objects, TextBlock};
use super::Measured;
use crate::freeform::MAX_COORDINATE;

/// What `measure` finds of `blocks`.
pub(in super::super) fn sized(blocks: &[TextBlock]) -> Vec<Measured> {
    let one = |block: &TextBlock| {
        let size = block.lines.iter().flatten().map(|r| r.size).fold(1.0, f64::max);
        let letters = |text: &str| text.chars().count() as f64 * size / 2.0;
        let (mut width, mut lines) = (0.0_f64, 0.0);
        for line in &block.lines {
            let text: String = line.iter().map(|r| r.text.as_str()).collect();
            let mut now = 0.0;
            lines += 1.0;
            for word in text.split(' ') {
                let more = letters(word) + if now > 0.0 { size / 2.0 } else { 0.0 };
                if now > 0.0 && block.width.is_some_and(|w| now + more > w + 0.01) {
                    (now, lines) = (0.0, lines + 1.0);
                    now += letters(word);
                } else {
                    now += more;
                }
                width = width.max(now);
            }
        }
        let (w, h) = (block.width.unwrap_or(width), lines * size * 1.2);
        let left = block.at.0 - w * f64::from(block.side + 1) / 2.0;
        Measured {
            frame: [left, block.at.1 - size, w, h],
            width,
            first: size,
        }
    };
    blocks.iter().map(one).collect()
}

/// Each thing `design` has, in order: a shape's name or a text's start, and its box.
fn boxes(design: &Design) -> Vec<(String, [f64; 4])> {
    fn all(items: &[Item], out: &mut Vec<(String, [f64; 4])>) {
        for item in items {
            let (name, [x, y, right, bottom]) = match &item.made {
                Made::Group(members) => {
                    all(members, out);
                    continue;
                }
                Made::Text(block) => {
                    let [x, y, w, h] = sized(std::slice::from_ref(block))[0].frame;
                    let text = block.lines[0][0].text.chars().take(6).collect::<String>();
                    (text, [x, y, x + w, y + h])
                }
                Made::Shape(shape) => {
                    let name = match &shape.form {
                        Form::Preset { name, .. } => name,
                        Form::Path(_) => "path",
                        Form::Line(..) => "line",
                    };
                    (name.to_owned(), shape.form.extent())
                }
                Made::Picture(picture) => (picture.image.clone(), picture.extent()),
            };
            let tenth = |v: f64| (v * 10.0).round() / 10.0;
            out.push((name, [x, y, right - x, bottom - y].map(tenth)));
        }
    }
    let mut out = Vec::new();
    all(&design.items, &mut out);
    out
}

fn placed(inner: &str) -> Vec<(String, [f64; 4])> {
    boxes(&reading(inner))
}

/// What is made of `inner` in a group 200 wide with the style `more`.
fn group(more: &str, inner: &str) -> Vec<[f64; 4]> {
    let inner = format!("<g transform='translate(10 20)' style='display:flex; width:200px; {more}'>{inner}</g>");
    placed(&inner).into_iter().map(|(_, b)| b).collect()
}

fn said(inner: &str) -> Vec<String> {
    reading(inner).notes.into_iter().map(|n| n.what.into_owned()).collect()
}

const BAR: &str = "<rect width='20' height='10'/>";

#[test]
fn a_column_puts_each_child_under_the_text_before_it() {
    // forty letters of ten points: two lines in 100, three in 80
    let text = "<text font-size='10'>aaaaaaaaaaaaa bbbbbbbbbbbb cccccccccccc</text><text font-size='10' \
                style='margin-top:4px'>next</text>";
    let column = |w: u32| {
        placed(&format!(
            "<g transform='translate(10 20)' style='display:flex;flex-direction:column;gap:6px;width:{w}px'>{text}</g>"
        ))
    };
    assert_eq!(column(130)[0].1, [10.0, 20.0, 130.0, 24.0]);
    assert_eq!(column(130)[1].1, [10.0, 54.0, 130.0, 12.0]);
    assert_eq!(column(80)[0].1, [10.0, 20.0, 80.0, 36.0]);
    assert_eq!(column(80)[1].1, [10.0, 66.0, 80.0, 12.0]);
}

#[test]
fn a_row_shares_its_width_as_css_does() {
    let bar = |more: &str| format!("<rect height='10' style='{more}'/>");
    let widths = |more: &str, all: &[&str]| -> Vec<(f64, f64)> {
        let inner: String = all.iter().map(|m| bar(m)).collect();
        group(more, &inner).into_iter().map(|b| (b[0], b[2])).collect()
    };
    assert_eq!(widths("gap:20px", &["flex:1", "flex:2"]), [(10.0, 60.0), (90.0, 120.0)]);
    assert_eq!(widths("", &["width:50px", "flex:1"]), [(10.0, 50.0), (60.0, 150.0)]);
    assert_eq!(
        widths("", &["width:25%", "flex:1 1 auto"]),
        [(10.0, 50.0), (60.0, 150.0)]
    );
    assert_eq!(
        widths("", &["flex:0 0 120px", "flex:1"]),
        [(10.0, 120.0), (130.0, 80.0)]
    );
    assert_eq!(widths("padding:10px 20px", &["flex:1"]), [(30.0, 160.0)]);
    // a text gives way before a shape does
    let row = group(
        "gap:10px",
        "<circle r='15'/><text font-size='10'>aaaaaaaaaaaaaaaaaaaa bbbbbbbbbbbbbbbbbbbb</text>",
    );
    assert_eq!((row[0], row[1]), ([10.0, 20.0, 30.0, 30.0], [50.0, 20.0, 160.0, 24.0]));
    // and is not narrower than its longest word: the group is told
    let long = format!("<text font-size='20'>{}</text>", "a".repeat(30));
    let design = reading(&format!("<g id='g' style='display:flex;width:200px'>{BAR}{long}</g>"));
    let told = &design.overflow[0];
    assert_eq!(
        (told.id.as_deref(), told.needs.0, told.has.0),
        (Some("g"), 320.0, 200.0)
    );
}

#[test]
fn what_is_left_goes_where_the_group_says() {
    let bars = |more: &str| -> Vec<f64> { group(more, &BAR.repeat(3)).into_iter().map(|b| b[0] - 10.0).collect() };
    assert_eq!(bars("gap:5px"), [0.0, 25.0, 50.0]);
    assert_eq!(bars("justify-content:center"), [70.0, 90.0, 110.0]);
    assert_eq!(bars("justify-content:flex-end"), [140.0, 160.0, 180.0]);
    assert_eq!(bars("justify-content:space-between"), [0.0, 90.0, 180.0]);
    assert_eq!(bars("justify-content:space-evenly"), [35.0, 90.0, 145.0]);
    let down = |more: &str, inner: &str| group(&format!("height:50px; {more}"), inner)[0][1] - 20.0;
    assert_eq!(down("", BAR), 0.0);
    assert_eq!(down("align-items:center", BAR), 20.0);
    assert_eq!(down("align-items:end", BAR), 40.0);
    assert_eq!(
        down("", "<rect width='20' height='10' style='align-self:center'/>"),
        20.0
    );
    // a margin that takes the rest, and two lines of text on one baseline
    let foot = "<rect width='20' height='10' style='margin-top:auto'/>";
    assert_eq!(
        group("height:50px; flex-direction:column", &(BAR.to_owned() + foot))[1][1],
        60.0
    );
    let texts = "<text font-size='30'>a</text><text font-size='10'>b</text>";
    let line = group("align-items:baseline", texts);
    assert_eq!((line[0][1], line[1][1]), (20.0, 40.0));
}

#[test]
fn a_panel_is_as_large_as_what_is_in_it() {
    let card = |more: &str, inner: &str| {
        reading(&format!(
            "<g id='card' style='display:flex; flex-direction:column; {more}'>{inner}</g>"
        ))
    };
    let text = "<text font-size='10'>aaaa</text>";
    let made = card("padding:10px; background:#eee; border-radius:4px", text);
    assert_eq!(boxes(&made)[0], ("roundRect".to_owned(), [0.0, 0.0, 40.0, 32.0]));
    assert_eq!(boxes(&made)[1].1, [10.0, 10.0, 20.0, 12.0]);
    assert_eq!(made.items[0].ids, ["card"]);
    assert_eq!(made.items.len(), 1);
    // a border lies inside its box, and the content inside it
    let made = card("width:60px; padding:10px; border:2px solid red", text);
    assert_eq!(boxes(&made)[0].1, [1.0, 1.0, 58.0, 34.0]);
    assert_eq!(boxes(&made)[1].1[..2], [12.0, 12.0]);
    // its shadow falls from the panel; a rect as large as the group is one
    let shadow = card("filter:drop-shadow(0 2px 4px #888); padding:4px; background:#eee", text);
    let Made::Group(members) = &shadow.items[0].made else {
        panic!()
    };
    assert!(matches!(&members[0].made, Made::Shape(s) if s.shadow.is_some()));
    for rect in [
        "<rect width='100%' height='100%' fill='#eee'/>",
        "<rect x='0' y='0' width='100%' height='100%' fill='#eee'/>",
    ] {
        let made = card("padding:10px", &(rect.to_owned() + text));
        assert_eq!(boxes(&made)[0].1, [0.0, 0.0, 40.0, 32.0]);
        assert_eq!(boxes(&made)[1].1[..2], [10.0, 10.0]);
    }
    // of the size the group states, too
    let typed = format!("<rect x='0' y='0' width='90' height='70' fill='#eee'/>{text}");
    let made = card("width:90px; height:70px", &typed);
    assert_eq!((boxes(&made)[0].1, boxes(&made)[1].1[1]), ([0.0, 0.0, 90.0, 70.0], 0.0));
    let wide = card(
        "width:60px; padding:10px; box-sizing:content-box; background:#eee",
        text,
    );
    assert_eq!(boxes(&wide)[0].1[2], 80.0);
}

#[test]
fn a_child_with_a_place_of_its_own_stays_there() {
    let inner = "<text x='5' y='90'>typed</text><circle cx='30' cy='80' r='4'/><g transform='translate(9 9)'>\
                 <rect width='4' height='4'/></g><rect width='20' height='10' style='position:absolute'/>";
    let row = group("", &format!("{inner}{BAR}"));
    assert_eq!(row[1], [36.0, 96.0, 8.0, 8.0]);
    assert_eq!(row[2], [19.0, 29.0, 4.0, 4.0]);
    assert_eq!((row[3], row[4]), ([10.0, 20.0, 20.0, 10.0], [10.0, 20.0, 20.0, 10.0]));
    let notes = said(&format!("<g style='display:flex'>{inner}</g>"));
    assert_eq!(notes.len(), 1, "{notes:?}");
    // what begins where the group does has no place: written by habit
    for first in [
        "<text x='0' y='0' font-size='10'>aa</text>",
        "<rect x='0' y='0' width='10' height='12'/>",
        "<circle cx='5' cy='5' r='5'/>",
        "<ellipse cx='5' cy='6' rx='5' ry='6'/>",
        "<path d='M0 0h10v3l-5 9z'/>",
        "<g><circle cx='5' cy='5' r='5'/><rect x='2' width='2' height='2'/></g>",
    ] {
        assert_eq!(
            group("", &format!("{first}{BAR}"))[..].last().unwrap()[0],
            20.0,
            "{first}"
        );
        assert_eq!(
            said(&format!("<g style='display:flex'>{first}</g>")),
            [] as [&str; 0],
            "{first}"
        );
    }
}

#[test]
fn bars_and_lines_take_the_room() {
    let column = |inner: &str| group("flex-direction:column; gap:4px", inner);
    assert_eq!(column("<rect height='2'/>")[0], [10.0, 20.0, 200.0, 2.0]);
    assert_eq!(column("<rect width='40' height='2'/>")[0][2], 40.0);
    let line = "<line x1='0' y1='0' x2='100%' y2='0' stroke='red'/>";
    assert_eq!(column(&(BAR.to_owned() + line))[1], [10.0, 34.0, 200.0, 0.0]);
    let row = group(
        "align-items:center",
        &format!("{BAR}<line x2='9' stroke='red' style='flex:1'/>{BAR}"),
    );
    assert_eq!((row[1], row[2][0]), ([30.0, 25.0, 160.0, 0.0], 190.0));
    // a shape without a height is as tall as its row
    assert_eq!(
        group("", &format!("<rect width='3'/>{BAR}"))[0],
        [10.0, 20.0, 3.0, 10.0]
    );
}

#[test]
fn groups_nest_scale_and_turn() {
    let cards = "<g style='display:flex; flex:1; flex-direction:column; background:#eee; padding:5px'><text \
                 font-size='10'>aaaaaaaaaa bbbbbbbbbb</text></g>";
    let row = group("gap:20px", &format!("{cards}{}", cards.replace("aaaaaaaaaa ", "")));
    // both as tall as the taller
    assert_eq!((row[0], row[2]), ([10.0, 20.0, 90.0, 34.0], [120.0, 20.0, 90.0, 34.0]));
    // a box in such a group stacks what is in it, as HTML's do
    let boxed = group("", &format!("<g style='flex:1; padding:5px'>{BAR}{BAR}</g>"));
    assert_eq!(
        (boxed[0], boxed[1]),
        ([15.0, 25.0, 20.0, 10.0], [15.0, 35.0, 20.0, 10.0])
    );
    let twice = placed(&format!(
        "<g transform='translate(10 20) scale(2)' style='display:flex; gap:5px'>{BAR}<text font-size='10'>aa</text></g>"
    ));
    assert_eq!(
        (twice[0].1, twice[1].1),
        ([10.0, 20.0, 40.0, 20.0], [60.0, 20.0, 20.0, 24.0])
    );
    let turned = placed(&format!(
        "<g transform='translate(100 20) rotate(90)' style='display:flex; gap:5px'>{BAR}{BAR}</g>"
    ));
    assert_eq!(
        (turned[0].1, turned[1].1),
        ([90.0, 20.0, 10.0, 20.0], [90.0, 45.0, 10.0, 20.0])
    );
    // one inside a drawn group, which is placed by its size, and one drawn twice
    let inside = group(
        "",
        &format!("<g><g style='display:flex; gap:5px'>{BAR}{BAR}</g></g>{BAR}"),
    );
    assert_eq!(inside.iter().map(|b| b[0]).collect::<Vec<_>>(), [10.0, 35.0, 55.0]);
    let copied = placed(&format!(
        "<defs><g id='a' style='display:flex; gap:5px'>{BAR}{BAR}</g></defs><use href='#a' x='7'/><use href='#a' x='90'/>"
    ));
    assert_eq!(
        copied.iter().map(|b| b.1[0]).collect::<Vec<_>>(),
        [7.0, 32.0, 90.0, 115.0]
    );
}

#[test]
fn a_group_without_a_width_ends_at_the_slides_edge() {
    let long = format!("<text font-size='10'>{}</text>", "aaaa ".repeat(40));
    let inner = format!("<g transform='translate(300 150)' style='display:flex'>{long}</g>");
    let design = reading(&inner);
    assert_eq!(boxes(&design)[0].1[..3], [300.0, 140.0 + 10.0, 100.0]);
    assert!(design.notes[0].what.contains("give it a width"), "{:?}", design.notes);
    let told = &design.overflow[0];
    assert_eq!((told.id.as_deref(), told.label.as_str()), (None, "g 1"));
    assert_eq!((told.has, told.needs), ((100.0, 50.0), (100.0, 120.0)));
    let small = reading("<g transform='translate(300 150)' style='display:flex'><text font-size='10'>aaaa</text></g>");
    assert_eq!((small.notes.len(), small.overflow.len()), (0, 0));
}

#[test]
fn what_is_not_read_of_css_is_said() {
    let one = |style: &str, child: &str| {
        let bar = format!("<rect width='20' height='10' style='{child}'/>");
        said(&format!("<g style='display:flex; width:99px; {style}'>{bar}</g>"))
    };
    assert_eq!(
        one(
            "gap:4px; padding:3px 4px; align-items:center; flex-wrap:nowrap",
            "flex:1; margin:0 auto"
        )
        .len(),
        0
    );
    for (style, child, words) in [
        ("flex-wrap:wrap", "", "display:grid"),
        ("flex-direction:row-reverse", "", "in the order they show"),
        ("box-shadow:0 1px 2px red", "", "drop-shadow"),
        ("border-left:4px solid red", "", "thin rect"),
        ("max-width:200px", "", "give width"),
        ("gap:calc(1px + 2px)", "", "gap cannot be read"),
        ("", "order:2", "in the order they show"),
        ("sheen:gold", "", "sheen is left out"),
    ] {
        let said = one(style, child);
        assert!(said.len() == 1 && said[0].contains(words), "{style}{child}: {said:?}");
    }
    // outside such a group they are what they were
    let plain = said(&format!("<g style='gap:3px; background:red'>{BAR}</g>"));
    assert_eq!(
        plain,
        ["a background is not made: draw a rect first", "gap is left out"]
    );
}

/// What models write by habit is followed.
#[test]
fn slips_of_the_pen_are_followed() {
    let bars = BAR.repeat(3);
    let xs = |style: &str, inner: &str| -> Vec<f64> { group(style, inner).into_iter().map(|b| b[0]).collect() };
    assert_eq!(xs("gap:24", &bars), xs("gap:24px", &bars));
    let third = "<rect height='9' style='width:33%'/>".repeat(3);
    assert_eq!(xs("", &third), [10.0, 76.0, 142.0]);
    // the svg itself, whose view may begin elsewhere
    let own = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='50 0 400 200' style='display:flex; \
               justify-content:center; align-items:center'><rect width='20' height='10'/></svg>";
    let tree = crate::svg_picture::parse_svg(own.as_bytes()).unwrap();
    let area = (0.0, 0.0, 400.0, 200.0);
    let made = super::super::read(
        tree.root(),
        area,
        super::super::Given {
            theme: &|_| None,
            images: &images,
            values: &|_| None,
            objects: Objects::NONE,
            looks: &|_, _| Ok(None),
        },
        &mut |b| Some(sized(b)),
    )
    .unwrap();
    assert_eq!(boxes(&made)[0].1, [190.0, 95.0, 20.0, 10.0]);
    assert_eq!((made.notes.len(), made.overflow.len()), (0, 0));
    // line breaks: HTML's, a span as a block, a span with a place on the next line
    for second in [
        "<br/>bb",
        "<tspan style='display:block'>bb</tspan>",
        "<tspan x='0' dy='1.2em'>bb</tspan>",
    ] {
        let made = reading(&format!(
            "<g style='display:flex; width:200px'><text font-size='10'>aa{second}</text>{BAR}</g>"
        ));
        assert_eq!(boxes(&made)[0].1[3], 24.0, "{second}");
        assert_eq!(made.notes.len(), 0, "{second}: {:?}", made.notes);
    }
}

/// The texts are measured twice at most, however deep the groups lie, and not at all for a drawing
/// without them.
#[test]
fn texts_are_measured_twice_however_deep() {
    let mut inner = "<text font-size='10'>aaaaaaaaaa bbbbbbbbbb cccccccccc</text>".repeat(4);
    for _ in 0..12 {
        inner = format!("<g style='display:flex; flex-direction:column; padding:2px'>{inner}</g>");
    }
    let mut calls = Vec::new();
    let mut measure = |blocks: &[TextBlock]| {
        calls.push(blocks.len());
        Some(sized(blocks))
    };
    read_with(
        &format!("<g style='display:flex; width:150px'>{inner}</g>"),
        &mut measure,
    )
    .unwrap();
    // (each text as it is and its words, then each at its width)
    assert_eq!(calls, [8, 4]);
    calls.clear();
    read_with("<g><text x='3' y='9'>aa</text></g>", &mut |_| panic!()).unwrap();
}

#[test]
fn a_drawing_made_to_be_slow_or_wrong_is_no_matter() {
    let deep = |n: usize| "<g style='display:flex;flex:1'>".repeat(n) + BAR + &"</g>".repeat(n);
    assert!(read_in(&deep(30)).is_ok());
    assert!(read_in(&deep(40)).unwrap_err().0.contains("nested"));
    for style in [
        "width:1e300px; gap:-1e300px; padding:1e300px",
        "flex:1e300 1e300 1e300px; width:NaN",
        "width:-5px; height:-5px; background:red; border:1e9px solid red",
        "display:grid; grid-template-columns:repeat(999999999,1fr) 0fr -3fr",
    ] {
        let _ = read_in(&format!(
            "<g style='display:flex; {style}'><g style='{style}'>{BAR}<text>a</text></g></g>"
        ));
    }
}

/// A text is never told to wrap wider than a slide can have, whatever room it gets, and one that
/// needs more than its group has is told.
#[test]
fn a_text_wraps_no_wider_than_a_slide_can_have() {
    let width = |design: &Design| {
        let Made::Text(block) = &design.items[0].made else {
            panic!()
        };
        block.width
    };
    // (its longest word is 10,500 points wide)
    let long = format!("<text font-size='10'>{} bb</text>", "a".repeat(2100));
    let long = reading(&format!("<g style='display:flex;width:200px'>{long}</g>"));
    assert_eq!(width(&long), Some(MAX_COORDINATE));
    assert_eq!((long.overflow[0].needs.0, long.overflow[0].has.0), (10_500.0, 200.0));
    let twice = |style: &str| {
        let text = "<text font-size='10' style='flex:none;width:200%'>aa bb</text>";
        width(&reading(&format!("<g style='{style};width:9000px'>{text}</g>")))
    };
    assert_eq!(twice("display:flex"), Some(MAX_COORDINATE));
    assert_eq!(twice("display:flex;flex-direction:column"), Some(MAX_COORDINATE));
    assert_eq!(twice("display:grid"), Some(MAX_COORDINATE));
}

#[test]
fn a_grid_fills_its_columns_row_by_row() {
    let grid = |more: &str, inner: &str| group(&format!("display:grid; {more}"), inner);
    let bar = "<rect height='10'/>";
    let three = grid("grid-template-columns:repeat(3,1fr); gap:10px", &bar.repeat(5));
    assert_eq!(three[1], [80.0, 20.0, 60.0, 10.0]);
    assert_eq!(three[4], [80.0, 40.0, 60.0, 10.0]);
    let mixed = grid("grid-template-columns:50px 1fr 2fr; row-gap:4px", &bar.repeat(4));
    assert_eq!(
        mixed[..3].iter().map(|b| (b[0], b[2])).collect::<Vec<_>>(),
        [(10.0, 50.0), (60.0, 50.0), (110.0, 100.0)]
    );
    assert_eq!(mixed[3][1], 34.0);
    let auto = grid(
        "grid-template-columns:auto 1fr",
        &("<text font-size='10'>aaaa</text>".to_owned() + bar),
    );
    assert_eq!((auto[0][2], auto[1][0], auto[1][2]), (20.0, 30.0, 180.0));
    // two columns wide, and the next row
    let wide = "<rect height='10' style='grid-column:span 2'/>";
    let span = grid(
        "grid-template-columns:repeat(2,1fr); gap:10px",
        &format!("{bar}{wide}{bar}"),
    );
    assert_eq!((span[1], span[2][1]), ([10.0, 40.0, 200.0, 10.0], 60.0));
    // cells as tall as the tallest of their row, rows of a stated height share it
    let tall = format!("<rect/>{}", bar.replace("10", "30"));
    assert_eq!(grid("grid-template-columns:1fr 1fr", &tall)[0][3], 30.0);
    let rows = grid("height:100px; grid-template-rows:1fr 3fr", "<rect/><rect/>");
    assert_eq!((rows[0][3], rows[1][3]), (25.0, 75.0));
    let centred = grid("grid-template-columns:1fr 1fr; height:50px; place-items:center", BAR);
    assert_eq!(centred[0], [50.0, 40.0, 20.0, 10.0]);
}

/// Where the one text of a row stands, and that it has the group's box to itself.
#[test]
fn one_text_in_a_row_stands_where_it_says() {
    let row = |more: &str, text: &str| {
        format!("<g style='display:flex; width:200px; {more}'><text font-size='10' {text}>abcd</text></g>")
    };
    let left = |inner: &str| placed(inner).pop().unwrap().1[0];
    for (more, text, at) in [
        ("", "", 0.0),
        ("", "text-anchor='start'", 0.0),
        ("", "text-anchor='middle'", 90.0),
        ("text-align:right", "", 180.0),
        ("text-align:center", "", 90.0),
        // (said by the group, that goes first)
        ("justify-content:flex-end", "text-anchor='middle'", 180.0),
        ("flex-direction:column; align-items:flex-end", "", 180.0),
    ] {
        assert_eq!(left(&row(more, text)), at, "{more} {text}");
        assert_eq!(said(&row(more, text)), [""; 0], "{more} {text}");
    }
    let told = |inner: &str| said(inner).iter().any(|what| what.contains("justify-content on the g"));
    let two = |more: &str| {
        format!("<g style='display:flex; {more}'><text font-size='10' text-anchor='middle'>ab</text><text font-size='10'>cd</text></g>")
    };
    assert!(told(&two("width:200px")) && !told(&two("")) && !told(&two("width:200px; justify-content:center")));
    assert!(told(&row("justify-content:flex-start", "text-anchor='middle'")));
    let alone = |inner: &str| {
        reading(inner)
            .items
            .iter()
            .map(|item| item.place.alone)
            .collect::<Vec<_>>()
    };
    assert_eq!(alone(&row("background:tx1", "")), [None, Some(-1)]);
    assert_eq!(alone(&row("", "")), [None]);
    for (more, text, side) in [
        ("", "text-anchor='end'", 1),
        ("justify-content:center", "text-anchor='end'", 0),
        ("justify-content:flex-end", "", 1),
        ("", "style='margin-left:auto'", 1),
        ("flex-direction:column", "", -1),
        ("flex-direction:column; text-align:center", "", 0),
        ("flex-direction:column; align-items:flex-end", "", 1),
        ("display:grid; justify-items:center", "", 0),
    ] {
        let made = alone(&row(&format!("background:tx1; {more}"), text));
        assert_eq!(made, [None, Some(side)], "{more} {text}");
    }
    assert_eq!(alone(&two("background:tx1")), [None; 3]);
}
