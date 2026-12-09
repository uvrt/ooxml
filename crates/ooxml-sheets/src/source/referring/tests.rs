use super::*;

fn area(text: &str) -> Area {
    Area::parse(text).unwrap()
}

#[test]
fn a_reference_by_address_is_told_from_names_and_tables() {
    assert!(by_address("SUM(B2:B4)"));
    assert!(by_address("Orders!D5*2"));
    assert!(!by_address("SUBTOTAL(109,Orders[Total])"));
    assert!(!by_address("Rates*2"));
}

#[test]
fn a_reference_reaches_the_area_on_its_sheet_only() {
    let totals = area("A5:D5");
    assert!(reaches("D5*2", true, "Orders", totals, (0, 0)));
    assert!(!reaches("D5*2", false, "Orders", totals, (0, 0)));
    assert!(reaches("orders!D5*2", false, "Orders", totals, (0, 0)));
    assert!(!reaches("Other!D5*2", true, "Orders", totals, (0, 0)));
    assert!(
        !reaches("SUM(D:D)", true, "Orders", totals, (0, 0)),
        "a whole column follows"
    );
    assert!(reaches("SUM(4:6)", true, "Orders", totals, (0, 0)), "whole rows do not");
    assert!(!reaches("D4", true, "Orders", totals, (0, 0)));
    assert!(
        reaches("D4", true, "Orders", totals, (1, 0)),
        "a shared formula's group reaches on"
    );
    assert!(!reaches("$D$4", true, "Orders", totals, (1, 0)));
    assert!(
        reaches("A2#", true, "Orders", totals, (0, 0)),
        "a spill runs to the sheet's end"
    );
}
