//! Tables on made-up documents over one face (support::Mono; a page of 2160 twips holds
//! seven lines; a 1080-twip column holds one 8-letter word a line): a row as tall as its
//! tallest cell, a row split across pages under its repeated header, a row that may not
//! split moved whole, a cell merged down making its last row taller, a nested table one
//! line as tall as itself, and the lines placed rows draw; floating tables nested in a cell:
//! their row down to their foot, held in the cell, split at the page's foot, taller than a
//! page, and two levels deep.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use crate::support;

use ooxml_word_layout::flow::FlowItem;
use ooxml_word_layout::paginate::Position;
use ooxml_word_layout::px::Px;
use ooxml_word_layout::table::{CellAt, TableFlow};
use ooxml_word_layout::tables::MeasuredTable;
use ooxml_word_layout::DocumentLayout;
use support::{engine, model, open, para, run, sect};

const WORD: &str = "abcdefgh";

fn words(n: usize) -> String {
    vec![WORD; n].join(" ")
}

fn cell(tcpr: &str, content: &str) -> String {
    format!("<w:tc><w:tcPr>{tcpr}</w:tcPr>{content}</w:tc>")
}

fn text_cell(tcpr: &str, n: usize) -> String {
    cell(tcpr, &para("", &run(&words(n))))
}

fn row(trpr: &str, cells: &[String]) -> String {
    format!("<w:tr><w:trPr>{trpr}</w:trPr>{}</w:tr>", cells.concat())
}

/// A fixed table of `columns` 1080-twip columns, no margins and no borders.
fn table(columns: usize, rows: &[String]) -> String {
    format!(
        r#"<w:tbl><w:tblPr><w:tblLayout w:type="fixed"/><w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="0" w:type="dxa"/><w:bottom w:w="0" w:type="dxa"/><w:right w:w="0" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tblGrid>{}</w:tblGrid>{}</w:tbl>"#,
        r#"<w:gridCol w:w="1080"/>"#.repeat(columns),
        rows.concat()
    )
}

fn lay_out(body: &str) -> DocumentLayout {
    let mut m = model();
    let d = open(&mut m, &format!("{body}{}", sect("nextPage", 1)), None);
    engine().lay_out(&mut m, &d)
}

/// One line's pitch: a one-line paragraph's.
fn pitch() -> Px {
    let layout = lay_out(&para("", &run(WORD)));
    layout.flow.items[0].para().unwrap().measured.heights[0].pitch()
}

fn measured(layout: &DocumentLayout, item: usize) -> &MeasuredTable {
    let FlowItem::Table(t) = &layout.flow.items[item] else {
        panic!("item {item} is not a table: {:?}", layout.flow.items[item]);
    };
    t.flow.as_any().downcast_ref::<MeasuredTable>().unwrap()
}

fn lines(n: i64) -> Px {
    pitch().scale(i128::from(n), 1).unwrap()
}

#[test]
fn a_row_is_its_tallest_cell() {
    let layout = lay_out(&table(2, &[row("", &[text_cell("", 1), text_cell("", 3)])]));
    assert!(layout.pagination.stopped.is_none(), "{:?}", layout.pagination.stopped);
    let t = measured(&layout, 0);
    assert_eq!(t.rows[0].height, lines(3));
    assert_eq!(t.rows[0].cells[1].stack.len(), 3);
}

#[test]
fn a_measured_cell_shares_the_model_s_resolved_cell() {
    let mut m = model();
    let body = table(2, &[row("", &[text_cell("", 1), text_cell("", 3)])]);
    let d = open(&mut m, &format!("{body}{}", sect("nextPage", 1)), None);
    let layout = engine().lay_out(&mut m, &d);
    let ooxml_word_model::model::Block::Table(source) = &d.body[0] else {
        panic!("not a table: {:?}", d.body[0]);
    };
    let resolved = m.resolve_table(&d, source);
    let t = measured(&layout, 0);
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.cells.iter().enumerate() {
            assert!(std::sync::Arc::ptr_eq(&cell.resolved, &resolved.rows[r].cells[c]));
        }
    }
}

