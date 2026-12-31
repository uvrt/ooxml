//! What lies over the text of a table's cells, on made-up slides: a table at 40, 100, 400 points wide, with
//! rows of 30 points that say "Row" in 12 points, its letters some 7 points from the left and 7 to 15 down.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::template_tests::{card, edge, graphic, made, picture, shape, table, text, tint, words};
use crate::checks::tests::report;
use crate::checks::Overlap::{self, Line, Text};
use crate::checks::Problem;

const AT: [i64; 3] = [40, 100, 400];
type Told = Vec<(Overlap, Vec<(usize, usize)>)>;

/// What is told of the shapes `slide` that collide: how, and over which cells. None by the table's box.
fn told(slide: &str) -> Told {
    let problems = report(&made(slide, "", "").deck(), 0).0.problems;
    let cells = problems.into_iter().filter_map(|problem| match problem {
        Problem::OverCells(over) => Some((over.detail, over.cells)),
        Problem::Overlap { .. } => panic!("{problem:?}"),
        _ => None,
    });
    cells.collect()
}

/// `over` in front of the table of three rows.
fn on(over: &str) -> Told {
    told(&(table(AT, 3, "") + over))
}

fn rows(detail: Overlap, rows: std::ops::Range<usize>) -> Told {
    vec![(detail, rows.map(|row| (row, 0)).collect())]
}

/// One cell of a table, with `more` on its `a:tc` and `look` on its properties.
fn cell(more: &str, look: &str, said: &str) -> String {
    let said = if said.is_empty() {
        "<a:p/>".to_owned()
    } else {
        words(12, "", said)
    };
    format!("<a:tc{more}><a:txBody><a:bodyPr/><a:lstStyle/>{said}</a:txBody><a:tcPr{look}/></a:tc>")
}

/// A table at [`AT`] of two columns of 200 points and these rows, each stated `height` points tall, in a
/// frame as tall as that makes it.
fn two(height: i64, rows: &[String]) -> String {
    let rows_of: String = rows
        .iter()
        .map(|cells| format!("<a:tr h=\"{}\">{cells}</a:tr>", height * 12_700))
        .collect();
    let grid = "<a:tblGrid><a:gridCol w=\"2540000\"/><a:gridCol w=\"2540000\"/></a:tblGrid>";
    let high = height * i64::try_from(rows.len()).unwrap();
    graphic(
        [40, 100, 400, high],
        "table",
        &format!("<a:tbl><a:tblPr/>{grid}{rows_of}</a:tbl>"),
    )
}

#[test]
fn a_part_that_hides_a_cells_letters_is_told_once_with_its_cells() {
    assert_eq!(on(&card([40, 130, 400, 30])), rows(Text, 1..2), "a row");
    assert_eq!(on(&card([20, 95, 440, 100])), rows(Text, 0..3), "the whole table");
    assert_eq!(on(&card([40, 142, 400, 10])), rows(Text, 1..2), "half the letters");
    assert_eq!(on(&picture([40, 100, 30, 30])), rows(Text, 0..1));
    assert_eq!(
        on(&text([45, 104, 100, 14], 12, "Note")),
        rows(Text, 0..1),
        "letters over letters"
    );
    assert_eq!(on(&table(AT, 3, "")), rows(Text, 0..3), "a table");
    let group = format!(
        "<p:grpSp><p:nvGrpSpPr><p:cNvPr id=\"8\" name=\"g\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>{}</p:grpSp>",
        card([40, 130, 400, 30])
    );
    assert_eq!(on(&group), rows(Text, 1..2), "a member of a group");
    // of two parts over the same letters, the one behind
    let both = card([40, 130, 400, 30]) + &card([40, 130, 400, 30]);
    assert_eq!(on(&both), rows(Text, 1..2));
}

#[test]
fn a_line_or_an_outline_through_the_letters_is_told_as_a_line() {
    let line = |at| shape("line", at, &edge(), "<a:p/>");
    assert_eq!(on(&line([40, 111, 400, 0])), rows(Line, 0..1));
    assert_eq!(on(&line([55, 100, 0, 90])), rows(Line, 0..3), "down through three rows");
    assert_eq!(
        on(&shape("rect", [55, 90, 100, 60], &edge(), "<a:p/>")),
        rows(Line, 0..2)
    );
}

