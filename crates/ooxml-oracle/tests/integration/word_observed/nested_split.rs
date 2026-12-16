//! Tables nested in a cell at the page's foot laid out where Word lays them out (lane
//! p5-w7: probe `crates/ooxml-oracle/word/probes/nested_split_probe.py`,
//! `word/observations/nested-split-word.json`): a nested table split between its rows and
//! inside a tall row of one or two cells, taller than a page, its outer row `w:cantSplit`,
//! of exact or at-least height, or a repeated header row; nested header rows,
//! `w:cantSplit`, exact and at-least rows; two levels of nesting; text before and after it
//! in its cell; little room left; margins and borders at the break; two columns. Held as
//! [`super::marks`] holds a probe's marks.

#[test]
fn nested_tables_at_the_page_foot_split_as_word_splits_them() {
    let held = super::marks::hold("nested-split-word.json", "nested_split_probe", &[]);
    assert!(held.cases >= 87, "{} cases recorded", held.cases);
    assert!(held.laid >= 29, "{} documents laid out", held.laid);
    assert!(held.problems.is_empty(), "{:#?}", held.problems);
}
