//! Floating tables (`w:tblpPr`) at the page's foot laid out where Word lays them out (lane
//! p5-w6: probe `crates/ooxml-oracle/word/probes/float_split_probe.py`,
//! `word/observations/float-split-word.json`): against the text, the margin and the page,
//! by `tblpY` and by `tblpYSpec`, taller than the room left, than the page, with a header
//! row and `w:cantSplit`, after a table in the flow that splits, after another floating
//! table that splits, and narrow with text beside it. Held as [`super::marks`] holds a
//! probe's marks.

#[test]
fn floating_tables_at_the_page_foot_go_where_word_puts_them() {
    let held = super::marks::hold("float-split-word.json", "float_split_probe", &[]);
    assert!(held.cases >= 78, "{} cases recorded", held.cases);
    assert!(held.laid >= 38, "{} documents laid out", held.laid);
    assert!(held.problems.is_empty(), "{:#?}", held.problems);
}
