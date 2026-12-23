//! Tables laid out in another room than their column, their text broken and drawn where Word
//! does (lane fid-paint: probe `crates/ooxml-oracle/word/probes/room_table_probe.py`,
//! `word/observations/room-table-word.json`): beside a drawing, on from there into their own
//! column, from a column into a narrower one with their header row, and with a nested table
//! or a drawing in a cell. Held as [`super::marks`] holds a probe's marks, across too.

/// What the layout does not do as Word.
const KNOWN: &[(&str, &str)] = &[];

#[test]
fn tables_in_another_room_are_drawn_as_word_lays_them_out() {
    let held = super::marks::hold_across("room-table-word.json", "room_table_probe", KNOWN);
    println!("{} cases, {} laid out", held.cases, held.laid);
    assert!(held.problems.is_empty(), "{:#?}", held.problems);
}