#[test]
fn a_row_splits_under_its_repeated_header() {
    let body = table(
        2,
        &[
            row("<w:tblHeader/>", &[text_cell("", 1), text_cell("", 1)]),
            row("", &[text_cell("", 1), text_cell("", 12)]),
        ],
    );
    let layout = lay_out(&body);
    let pages = &layout.pagination.pages;
    assert_eq!(
        pages.len(),
        2,
        "{:?}",
        pages.iter().map(|p| p.start.clone()).collect::<Vec<_>>()
    );
    // The header and six lines of the row on the first page; the header again and the
    // row's other six lines on the second.
    assert_eq!(
        pages[1].start,
        Position {
            item: 0,
            line: 1,
            part: vec![CellAt::at(1), CellAt::at(6)]
        }
    );
    let second = &pages[1].rows;
    assert!(second[0].row.header && second[0].row.row == 0, "{second:?}");
    assert!(second[1].row.continued && second[1].row.row == 1, "{second:?}");
    let drawn = measured(&layout, 0).lines(&second[1].row);
    assert_eq!(drawn.len(), 6);
    assert_eq!(drawn[0].top, second[1].row.top);
}

#[test]
fn a_row_that_may_not_split_moves_whole() {
    let body = format!(
        "{}{}",
        para("", &run(&words(12))),
        table(2, &[row("<w:cantSplit/>", &[text_cell("", 3), text_cell("", 1)])])
    );
    let layout = lay_out(&body);
    let starts: Vec<Position> = layout.pagination.pages.iter().map(|p| p.start.clone()).collect();
    // The paragraph's last five lines leave two on the second page: the row of three lines,
    // which would split there, moves whole to the third.
    assert_eq!(starts.last(), Some(&Position::at(1, 0)), "{starts:?}");
}

