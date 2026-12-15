//! Table rows at the page's foot laid out where Word lays them out (lane p5-w5: probe
//! `crates/ooxml-oracle/word/probes/row_split_probe.py`, `word/observations/row-split-word.json`):
//! a tall first, middle, last or header row split at the foot, `w:cantSplit`, `w:trHeight`
//! exact and at least, keeps and widow control in cells, a merge down, a section of two
//! columns, cell margins at the break, page and column breaks in a cell, and the spacing
//! the first line of a split row's part on the next page keeps, and a nested table split
//! between its rows and inside a tall row (lane p5-w7). Held as [`super::marks`] holds a
//! probe's marks.

#[test]
fn rows_at_the_page_foot_split_as_word_splits_them() {
    let held = super::marks::hold("row-split-word.json", "row_split_probe", &[]);
    assert!(held.cases >= 130, "{} cases recorded", held.cases);
    assert!(held.laid >= 45, "{} documents laid out", held.laid);
    assert!(held.problems.is_empty(), "{:#?}", held.problems);
}
