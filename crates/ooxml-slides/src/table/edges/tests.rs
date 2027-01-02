//! What an edge shows after a line is asked for, after a change of the table's structure, and what
//! is hidden: read back as PowerPoint would draw it ([`OwnLines::told`]).
#![allow(clippy::unwrap_used)]

use super::super::format::{format_cells, Border};
use super::super::structure::{delete_column, delete_row, insert_column, insert_row, merge, split};
use super::*;
use ooxml_colour::spec::parse as colour;
use ooxml_drawingml::shape_props::{Outline, OutlineColour};
use ooxml_xml::owned::Owned;
use ooxml_xml::parse;
use std::collections::BTreeMap;

const A: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#;
const RED: &str = "C00000";
const BLUE: &str = "0000C0";

/// A table of `rows` x 3 with no lines, `merges` made in it.
fn table(rows: usize, merges: &[Region]) -> Owned {
    let row = format!("<a:tr>{}</a:tr>", "<a:tc><a:txBody><a:p/></a:txBody></a:tc>".repeat(3));
    let grid = r#"<a:gridCol w="10"/>"#.repeat(3);
    let xml = format!("<a:tbl {A}><a:tblGrid>{grid}</a:tblGrid>{}</a:tbl>", row.repeat(rows));
    let mut table = Owned::open(parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap().root());
    for area in merges {
        merge(&mut table, "t", *area).unwrap();
    }
    table
}

fn area(top: usize, left: usize, bottom: usize, right: usize) -> Region {
    Region {
        top,
        left,
        bottom,
        right,
    }
}

fn border(side: Side, hex: &str) -> Border {
    let solid = |given: &str| Some(OutlineColour::Solid(colour(given, &["tx1"]).unwrap()));
    Border {
        side,
        line: Some(Outline {
            colour: solid(hex),
            width: Some(12_700),
            ..Outline::default()
        }),
        bare: solid("tx1"),
    }
}

/// Each segment that shows a line, with its colour.
fn seen(table: &Owned) -> BTreeMap<(bool, usize, usize), String> {
    let closed = table.clone().close();
    let own = OwnLines::of(&closed);
    let shows = |s: Segment| {
        let line = own.told(s).filter(|line| draws(line))?;
        let ink = line_fill(line)?.child_elements().next()?;
        Some(((s.axis == Axis::Rows, s.line, s.at), attr(ink, "val")?.to_owned()))
    };
    own.lines().segments().filter_map(shows).collect()
}

fn key(s: &Segment) -> (bool, usize, usize) {
    (s.axis == Axis::Rows, s.line, s.at)
}

/// Merges of every kind and place in a grid of three by three, after some that touch.
fn arrangements() -> Vec<Vec<Region>> {
    let mut out = vec![
        vec![],
        vec![area(0, 0, 1, 0), area(0, 1, 0, 2)],
        vec![area(0, 0, 0, 1), area(1, 0, 2, 1)],
        vec![area(0, 0, 0, 2), area(1, 1, 1, 2)],
    ];
    for top in 0..3 {
        for left in 0..3 {
            for bottom in top..3 {
                for right in left..3 {
                    out.push(vec![area(top, left, bottom, right)]);
                }
            }
        }
    }
    out
}

#[test]
fn a_line_asked_for_is_seen_along_the_whole_edge_whichever_cell_is_named() {
    for merges in arrangements() {
        for (row, column) in (0..9).map(|i| (i / 3, i % 3)) {
            for side in Side::ALL {
                let mut t = table(3, &merges);
                format_cells(&mut t, &[(row, column)], None, &[border(side, RED)]);
                let lines = Lines::of(&t.clone().close());
                let edge = lines.edge(lines.region((row, column)), side);
                let wanted: BTreeMap<_, _> = edge.iter().map(|s| (key(s), RED.to_owned())).collect();
                assert_eq!(seen(&t), wanted, "{merges:?} {row},{column} {side:?}");
                // as PowerPoint writes one: nothing on a cell that a merge covers
                let closed = t.close();
                let own = OwnLines::of(&closed);
                let covered = |at: &(usize, usize)| (lines.region(*at).top, lines.region(*at).left) != *at;
                let mut stated = (0..9)
                    .map(|i| (i / 3, i % 3))
                    .filter(covered)
                    .flat_map(|at| Side::ALL.map(|s| (at, s)));
                assert!(
                    stated.all(|place| own.at(place).is_none()),
                    "{merges:?} {row},{column} {side:?}"
                );
            }
        }
    }
}

