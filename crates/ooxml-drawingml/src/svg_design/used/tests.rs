//! Shapes of a made-up slide placed by a drawing: `$gaps`, a table 300 by 90 whose text is 40 tall at a width
//! of 200 and grows as it gets narrower, `$chart` 120 by 60, `$logo`, a picture 40 by 20.

use super::super::tests::{design, read_in};
use super::super::Part;
use super::*;

fn known(href: &str) -> Option<Object> {
    let object = |size, sizing| {
        Some(Object {
            id: href.trim_start_matches('$').to_owned(),
            size,
            sizing,
        })
    };
    match href {
        "$gaps" | "gaps" => object((300.0, 90.0), Sizing::Rows),
        "$chart" => object((120.0, 60.0), Sizing::Free),
        "$logo" => object((40.0, 20.0), Sizing::Kept),
        _ => None,
    }
}

fn tall(_: &str, width: f64) -> Option<f64> {
    Some(8_000.0 / width)
}

pub(in super::super) const SLIDE: Objects<'static> = Objects {
    known: &known,
    tall: &tall,
};

/// Where each shape goes, by its address.
fn moved(inner: &str) -> Vec<(String, [f64; 4])> {
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let all = design(inner).moved.into_iter();
    all.map(|m| (m.id, m.frame.map(tenth))).collect()
}

/// A column 200 wide with `more`, at (10, 20), a bar 10 tall above and one below what is in it.
fn column(more: &str, inner: &str) -> String {
    let bar = "<rect height='10' fill='red'/>";
    format!(
        "<g transform='translate(10 20)' style='display:flex; flex-direction:column; gap:5px; width:200px; \
         {more}'>{bar}{inner}{bar}</g>"
    )
}