#[test]
fn what_leaves_the_letters_to_be_read_is_not_told() {
    let line = |at| shape("line", at, &edge(), "<a:p/>");
    for (what, slide) in [
        (
            "a frame around a row",
            shape("rect", [40, 130, 400, 30], &edge(), "<a:p/>"),
        ),
        ("a highlight", tint([40, 130, 400, 30], 30)),
        ("a line between two rows", line([40, 130, 400, 0])),
        ("a line past the text", line([200, 111, 200, 0])),
        ("an icon beside the text", picture([300, 105, 20, 20])),
        ("a text beside the text", text([200, 104, 100, 14], 12, "Note")),
        (
            "one whose box alone runs out of the table",
            text([380, 104, 100, 14], 12, "Note"),
        ),
        ("a card in the margin", card([40, 130, 400, 6])),
    ] {
        assert_eq!(on(&slide), [], "{what}");
    }
    // behind the table it is what the table lies over
    assert_eq!(told(&(card([20, 90, 440, 110]) + &table(AT, 3, ""))), []);
    let empty = two(30, &[cell("", "", "") + &cell("", "", "Last")]);
    assert_eq!(told(&(empty.clone() + &card([40, 100, 200, 30]))), [], "an empty cell");
    let note = text([60, 104, 100, 14], 12, "Note");
    assert_eq!(told(&(empty.clone() + &note)), [], "a text over an empty cell");
    assert_eq!(told(&(empty + &card([240, 100, 200, 30]))), [(Text, vec![(0, 1)])]);
}

/// Half on the table and half off it, a text is told with the table, though the cell there is empty.
#[test]
fn a_text_over_the_tables_outer_edge_is_told_with_the_table() {
    let by_table = |slide: String| {
        let problems = report(&made(&slide, "", "").deck(), 0).0.problems;
        let pairs = problems.into_iter().filter_map(|problem| match problem {
            Problem::Overlap {
                detail, shape, other, ..
            } => Some((detail, shape, other)),
            Problem::OverCells(_) => panic!("{problem:?}"),
            _ => None,
        });
        pairs.collect::<Vec<_>>()
    };
    let empty = || two(30, &[cell("", "", "") + &cell("", "", "Last")]);
    let told = [(Text, vec![1], vec![0])];
    let above = text([60, 90, 100, 14], 12, "Note");
    assert_eq!(by_table(empty() + &above), told, "over the top edge");
    let beside = text([400, 124, 100, 14], 12, "A longer note");
    assert_eq!(by_table(table(AT, 3, "") + &beside), told, "over the right edge");
    // a shape without a text there covers nothing
    assert_eq!(by_table(empty() + &card([60, 90, 100, 20])), []);
    // where it covers a cell's letters too, the cell alone is told
    let both = on(&text([20, 104, 100, 14], 12, "A longer note"));
    assert_eq!(both, rows(Text, 0..1));
}

/// Rows stated 10 points tall are drawn 21.6: the last one below the frame the file has.
#[test]
fn the_rows_count_as_tall_as_they_are_drawn() {
    let row = || cell("", "", "Row") + &cell("", "", "Row");
    let grown = two(10, &[row(), row(), row()]) + &card([40, 144, 400, 20]);
    assert_eq!(told(&grown), [(Text, vec![(2, 0), (2, 1)])]);
}

#[test]
fn a_merged_cell_is_judged_where_its_letters_are() {
    let covered = cell(" vMerge=\"1\"", "", "");
    let merged = two(
        30,
        &[
            cell(" rowSpan=\"2\"", " anchor=\"ctr\"", "Both") + &cell("", "", ""),
            covered + &cell("", "", ""),
        ],
    );
    // centred over the border of the two rows
    assert_eq!(
        told(&(merged.clone() + &card([40, 122, 200, 16]))),
        [(Text, vec![(0, 0)])]
    );
    assert_eq!(told(&(merged + &card([40, 100, 200, 16]))), [], "above its text");
    let across = two(
        30,
        &[cell(
            " gridSpan=\"2\"",
            "",
            "A text in the middle of two columns, as wide as one of them",
        ) + &cell(" hMerge=\"1\"", "", "")],
    );
    assert_eq!(told(&(across + &card([245, 100, 30, 30]))), [(Text, vec![(0, 0)])]);
}