#[test]
fn a_cell_merged_down_makes_its_last_row_taller() {
    let body = table(
        2,
        &[
            row("", &[text_cell(r#"<w:vMerge w:val="restart"/>"#, 4), text_cell("", 1)]),
            row("", &[cell(r#"<w:vMerge/>"#, &para("", "")), text_cell("", 1)]),
        ],
    );
    let layout = lay_out(&body);
    let t = measured(&layout, 0);
    assert_eq!(t.rows[0].height, lines(1));
    assert_eq!(t.rows[1].height, lines(3));
    assert_eq!(t.rows[0].cells[0].span_height, Some(lines(4)));
}

#[test]
fn a_nested_table_is_one_line_as_tall_as_itself() {
    let inner = table(1, &[row("", &[text_cell("", 1)]), row("", &[text_cell("", 2)])]);
    let body = table(
        2,
        &[row(
            "",
            &[cell("", &format!("{inner}{}", para("", ""))), text_cell("", 1)],
        )],
    );
    let layout = lay_out(&body);
    let t = measured(&layout, 0);
    // The empty paragraph after the nested table takes no room.
    assert_eq!(t.rows[0].height, lines(3));
    let page = &layout.pagination.pages[0];
    let drawn = t.lines(&page.rows[0].row);
    // The nested table's three lines, then the other cell's one.
    assert_eq!(drawn.iter().map(|l| l.block).collect::<Vec<_>>(), vec![0, 1, 1, 3]);
}

#[test]
fn a_row_reaching_billions_of_columns_is_not_laid_out() {
    // a span of 2147483645 (the largest Word opens) or 2147483647 widens no grid past the
    // 63 columns a Word table takes: the table is refused through the not-laid-out path,
    // quickly and without a column each
    for span in ["2147483645", "2147483647"] {
        let started = std::time::Instant::now();
        let wide = text_cell(&format!(r#"<w:gridSpan w:val="{span}"/>"#), 1);
        let body = table(
            2,
            &[
                row("", &[wide, text_cell("", 1)]),
                row("", &[text_cell("", 1), text_cell("", 1)]),
            ],
        );
        let layout = lay_out(&body);
        let stopped = layout.pagination.stopped.as_ref().expect("the table is not laid out");
        let reach = span.parse::<i64>().unwrap() + 1;
        assert!(
            stopped
                .reason
                .contains(&format!("row 0 reaches {reach} grid columns, past the 63")),
            "{stopped:?}"
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
    }
}

#[test]
fn a_row_reaching_past_its_grid_within_63_columns_is_laid_out_as_before() {
    // three columns on a grid of two: widened as before, not refused
    let wide = text_cell(r#"<w:gridSpan w:val="2"/>"#, 1);
    let layout = lay_out(&table(2, &[row("", &[wide, text_cell("", 1)])]));
    assert!(layout.pagination.stopped.is_none(), "{:?}", layout.pagination.stopped);
}

/// A floating table of `rows` one-word rows, `width` twips wide, positioned by `at`, `inside`
/// before its first word.
fn floating(rows: usize, width: i64, at: &str, inside: &str) -> String {
    let one = |k: usize| {
        let inside = if k == 0 { inside } else { "" };
        row("", &[cell("", &format!("{inside}{}", para("", &run("n"))))])
    };
    let rows: String = (0..rows).map(one).collect();
    table(1, &[rows])
        .replace("1080", &width.to_string())
        .replace("<w:tblPr>", &format!("<w:tblPr><w:tblpPr {at}/>"))
}

const AT_TEXT: &str = r#"w:vertAnchor="text" w:tblpX="1" w:tblpY="0""#;

/// The table of an outer cell holding `float` and then `n` words, a word cell beside it.
fn around(float: &str, trpr: &str, n: usize) -> String {
    around_text(float, trpr, &words(n))
}

fn around_text(float: &str, trpr: &str, text: &str) -> String {
    let inner = format!("{float}{}", para("", &run(text)));
    table(2, &[row(trpr, &[cell("", &inner), text_cell("", 1)])])
}

/// Each page's lines drawn of the table's blocks from 0 to `blocks`: `(block, line)`.
fn drawn(layout: &DocumentLayout, blocks: usize) -> Vec<Vec<(usize, usize)>> {
    let FlowItem::Table(t) = &layout.flow.items[0] else {
        panic!("not a table");
    };
    layout
        .pagination
        .pages
        .iter()
        .map(|p| {
            let rows = p.rows.iter();
            rows.flat_map(|r| {
                let flow = r.room.as_ref().map_or(&t.flow, |room| &room.flow);
                flow.lines(&r.row)
            })
            .filter(|l| l.block < blocks)
            .map(|l| (l.block, l.line))
            .collect()
        })
        .collect()
}

#[test]
fn a_floating_table_in_a_cell_is_laid_out_and_its_row_reaches_its_foot() {
    let layout = lay_out(&around(&floating(3, 300, AT_TEXT, ""), "", 1));
    assert!(layout.pagination.stopped.is_none(), "{:?}", layout.pagination.stopped);
    let t = measured(&layout, 0);
    assert!(t.approximated.is_empty(), "{:?}", t.approximated);
    // Its word does not fit beside it, and goes below it.
    assert_eq!(t.rows[0].height, lines(4));
    let float = t.rows[0].cells[0].entries[0].floats().unwrap();
    assert_eq!((float.offset, float.height), (Px::ZERO, lines(3)));
}

#[test]
fn a_floating_table_ends_in_a_row_of_an_exact_height_where_it_fits() {
    let down = r#"w:vertAnchor="text" w:tblpX="1" w:tblpY="1000""#;
    let exact = r#"<w:trHeight w:val="1200" w:hRule="exact"/>"#;
    let offset = |rows| {
        let layout = lay_out(&around(&floating(rows, 300, down, ""), exact, 1));
        let t = measured(&layout, 0);
        t.rows[0].cells[0].entries[0].floats().unwrap().offset
    };
    assert_eq!(offset(1), Px::twips(1200) - lines(1));
    assert_eq!(offset(9), Px::ZERO, "never above the cell's top");
}

#[test]
fn a_floating_table_splits_at_the_page_s_foot_and_the_text_goes_on_beside_its_rest() {
    // A word a line beside it, two a line below it.
    let body = around_text(&floating(9, 300, AT_TEXT, ""), "", "abc abc abc abc abc");
    let layout = lay_out(&body);
    assert!(layout.pagination.stopped.is_none(), "{:?}", layout.pagination.stopped);
    let pages = drawn(&layout, 10);
    let rows = |from: usize, to: usize| (from..to).map(|b| (b, 0)).collect::<Vec<_>>();
    assert_eq!(pages.len(), 2, "{pages:?}");
    assert_eq!(pages[0], rows(0, 7));
    assert_eq!(pages[1], [rows(7, 9), vec![(9, 0), (9, 1), (9, 2), (9, 3)]].concat());
}

/// The pages a row goes on over after its floating table was split share one layout of the
/// table: it is laid out again once per split, not once per page.
#[test]
fn a_row_s_pages_after_a_split_share_one_layout() {
    let layout = lay_out(&around(&floating(9, 300, AT_TEXT, ""), "", 60));
    let rows = layout.pagination.pages.iter().skip(1).flat_map(|p| &p.rows);
    let rooms: Vec<_> = rows.map(|r| &r.room.as_ref().unwrap().flow).collect();
    assert!(rooms.len() > 5, "{}", rooms.len());
    assert!(rooms.iter().all(|r| std::sync::Arc::ptr_eq(r, rooms[0])));
}

#[test]
fn a_floating_table_taller_than_pages_ends() {
    for (rows, trpr) in [(40, ""), (40, "<w:cantSplit/>")] {
        let layout = lay_out(&around(&floating(rows, 300, AT_TEXT, ""), trpr, 3));
        assert!(layout.pagination.stopped.is_none(), "{:?}", layout.pagination.stopped);
        let mut seen: Vec<(usize, usize)> = drawn(&layout, rows + 1).concat();
        let all = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!((seen.len(), all), (rows + 3, rows + 3), "each line once: {trpr}");
    }
    // A row of it taller than a page: split inside the row.
    let tall = floating(1, 540, AT_TEXT, &para("", &run(&words(20))));
    let layout = lay_out(&around(&tall, "", 1));
    assert!(layout.pagination.stopped.is_none(), "{:?}", layout.pagination.stopped);
    assert!(layout.pagination.pages.len() >= 3);
}

#[test]
fn a_floating_table_two_levels_deep_splits_and_ends() {
    let deep = floating(20, 300, AT_TEXT, "");
    let nested = floating(2, 800, AT_TEXT, &deep);
    let in_flow = table(1, &[row("", &[cell("", &format!("{deep}{}", para("", &run("n"))))])]);
    for inner in [nested, in_flow] {
        let layout = lay_out(&around(&inner, "", 2));
        assert!(layout.pagination.stopped.is_none(), "{:?}", layout.pagination.stopped);
        let mut seen: Vec<(usize, usize)> = drawn(&layout, 100).concat();
        let all = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), all, "each line once");
        assert!((0..20).all(|b| seen.contains(&(b, 0))), "{seen:?}");
        assert!(layout.pagination.pages.len() >= 3);
    }
}

/// The page's facts name the table's blocks in the document's order, floating or not.
#[test]
fn a_floating_table_in_a_cell_keeps_the_reading_order() {
    let blocks = |at: &str| {
        let before = para("", &run("b"));
        let inner = format!("{before}{}", floating(2, 300, at, ""));
        let body = around(&inner, "", 1);
        let body = if at.is_empty() {
            body.replace("<w:tblpPr />", "")
        } else {
            body
        };
        let layout = lay_out(&body);
        let lines = drawn(&layout, 10).concat();
        lines.into_iter().map(|(block, _)| block).collect::<Vec<_>>()
    };
    assert_eq!(blocks(AT_TEXT), vec![0, 1, 2, 3, 4]);
    assert_eq!(blocks(AT_TEXT), blocks(""));
}
