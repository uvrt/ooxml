//! Tables that go on where their first part was not: in a wider or a narrower column, on
//! another page, beside a drawing. Every word of a row split there is drawn once, a page
//! field in it says the page it is drawn on, and an edit that moves the table into or out
//! of the room beside a drawing gives a full layout's pages. Made-up documents over one
//! face (`support::Mono`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::relayout::verify;
use crate::support::{anchor, engine, field, model, open, para, run, sect};
use ooxml_word_layout::fields::{field_values, page_fields};
use ooxml_word_layout::flow::FlowItem;
use ooxml_word_layout::DocumentLayout;
use ooxml_word_model::model::Block;
use std::collections::BTreeMap;
use std::sync::Arc;

const MODE15: &str = r#"<w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="15"/></w:compat>"#;

/// How a table's width is stated: in percent, sized from its content, or fixed.
const WIDTHS: [&str; 3] = [
    r#"<w:tblW w:w="5000" w:type="pct"/><w:tblLayout w:type="fixed"/>"#,
    r#"<w:tblW w:w="0" w:type="auto"/>"#,
    r#"<w:tblW w:w="0" w:type="auto"/><w:tblLayout w:type="fixed"/>"#,
];

fn words(n: usize) -> String {
    (0..n).map(|k| format!("w{k:02}x")).collect::<Vec<_>>().join(" ")
}

