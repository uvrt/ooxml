//! Tests of [`super::rows`]: which row an icon nobody tied belongs to, by heights in points.

use super::{rows, EMU_PER_POINT};

/// The rows of icons 12 pt high whose middles are at `middles`, in rows `drawn` and `stated` so high.
fn of(middles: &[f64], drawn: &[f64], stated: &[f64], header: bool) -> Vec<Option<usize>> {
    let edges = |heights: &[f64]| -> Vec<(f64, f64)> {
        let mut top = 0.0;
        let row = |height: &f64| {
            top += height * EMU_PER_POINT;
            (top - height * EMU_PER_POINT, top)
        };
        heights.iter().map(row).collect()
    };
    let icon = |middle: &f64| ((middle - 6.0) * EMU_PER_POINT, (middle + 6.0) * EMU_PER_POINT);
    let icons: Vec<(f64, f64)> = middles.iter().map(icon).collect();
    rows(&icons, &edges(drawn), &edges(stated), header)
}

#[test]
fn an_icon_is_in_the_row_the_others_the_file_or_their_number_say() {
    let equal = [20.0; 5];
    // as the others stand right, the third is in the row it stands in; not where that has an icon
    assert_eq!(
        of(&[30.0, 50.0, 73.0], &equal, &equal, true),
        [Some(1), Some(2), Some(3)]
    );
    assert_eq!(of(&[30.0, 50.0, 57.0], &equal, &equal, true), [Some(1), None, None]);
    // the first row grew by 30 since: they stand by the rows as the file has them
    let grown = [20.0, 50.0, 20.0, 20.0, 20.0];
    assert_eq!(
        of(&[30.0, 50.0, 90.0], &grown, &equal, true),
        [Some(1), Some(2), Some(4)]
    );
    // the file has them as drawn: one icon a row, the header without one, or each with one
    assert_eq!(
        of(&[30.0, 50.0, 70.0, 90.0], &grown, &grown, true),
        [1, 2, 3, 4].map(Some)
    );
    assert_eq!(
        of(&[10.0, 30.0, 50.0, 70.0, 90.0], &grown, &grown, false),
        [0, 1, 2, 3, 4].map(Some)
    );
    // else it would be a guess
    assert_eq!(of(&[30.0, 50.0, 90.0], &grown, &grown, true), [None; 3]);
    assert_eq!(of(&[30.0, 50.0, 70.0, 90.0], &grown, &grown, false), [None; 4]);
}

#[test]
fn icons_at_the_top_of_their_rows_and_arrows_between_them_are_meant() {
    // 4 pt below the top of each row, as high as the first line of its text
    let unlike = [20.0, 20.0, 50.0, 20.0, 20.0];
    let top = [30.0, 50.0, 100.0, 120.0];
    assert_eq!(of(&top, &unlike, &unlike, true), [Some(1), None, Some(3), Some(4)]);
    let tall = [20.0, 30.0, 50.0, 40.0, 35.0];
    assert_eq!(of(&[30.0, 60.0, 110.0, 150.0], &tall, &tall, true), [None; 4]);
    // an arrow on each border between two rows
    assert_eq!(of(&[40.0, 60.0, 80.0], &[20.0; 5], &[20.0; 5], true), [None; 3]);
}