#[test]
fn a_line_taken_off_leaves_no_cell_stating_it_and_every_other_edge_as_it_was() {
    let every = || (0..9).map(|i| (i / 3, i % 3));
    for merges in arrangements() {
        // a line on every side of every cell, covered ones too, as another program may write it
        let mut full = table(3, &merges);
        for at in every() {
            for side in Side::ALL {
                stating(&mut full, at, side, RED);
            }
        }
        let lines = Lines::of(&full.clone().close());
        for at in every() {
            for side in Side::ALL {
                let mut t = full.clone();
                let off = Border {
                    side,
                    line: None,
                    bare: None,
                };
                format_cells(&mut t, &[at], None, &[off]);
                let edge: Vec<_> = lines.edge(lines.region(at), side).iter().map(key).collect();
                let mut wanted = seen(&full);
                wanted.retain(|segment, _| !edge.contains(segment));
                assert_eq!(seen(&t), wanted, "{merges:?} {at:?} {side:?}");
                let missed = hidden_lines(&t.close());
                let there = |h: &HiddenLine| lines.region(h.cell) == lines.region(at) && h.side == side;
                assert!(!missed.iter().any(there), "{merges:?} {at:?} {side:?}");
            }
        }
    }
}

#[test]
fn a_line_below_a_row_passes_by_the_cell_merged_on_into_the_next() {
    // rows 1 and 2 of the first column are one cell
    let mut t = table(4, &[area(1, 0, 2, 0)]);
    let rule = [border(Side::Bottom, RED)];
    format_cells(&mut t, &[(1, 0), (1, 1), (1, 2)], None, &rule);
    let at = |line, at| ((true, line, at), RED.to_owned());
    assert_eq!(seen(&t), BTreeMap::from([at(2, 1), at(2, 2)]));
}

#[test]
fn a_width_alone_takes_the_edges_colour_else_the_text_s() {
    let widen = |t: &mut Owned| {
        let mut wide = border(Side::Bottom, RED);
        wide.line.as_mut().unwrap().colour = None;
        format_cells(t, &[(0, 0)], None, &[wide]);
    };
    let ink = |t: &Owned| seen(t).into_values().collect::<Vec<_>>();
    let mut t = table(2, &[]);
    widen(&mut t);
    assert_eq!(ink(&t), ["tx1"]);
    let mut t = table(2, &[]);
    format_cells(&mut t, &[(0, 0)], None, &[border(Side::Bottom, BLUE)]);
    widen(&mut t);
    assert_eq!(ink(&t), [BLUE]);
    // a line taken away has no colour left to take
    let mut none = border(Side::Bottom, RED);
    none.line.as_mut().unwrap().colour = Some(OutlineColour::Hidden);
    format_cells(&mut t, &[(0, 0)], None, &[none]);
    assert!(ink(&t).is_empty());
    widen(&mut t);
    assert_eq!(ink(&t), ["tx1"]);
}

/// A header with a red line below, two body rows with a blue one below the second, and a third.
fn ruled(columns: bool) -> Owned {
    let mut t = table(if columns { 3 } else { 4 }, &[]);
    let line = |main: usize| {
        (0..3)
            .map(move |k| if columns { (k, main) } else { (main, k) })
            .collect::<Vec<_>>()
    };
    let side = if columns { Side::Right } else { Side::Bottom };
    format_cells(&mut t, &line(0), None, &[border(side, RED)]);
    format_cells(&mut t, &line(if columns { 1 } else { 2 }), None, &[border(side, BLUE)]);
    t
}

/// The lines seen between rows (columns), each once, and that both cells state them alike.
fn rules(t: &Owned, columns: bool) -> Vec<(usize, String)> {
    let mut out: Vec<(usize, String)> = Vec::new();
    for ((rows, line, _), ink) in seen(t) {
        assert_eq!(rows, !columns);
        if out.last() != Some(&(line, ink.clone())) {
            out.push((line, ink));
        }
    }
    let closed = t.clone().close();
    let own = OwnLines::of(&closed);
    for segment in own.lines().segments() {
        let stated: Vec<bool> = own
            .lines()
            .stated_by(segment)
            .into_iter()
            .map(|p| own.at(p).is_some())
            .collect();
        assert!(stated.windows(2).all(|w| w.first() == w.last()), "{segment:?}");
    }
    out
}

fn said(rules: &[(usize, &str)]) -> Vec<(usize, String)> {
    rules.iter().map(|(line, ink)| (*line, (*ink).to_owned())).collect()
}

#[test]
fn a_row_put_in_leaves_the_line_above_it_and_brings_its_own_below() {
    for (index, like, wanted) in [
        (1, 3, &[(1, RED), (4, BLUE)][..]),
        (1, 2, &[(1, RED), (2, BLUE), (4, BLUE)]),
        (1, 0, &[(1, RED), (2, RED), (4, BLUE)]),
        (3, 1, &[(1, RED), (3, BLUE)]),
        (4, 1, &[(1, RED), (3, BLUE)]),
        (0, 1, &[(2, RED), (4, BLUE)]),
    ] {
        let mut t = ruled(false);
        insert_row(&mut t, "t", Some(index), Some(like)).unwrap();
        assert_eq!(rules(&t, false), said(wanted), "{index} like {like}");
    }
    let mut t = ruled(true);
    insert_column(&mut t, "t", Some(1), Some(2)).unwrap();
    assert_eq!(rules(&t, true), said(&[(1, RED), (3, BLUE)]));
}