/// A table of two columns of `width` twips, one row, each cell `content`.
fn table(widths: &str, width: i64, content: &str) -> String {
    let cell = format!("<w:tc><w:tcPr/>{content}</w:tc>");
    format!(
        r#"<w:tbl><w:tblPr>{widths}<w:tblCellMar><w:left w:w="0" w:type="dxa"/><w:right w:w="0" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid>{}</w:tblGrid><w:tr>{cell}{cell}</w:tr></w:tbl>"#,
        format!(r#"<w:gridCol w:w="{width}"/>"#).repeat(2)
    )
}

/// Two columns, the first `first` twips wide and the second `second`.
fn columns(first: i64, second: i64) -> String {
    sect("nextPage", 2)
        .replace(r#"<w:pgSz w:w="2880""#, r#"<w:pgSz w:w="4320""#)
        .replace(
            r#"<w:cols w:num="2" w:space="120"/>"#,
            &format!(
                r#"<w:cols w:num="2" w:equalWidth="0"><w:col w:w="{first}" w:space="120"/><w:col w:w="{second}"/></w:cols>"#
            ),
        )
}

/// How often each paragraph's line of the document's table is drawn, as `(block, first
/// character)`: read from the layout each row was placed in.
fn starts(layout: &DocumentLayout) -> BTreeMap<(usize, usize), usize> {
    let mut out = BTreeMap::new();
    for row in layout.pagination.pages.iter().flat_map(|p| &p.rows) {
        let FlowItem::Table(t) = &layout.flow.items[row.item] else {
            panic!("a row of no table");
        };
        for line in row.flow(t).lines(&row.row) {
            *out.entry((line.block, line.line)).or_insert(0) += 1;
        }
    }
    out
}

/// Every line of every paragraph of the table is drawn once, all of them in one layout.
fn drawn_once(layout: &DocumentLayout, at: &str) {
    assert!(
        layout.pagination.stopped.is_none(),
        "{at}: {:?}",
        layout.pagination.stopped
    );
    let rows: Vec<_> = layout.pagination.pages.iter().flat_map(|p| &p.rows).collect();
    assert!(rows.iter().any(|r| r.row.split), "{at}: the row is split");
    let sized: Vec<_> = rows.iter().map(|r| r.room.as_ref().map(|room| room.at.sized)).collect();
    let FlowItem::Table(t) = &layout.flow.items[rows[0].item] else {
        panic!("a row of no table");
    };
    let own = |flow: &Arc<dyn ooxml_word_layout::table::TableFlow>| {
        (0..2)
            .map(|b| flow.paragraph(b).unwrap().measured.lines.len())
            .collect::<Vec<_>>()
    };
    let first = own(rows[0].flow(t));
    for row in &rows {
        assert_eq!(own(row.flow(t)), first, "{at}: one layout's lines: {sized:?}");
    }
    let expected: BTreeMap<(usize, usize), usize> = first
        .iter()
        .enumerate()
        .flat_map(|(block, n)| (0..*n).map(move |line| ((block, line), 1)))
        .collect();
    assert_eq!(starts(layout), expected, "{at}");
}

#[test]
fn a_row_split_across_columns_and_pages_draws_each_line_once() {
    for settings in [None, Some(MODE15)] {
        for widths in WIDTHS {
            for (first, second) in [(2280, 1200), (1200, 2280)] {
                for before in [0, 4, 9] {
                    let fill: String = (0..before).map(|_| para("", &run("f"))).collect();
                    let body = format!(
                        "{fill}{}{}{}",
                        table(widths, 580, &para("", &run(&words(40)))),
                        para("", &run("e")),
                        columns(first, second)
                    );
                    let mut m = model();
                    let d = open(&mut m, &body, settings);
                    let layout = engine().lay_out(&mut m, &d);
                    drawn_once(
                        &layout,
                        &format!("{settings:?} {widths} {first}/{second} after {before}"),
                    );
                }
            }
        }
    }
}

/// `before` one-line paragraphs, one anchoring a drawing at the column's left, one more
/// beside it, and a table that fits in the room right of it.
fn beside(before: usize, widths: &str, content: &str) -> String {
    let fill: String = (0..before).map(|_| para("", &run("f"))).collect();
    let anchored = para("", &format!("{}{}", anchor("wrapSquare", 0, 0, 1500, 900), run("a")));
    let page = sect("nextPage", 1).replace(r#"<w:pgSz w:w="2880""#, r#"<w:pgSz w:w="4320""#);
    format!(
        "{fill}{anchored}{}{}{}{page}",
        para("", &run("b")),
        table(widths, 900, content),
        para("", &run("e"))
    )
}

/// The layout, and whether a row of it stands beside the drawing.
fn lay_out(body: &str, settings: Option<&str>) -> (DocumentLayout, bool) {
    let mut m = model();
    let d = open(&mut m, body, settings);
    let layout = engine().lay_out(&mut m, &d);
    let room = |r: &ooxml_word_layout::paginate::PlacedTableRow| r.room.as_ref().is_some_and(|room| room.at.left > 0);
    let beside = layout.pagination.pages.iter().flat_map(|p| &p.rows).any(room);
    (layout, beside)
}

#[test]
fn a_row_split_beside_a_drawing_goes_on_in_its_room() {
    let mut in_room = 0;
    for settings in [None, Some(MODE15)] {
        for widths in WIDTHS {
            for before in 0..5 {
                let at = format!("{settings:?} {widths} after {before}");
                let (layout, beside) = lay_out(&beside(before, widths, &para("", &run(&words(40)))), settings);
                drawn_once(&layout, &at);
                if beside {
                    in_room += 1;
                    let rows = layout.pagination.pages.iter().flat_map(|p| &p.rows);
                    let rooms: Vec<_> = rows.map(|r| r.room.as_ref().map(|room| room.at)).collect();
                    assert!(rooms.iter().all(|r| *r == rooms[0]), "{at}: {rooms:?}");
                }
            }
        }
    }
    assert!(in_room > 0, "some table goes beside the drawing");
}

/// A `PAGE` field in a cell says the page its line is drawn on, where the table's own
/// layout would put that line on the page before.
#[test]
fn a_page_field_in_a_room_says_the_page_it_is_drawn_on() {
    let content = format!("{}{}", para("", &run(&words(12))), para("", &field("PAGE", "9")));
    let mut moved = 0;
    for before in 0..6 {
        let mut m = model();
        let d = open(&mut m, &beside(before, WIDTHS[1], &content), None);
        let layout = engine().lay_out(&mut m, &d);
        let values = field_values(&layout.document, &layout, &page_fields(&layout.document));
        let table = layout.flow.items.iter().find_map(|i| match i {
            FlowItem::Table(t) => Some(t),
            _ => None,
        });
        let table = table.unwrap();
        for ((block, _), value) in &values {
            let drawn = layout.pagination.pages.iter().position(|p| {
                p.rows.iter().any(|r| {
                    let lines = r.flow(table).lines(&r.row);
                    lines.iter().any(|l| table.block + l.block == *block)
                })
            });
            assert_eq!(
                *value,
                (drawn.unwrap() + 1).to_string(),
                "after {before}, block {block}"
            );
            // The page a reading of the table's own layout gives.
            let own = layout.pagination.pages.iter().position(|p| {
                p.rows.iter().any(|r| {
                    table.flow.stacks(r.row.row).iter().enumerate().any(|(c, stack)| {
                        let from = if r.row.continued { r.row.start[c].index() } else { 0 };
                        let to = if r.row.split { r.row.end[c].index() } else { stack.len() };
                        let mut here = stack.iter().take(to).skip(from).flatten();
                        here.any(|b| table.block + b == *block)
                    })
                })
            });
            moved += usize::from(own != drawn);
        }
    }
    assert!(
        moved > 0,
        "some field's page is not the one the table's own layout gives"
    );
}

/// `body` with its table the one of the version before, as an edit elsewhere shares it.
fn shared_tables(before: &[Block], body: &[Block]) -> Arc<[Block]> {
    let table = before.iter().find(|b| matches!(b, Block::Table(_)));
    let kept = |b: &Block| match (b, table) {
        (Block::Table(_), Some(table)) => table.clone(),
        _ => b.clone(),
    };
    body.iter().map(kept).collect()
}

/// Paragraphs added and removed above a table that goes beside a drawing on some pages and
/// not on others, and the drawing made narrower, moved away and put back, where the page
/// after starts at the same line of the table in another room: each version laid out again
/// is that version laid out whole.
#[test]
fn an_edit_above_moves_a_table_into_and_out_of_a_room() {
    for settings in [None, Some(MODE15)] {
        for widths in [WIDTHS[0], WIDTHS[2]] {
            let body = |(before, drawing): (usize, i64)| {
                let tail: String = (0..12).map(|k| para("", &run(&format!("t{k}")))).collect();
                let one = beside(before, widths, &para("", &run(&words(40))));
                let one = one.replacen(&para("", &run("e")), &tail, 1);
                one.replacen(
                    &anchor("wrapSquare", 0, 0, 1500, 900),
                    &anchor("wrapSquare", 0, 0, drawing, 900),
                    1,
                )
            };
            let mut rooms = std::collections::BTreeSet::new();
            for shared in [false, true] {
                let mut kept_model = model();
                let mut kept = engine();
                let d = open(&mut kept_model, &body((1, 1500)), settings);
                let mut previous = kept.lay_out(&mut kept_model, &d);
                for version in [
                    (2, 1500),
                    (2, 1200),
                    (5, 1200),
                    (5, 1500),
                    (1, 1500),
                    (1, 3000),
                    (1, 1500),
                ] {
                    let at = format!("{settings:?} {widths} after {version:?}");
                    let text = body(version);
                    let mut d = open(&mut kept_model, &text, settings);
                    if shared {
                        d.body = shared_tables(&previous.document.body, &d.body);
                    }
                    let relaid = kept.relayout(&mut kept_model, &d, &previous);
                    if shared {
                        // The pages alone: its table's names are the version before's.
                        let mut fresh = model();
                        let d = open(&mut fresh, &text, settings);
                        let whole = engine().lay_out(&mut fresh, &d);
                        assert!(relaid.pagination == whole.pagination, "{at}: {:?}", relaid.relaid);
                    } else {
                        let of = (&relaid, &previous);
                        verify(&at, (&mut kept, &mut kept_model), of, (&text, settings, &[]));
                    }
                    let pages = &relaid.pagination.pages;
                    rooms.extend(pages.iter().map(|p| p.room_before.map(|r| r.left)));
                    previous = relaid;
                }
            }
            if widths == WIDTHS[2] {
                assert!(rooms.len() > 2, "the table goes on in rooms and out of them: {rooms:?}");
            }
        }
    }
}