/// The top of the bar below.
fn below(inner: &str) -> f64 {
    match &design(inner).items.last().unwrap().made {
        super::super::Made::Shape(shape) => shape.form.extent()[1],
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_table_is_as_tall_as_its_text_and_what_is_below_moves_down() {
    let own = column("", "<use href='$gaps'/>");
    assert_eq!(moved(&own), [("gaps".to_owned(), [10.0, 35.0, 200.0, 40.0])]);
    assert_eq!(below(&own), 80.0);
    let narrow = column("", "<use href='$gaps' width='100'/>");
    assert_eq!(moved(&narrow)[0].1, [10.0, 35.0, 100.0, 80.0]);
    // a share of the height, or a height, is its rows' to share
    let share = column("height:160px", "<use href='$gaps' style='flex:1'/>");
    assert_eq!(moved(&share)[0].1, [10.0, 35.0, 200.0, 130.0]);
    assert_eq!(below(&share), 170.0);
    let stated = column("", "<use href='$gaps' height='70'/>");
    assert_eq!(moved(&stated)[0].1[3], 70.0);
}

#[test]
fn no_table_is_lower_than_its_text() {
    for (group, inner) in [
        ("height:50px", "<use href='$gaps' style='flex:1'/>"),
        ("height:50px", "<use href='$gaps'/>"),
        ("height:50px", "<use href='$gaps' height='12'/>"),
        ("height:50px", "<use href='$gaps' height='20%'/>"),
    ] {
        let drawing = column(group, inner);
        let read = design(&drawing);
        assert_eq!(read.moved[0].frame[3], 40.0, "{inner}");
        assert_eq!(below(&drawing), 80.0, "{inner}");
        assert_eq!(
            (read.overflow[0].needs.1, read.overflow[0].has.1),
            (70.0, 50.0),
            "{inner}"
        );
        assert_eq!(read.moved[0].short, Some(0));
        let table = Part::Shape("gaps".to_owned());
        assert_eq!(read.overflow[0].largest, Some((table, (200.0, 40.0))), "{inner}");
    }
    let row = "<g style='display:flex; width:200px; height:12px'><use href='$gaps' style='flex:1; height:6px'/></g>";
    assert_eq!(moved(row)[0].1, [0.0, 0.0, 200.0, 40.0]);
    let grid = "<g style='display:grid; grid-template-rows:12px 10px; width:200px'><use href='$gaps'/><rect \
                fill='red'/></g>";
    assert_eq!((moved(grid)[0].1[3], below(grid)), (40.0, 40.0));
}

#[test]
fn a_row_shares_its_width_with_a_table_and_a_chart() {
    let row = "<g style='display:flex; gap:20px; width:320px; height:150px'><use href='$gaps' style='flex:2'/><use \
               href='$chart' style='flex:1'/></g>";
    let all = moved(row);
    assert_eq!(all[0], ("gaps".to_owned(), [0.0, 0.0, 200.0, 40.0]));
    assert_eq!(all[1], ("chart".to_owned(), [220.0, 0.0, 100.0, 150.0]));
    assert!(design(row).overflow.is_empty());
}

#[test]
fn a_chart_keeps_its_size_and_a_picture_its_proportions() {
    assert_eq!(
        moved(&column("", "<use href='$chart'/>"))[0].1,
        [10.0, 35.0, 120.0, 60.0]
    );
    let share = column("height:130px", "<use href='$chart' style='flex:1'/>");
    assert_eq!(moved(&share)[0].1, [10.0, 35.0, 200.0, 100.0]);
    // narrower than it is by its share: no fault
    let less = column("height:60px", "<use href='$chart' style='flex:1'/>");
    assert_eq!(moved(&less)[0].1[3], 30.0);
    assert!(design(&less).overflow.is_empty());
    assert_eq!(
        moved(&column("", "<use href='$logo' width='100'/>"))[0].1,
        [10.0, 35.0, 100.0, 50.0]
    );
    let [x, y, w, h] = moved(&column(
        "height:130px",
        "<use href='$logo' style='flex:1; width:100%'/>",
    ))[0]
        .1;
    assert_eq!([x, y, w, h], [10.0, 35.0, 200.0, 100.0]);
}

#[test]
fn outside_a_group_its_x_and_y_place_it() {
    assert_eq!(
        moved("<use href='$gaps' x='5' y='6' width='100'/>")[0].1,
        [5.0, 6.0, 100.0, 80.0]
    );
    assert_eq!(
        moved("<use href='$gaps' x='5' y='6' width='100' height='95'/>")[0].1[3],
        95.0
    );
    assert_eq!(
        moved("<use href='$logo' x='0' y='0' height='10'/>")[0].1,
        [0.0, 0.0, 20.0, 10.0]
    );
    // as large as the drawing is on the slide, in a plain g among placed ones too
    let scaled = "<g transform='translate(8 0) scale(2)'><use href='$chart' x='1' y='2' width='30' height='20'/></g>";
    assert_eq!(moved(scaled)[0].1, [10.0, 4.0, 60.0, 40.0]);
    let among = column("", "<g><use href='$chart' x='3' y='4' width='50' height='30'/></g>");
    assert_eq!((moved(&among)[0].1, below(&among)), ([10.0, 35.0, 50.0, 30.0], 70.0));
}

#[test]
fn what_cannot_be_placed_is_refused() {
    let refused = |inner: &str| read_in(inner).unwrap_err().0;
    let twice = column("", "<use href='$gaps'/><use href='gaps'/>");
    assert!(
        refused(&twice).contains("use 2: gaps is placed twice"),
        "{}",
        refused(&twice)
    );
    let symbol = "<defs><g id='a'><use href='$gaps' x='1' y='1'/></g></defs><use href='#a'/><use href='#a' x='9'/>";
    assert!(refused(symbol).contains("placed twice"));
    assert!(refused("<use href='$gaps'/>").contains("display:flex"));
    assert!(refused("<g transform='rotate(9)'><use href='$gaps' x='1' y='1'/></g>").contains("cannot be turned"));
    assert!(refused("<g transform='scale(-1 1)' style='display:flex'><use href='$gaps'/></g>").contains("mirrored"));
    assert!(refused("<use href='$chart' x='1' y='1' width='0'/>").contains("no room"));
}

#[test]
fn a_use_of_the_svgs_own_is_as_before() {
    let own = design("<defs><rect id='gaps' width='9' height='9'/></defs><use href='#gaps' x='3'/>");
    assert_eq!((own.items.len(), own.moved.len()), (1, 0));
    let none = design("<rect width='1' height='1'/><use href='$other'/><use href='#other'/>");
    assert_eq!((none.notes.len(), none.moved.len()), (2, 0));
    let hidden = column("", "<use href='$gaps' style='display:none'/>");
    assert!(moved(&hidden).is_empty());
    let looks = design(&column("", "<use href='$gaps' fill='red'><title>Gaps</title></use>"));
    assert!(looks.notes.iter().any(|n| n.what.contains("keeps its look")));
}

#[test]
fn what_lies_outside_is_named_once() {
    let svg = "<svg xmlns='http://www.w3.org/2000/svg'><use href='$b'/><g><use href='256.7'/><use href='$b'/></g><use \
               href='#c'/><image href='b1'/></svg>";
    let tree = crate::svg_picture::parse_svg(svg.as_bytes()).unwrap();
    assert_eq!(outside(tree.root()), ["$b", "256.7"]);
}

#[test]
fn the_largest_part_is_named_by_its_id_or_its_words() {
    let largest = |inner: &str| {
        design(&column("height:20px", inner)).overflow[0]
            .largest
            .clone()
            .unwrap()
            .0
    };
    let rows = "<g style='display:flex'><text font-size='30'>Doors and windows of the yard</text></g>";
    assert_eq!(largest(rows), Part::Text("Doors and windows of the\u{2026}".to_owned()));
    let card = "<g id='card' style='display:flex'><rect id='in' width='9' height='40'/></g>";
    assert_eq!(largest(card), Part::Id("card".to_owned()));
    assert_eq!(largest("<rect width='9' height='40'/>"), Part::Tag("rect".to_owned()));
}
