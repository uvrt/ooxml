//! Floating tables nested in a table's cell laid out where Word lays them out (lane fid-pr4:
//! probe `crates/ooxml-oracle/word/probes/nested_float_probe.py`,
//! `word/observations/nested-float-word.json`): positioned against the text, the margin and
//! the page, across and down; the cell's text beside and below them; the outer row's height,
//! exact, at least, merged down and aligned; two in a cell, one beside a drawing, two
//! levels; and split at the page's foot, the text after them with their rest. Held as
//! [`super::marks`] holds a probe's marks, across too.

/// What the layout does not do as Word, each said as an approximation of its table.
const KNOWN: &[(&str, &str)] = &[
    ("foot_margin_beside", "against the margin, touching the text before it"),
    ("with_drawing-14", "below mode 15, a drawing in the same cell"),
    ("with_drawing-none", "below mode 15, a drawing in the same cell"),
    ("two_same_place", "Word moves the second beside the first"),
    (
        "foot_merge",
        "a table in a cell merged down is not split at a page's foot",
    ),
];

#[test]
fn floating_tables_nested_in_a_cell_go_where_word_puts_them() {
    let held = super::marks::hold_across("nested-float-word.json", "nested_float_probe", KNOWN);
    println!("{} cases, {} laid out", held.cases, held.laid);
    assert!(held.problems.is_empty(), "{:#?}", held.problems);
}
