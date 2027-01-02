//! What an element with a `look` is read as, in made-up looks.

use super::super::tests::{design, notes, read_in, shape};
use super::super::{Fill, Item, Made, Run, Shape};
use super::*;

/// `card` (a fill, a line, a text of 20), `figure` (a text alone), `edge` (a dashed line alone).
pub(in super::super) fn looks(name: &str, element: &str) -> Result<Option<Arc<Dress>>, SvgError> {
    let words = |text: &str| Some(text.to_owned());
    let text = |colour: &str, size: f64, bold| DressText {
        colour: words(colour),
        size: Some(size),
        bold,
        italic: None,
    };
    let dress = match name {
        "none" => return Ok(None),
        "card" => Dress {
            fill: words("accent1 alpha=50%"),
            line: words("tx1"),
            width: Some(2.0),
            text: Some(text("accent1", 20.0, None)),
            ..Dress::default()
        },
        "figure" => Dress {
            text: Some(text("tx1", 32.0, Some(true))),
            ..Dress::default()
        },
        "edge" => Dress {
            line: words("accent1"),
            width: Some(3.0),
            dash: Some("dash"),
            ..Dress::default()
        },
        // (an icon of 20 on a tile of 30; on one of no stated side; on none)
        "tile" | "bare" | "pin" => Dress {
            fill: words("accent1").filter(|_| name != "pin"),
            icon: Some(super::DressIcon {
                colour: words("tx1"),
                size: Some(20.0),
                tile: (name == "tile").then_some(30.0),
            }),
            ..Dress::default()
        },
        _ => return Err(SvgError(format!("{element}: no look {name}"))),
    };
    let name = name.to_owned();
    Ok(Some(Arc::new(Dress { name, ..dress })))
}

fn every(inner: &str) -> (Vec<Shape>, Vec<Run>) {
    fn all(items: Vec<Item>, out: &mut (Vec<Shape>, Vec<Run>)) {
        for item in items {
            match item.made {
                Made::Shape(shape) => out.0.push(*shape),
                Made::Text(block) => out.1.extend(block.lines.into_iter().flatten()),
                Made::Group(members) => all(members, out),
                Made::Picture(_) => {}
            }
        }
    }
    let mut out = (Vec::new(), Vec::new());
    all(design(inner).items, &mut out);
    out
}

fn colour(fill: Option<&Fill>) -> (String, f64) {
    match fill {
        Some(Fill::Solid(colour)) => (colour.theme.clone().unwrap_or_default(), colour.alpha),
        other => panic!("{other:?}"),
    }
}

fn own(shape: &Shape) -> Own {
    shape.worn.as_ref().unwrap().own
}

/// A run's size and colour, and which of its size, bold and colour are its look's.
fn run(run: &Run) -> (f64, String, [bool; 3]) {
    let of = run.look.as_ref().map_or([false; 3], |l| [l.size, l.bold, l.colour]);
    (run.size, run.colour.theme.clone().unwrap_or_default(), of)
}

const RECT: &str = "width='90' height='40'";

#[test]
fn a_shape_has_its_look_under_what_it_says() {
    let card = shape(&format!("<rect {RECT} look='card'/>"));
    assert_eq!(colour(card.fill.as_ref()), ("accent1".to_owned(), 0.5));
    let line = card.stroke.as_ref().unwrap();
    assert_eq!((line.width, colour(Some(&line.paint)).0), (2.0, "tx1".to_owned()));
    assert_eq!(own(&card), Own::default());
    // its own, by an attribute, a style or a class; a line's parts each
    let class = "<style>.r{fill:tx1}</style>";
    for said in ["fill='tx1'", "style='fill:tx1'", "class='r'"] {
        let (shapes, _) = every(&format!("{class}<rect {RECT} look='card' {said}/>"));
        assert_eq!(colour(shapes[0].fill.as_ref()).0, "tx1", "{said}");
        assert!(own(&shapes[0]).fill && !own(&shapes[0]).line, "{said}");
    }
    let thick = shape(&format!("<rect {RECT} look='card' stroke-width='5' rx='4'/>"));
    let line = thick.stroke.as_ref().unwrap();
    assert_eq!((line.width, colour(Some(&line.paint)).0), (5.0, "tx1".to_owned()));
    assert!(own(&thick).line && own(&thick).corner && !own(&thick).fill);
    // nearer than what is around it, unless it says nothing of that
    let (shapes, _) = every(&format!(
        "<g fill='tx1'><rect {RECT} look='card'/><rect {RECT} look='edge'/></g>"
    ));
    assert_eq!(colour(shapes[0].fill.as_ref()).0, "accent1");
    assert!(!own(&shapes[0]).fill && own(&shapes[1]).fill);
    // black, as an SVG has it, where neither says a fill; an open path has none then
    let edge = shape(&format!("<rect {RECT} look='edge'/>"));
    assert!(matches!(edge.fill, Some(Fill::Solid(ref c)) if c.rgb == [0; 3] && !c.stated));
    assert!(edge.stroke.unwrap().dash.is_some());
    assert_eq!(shape("<path d='M0 0 Q 30 40 60 0' look='edge'/>").fill, None);
    // half seen through: no look's from then on
    assert!(own(&shape(&format!("<rect {RECT} look='card' opacity='.5'/>"))).fill);
    assert_eq!(shape(&format!("<rect {RECT} look='none'/>")).worn, None);
    assert_eq!(shape(&format!("<rect {RECT} look=''/>")).worn, None);
}