#[test]
fn a_row_taken_out_leaves_one_line_where_it_was() {
    for (gone, wanted) in [
        (0, &[(0, RED), (2, BLUE)][..]),
        (1, &[(1, RED), (2, BLUE)]),
        (2, &[(1, RED), (2, BLUE)]),
        (3, &[(1, RED), (3, BLUE)]),
    ] {
        let mut t = ruled(false);
        delete_row(&mut t, "t", gone).unwrap();
        assert_eq!(rules(&t, false), said(wanted), "without {gone}");
    }
    let mut t = ruled(true);
    delete_column(&mut t, "t", 1).unwrap();
    assert_eq!(rules(&t, true), said(&[(1, RED)]));
}

#[test]
fn a_merge_and_its_split_keep_the_lines_around_them() {
    for made in arrangements().into_iter().skip(4).flatten() {
        // every edge of the area and one line inside it
        let mut t = table(3, &[]);
        let cells: Vec<_> = (0..9)
            .map(|i| (i / 3, i % 3))
            .filter(|(r, c)| made.contains(*r, *c))
            .collect();
        let around = Side::ALL.map(|side| border(side, RED));
        merge(&mut t, "t", made).unwrap();
        format_cells(&mut t, &cells, None, &around);
        let framed = seen(&t);
        split(&mut t, "t", made.top, made.left).unwrap();
        assert_eq!(seen(&t), framed, "split {made:?}");
        merge(&mut t, "t", made).unwrap();
        assert_eq!(seen(&t), framed, "merged again {made:?}");
    }
    // the line below the second row, once the first two of a column are merged
    let mut t = table(3, &[]);
    format_cells(&mut t, &[(1, 0)], None, &[border(Side::Bottom, BLUE)]);
    format_cells(&mut t, &[(0, 0)], None, &[border(Side::Bottom, RED)]);
    merge(&mut t, "t", area(0, 0, 1, 0)).unwrap();
    assert_eq!(seen(&t), BTreeMap::from([((true, 2, 0), BLUE.to_owned())]));
}

#[test]
fn a_row_under_a_merged_header_has_no_line_the_merge_hid() {
    // the header's first two cells are one, with a line to its right
    let mut t = table(2, &[area(0, 0, 0, 1)]);
    format_cells(&mut t, &[(0, 0)], None, &[border(Side::Right, RED)]);
    insert_row(&mut t, "t", Some(1), Some(0)).unwrap();
    let at = |row| ((false, 2, row), RED.to_owned());
    assert_eq!(seen(&t), BTreeMap::from([at(0), at(1)]));
}

/// `t` with `side` of the cell `at` stating a line of `hex`, on that cell alone.
fn stating(t: &mut Owned, at: (usize, usize), side: Side, hex: &str) {
    let xml = format!(r#"<a:lnB {A} w="12700"><a:solidFill><a:srgbClr val="{hex}"/></a:solidFill></a:lnB>"#);
    let line = parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
    super::super::format::put_line(t, (at, side), Some(line.root()));
}

#[test]
fn a_line_is_hidden_only_where_it_is_missed() {
    let group = [area(0, 0, 1, 0)];
    let hidden = |said: &[((usize, usize), Side, &str)]| {
        let mut t = table(3, &group);
        for (at, side, hex) in said {
            stating(&mut t, *at, *side, hex);
        }
        let found = hidden_lines(&t.close());
        found.into_iter().map(|h| (h.cell, h.side)).collect::<Vec<_>>()
    };
    let (first, covered, below) = ((0, 0), (1, 0), (2, 0));
    let told = vec![(covered, Side::Bottom)];
    assert_eq!(hidden(&[(covered, Side::Bottom, RED)]), told);
    assert_eq!(
        hidden(&[(covered, Side::Bottom, RED), (first, Side::Bottom, BLUE)]),
        told
    );
    // the edge has the line anyway, or it lies inside the merge
    assert!(hidden(&[(covered, Side::Bottom, RED), (first, Side::Bottom, RED)]).is_empty());
    assert!(hidden(&[(covered, Side::Top, RED)]).is_empty());
    // the covered cell's left side is the table's edge: its first cell speaks for it
    assert_eq!(hidden(&[(covered, Side::Left, RED)]), [(covered, Side::Left)]);
    // stated by the cell behind the edge alone
    assert_eq!(hidden(&[(below, Side::Top, RED)]), [(below, Side::Top)]);
    assert!(hidden(&[(below, Side::Top, RED), (first, Side::Bottom, RED)]).is_empty());
    // stated on both sides of the edge, it is one line
    assert_eq!(
        hidden(&[(covered, Side::Bottom, RED), (below, Side::Top, RED)]),
        [(covered, Side::Bottom)]
    );
    // the cell before the edge says otherwise: its line, or its none, is what was asked for
    assert!(hidden(&[(below, Side::Top, RED), (first, Side::Bottom, BLUE)]).is_empty());
    // past the first column of a merged cell the cells behind it are asked
    let mut wide = table(2, &[area(0, 0, 0, 1)]);
    stating(&mut wide, (0, 1), Side::Bottom, RED);
    stating(&mut wide, (1, 1), Side::Top, RED);
    assert!(hidden_lines(&wide.close()).is_empty());
}
