//! Tables laid out in another room than their column, their text broken and drawn where Word
//! does (lane fid-paint: probe `crates/ooxml-oracle/word/probes/room_table_probe.py`,
//! `word/observations/room-table-word.json`): beside a drawing or below it where they do not
//! fit, on from there to the next page, from a text column into a wider or narrower one with
//! their header row, over three columns, and with a nested table or a drawing in a cell; in
//! percent, sized from their content and fixed. Held as [`super::marks`] holds a probe's
//! marks, across too.

/// A table sized from its content, no indent stated: Word makes it one left cell margin wider.
const WIDER: &str = "below mode 15 Word makes the table 5.4 pt wider";
/// Word breaks the rest of a split row again for the page or column it goes on in.
const BROKEN_AGAIN: &str = "below mode 15 Word breaks the rest of a split row again for the next column's width, \
                            and draws it past the margin or over the next cell";

/// What the layout does not do as Word.
const KNOWN: &[(&str, &str)] = &[
    ("beside_auto-14", WIDER),
    ("beside_auto_right-14", WIDER),
    ("beside_starts_low-14", WIDER),
    ("second_auto-14", WIDER),
    ("three_auto-14", WIDER),
    ("beside_auto_split-14", BROKEN_AGAIN),
    ("beside_auto_split_right-14", BROKEN_AGAIN),
    ("columns_auto_split-14", BROKEN_AGAIN),
    ("columns_split-14", BROKEN_AGAIN),
    (
        "beside_then_column-15",
        "Word takes the paragraph that anchors the drawing to the table's page",
    ),
];

/// Each of them as the layout has it today.
const TODAY: &[&str] = &[
    "beside_auto-14: 30 marks, W25: Word 403.3 pt from the left, the layout 400.3 pt",
    "beside_auto_right-14: 30 marks, W25: Word 203.1 pt from the left, the layout 200.2 pt",
    "beside_auto_split-14: 55 marks, F99: Word p2 101.5 pt, the layout p2 181.4 pt",
    "beside_auto_split_right-14: 55 marks, F99: Word p2 101.5 pt, the layout p2 181.4 pt",
    "beside_starts_low-14: 36 marks, W07: Word 403.3 pt from the left, the layout 400.3 pt",
    "beside_then_column-15: 98 marks, F90: Word p2 0.0 pt, the layout p1 480.0 pt",
    "columns_auto_split-14: 63 marks, F99: Word p1 301.4 pt, the layout p1 201.6 pt",
    "columns_split-14: 51 marks, F99: Word p1 221.0 pt, the layout p1 141.1 pt",
    "second_auto-14: 48 marks, W13: Word 444.1 pt from the left, the layout 441.1 pt",
    "three_auto-14: 48 marks, W13: Word 152.7 pt from the left, the layout 149.8 pt",
];

#[test]
fn tables_in_another_room_are_drawn_as_word_lays_them_out() {
    let held = super::marks::hold_across("room-table-word.json", "room_table_probe", KNOWN);
    println!("{} cases, {} laid out", held.cases, held.laid);
    assert!(held.problems.is_empty(), "{:#?}", held.problems);
    assert_eq!(held.differ, TODAY, "{:#?}", held.differ);
}