#[test]
fn a_group_that_places_has_a_box_in_its_look_and_gives_its_texts() {
    let inner = "<text>a</text><text font-size='11'>b</text><text fill='tx1'>c</text>";
    let (shapes, runs) = every(&format!(
        "<g look='card' style='display:flex; flex-direction:column; width:200px'>{inner}<text look='figure'>d</text></g>"
    ));
    assert_eq!(shapes.len(), 1);
    assert_eq!(own(&shapes[0]), Own::default());
    // (its line is inside its box)
    assert!(matches!(shapes[0].form, super::super::Form::Preset { frame, .. } if frame[0] == 1.0 && frame[2] == 198.0));
    let accent = || "accent1".to_owned();
    assert_eq!(run(&runs[0]), (20.0, accent(), [true, false, true]));
    assert_eq!(run(&runs[1]), (11.0, accent(), [false, false, true]));
    assert_eq!(run(&runs[2]), (20.0, "tx1".to_owned(), [true, false, false]));
    assert_eq!(run(&runs[3]), (32.0, "tx1".to_owned(), [true; 3]));
    assert_eq!(runs[3].look.as_ref().unwrap().dress.name, "figure");
    // what is between says it nearer, also by a class; a box of its own colour
    let (shapes, runs) = every(
        "<style>.s{font-size:12px}</style><g look='card' style='display:flex; background:tx1'><g class='s'>\
         <text>a</text></g></g>",
    );
    assert_eq!(colour(shapes[0].fill.as_ref()).0, "tx1");
    assert!(own(&shapes[0]).fill);
    assert_eq!(run(&runs[0]), (12.0, accent(), [false, false, true]));
    assert!(runs[0].look.as_ref().unwrap().filled);
    // a look of text alone draws none; a group placed in one is a box by its look
    assert_eq!(
        every("<g look='figure' style='display:flex'><text>a</text></g>")
            .0
            .len(),
        0
    );
    let (shapes, _) = every("<g style='display:flex'><g look='card'><text>a</text></g></g>");
    assert_eq!(shapes.len(), 1);
    // points of the slide, however the drawing is scaled
    let (_, runs) = every("<g transform='scale(2)' look='card'><text>a</text></g>");
    assert_eq!(runs[0].size, 20.0);
}

#[test]
fn a_plain_group_has_it_on_its_rearmost_shape() {
    let (shapes, runs) = every(&format!(
        "<g look='card'><path d='M0 0 L9 9' fill='none' stroke='tx1'/><rect {RECT}/><circle r='9'/><text>a</text></g>"
    ));
    let worn: Vec<bool> = shapes.iter().map(|s| s.worn.is_some()).collect();
    assert_eq!(worn, [false, true, false]);
    assert_eq!(run(&runs[0]).0, 20.0);
    let (shapes, runs) = every(&format!("<g look='card' fill='tx1'><rect {RECT}/><text>a</text></g>"));
    assert!(own(&shapes[0]).fill && runs[0].look.as_ref().unwrap().filled);
    let said = |inner: &str| notes(inner).into_iter().map(|(_, what, _)| what).collect::<Vec<_>>();
    let several = said(&format!("<g look='card'><rect {RECT}/><rect {RECT}/></g>"));
    assert_eq!(
        several,
        ["its look is on its rearmost filled shape alone, rect 1, and on its texts"]
    );
    assert!(said("<g look='card'><text>a</text></g>")[0].contains("display:flex"));
}

#[test]
fn a_look_that_is_nowhere_or_for_nothing_is_said() {
    let error = read_in(&format!("<rect {RECT}/><rect {RECT} look='crad'/>")).unwrap_err();
    assert_eq!(error.0, "rect 2: no look crad");
    let said = |inner: &str| notes(inner).into_iter().map(|(_, what, _)| what).collect::<Vec<_>>();
    assert_eq!(
        said("<use href='#r' look='card'/><rect id='r' width='9' height='9'/>"),
        ["a look is for a shape, an image, a text or a g"]
    );
    assert_eq!(
        said("<text look='edge'>a</text>"),
        ["a text takes a look's text, and its look says none"]
    );
    let lost = said(&format!("<line x2='9' look='figure'/><rect {RECT}/>"));
    assert_eq!(lost, ["neither it nor its look says a fill or a line: nothing shows"]);
    // a colour of a look is one of a look alone
    assert!(said(&format!("<rect {RECT} fill='look:mauve'/>"))[0].contains("grey"));
}
