use super::*;

fn serial(text: &str) -> f64 {
    moment(text, "mdy")
        .ok()
        .and_then(|m| m.serial(false))
        .unwrap_or(f64::NAN)
}

#[test]
fn excel_serials_and_rounding() {
    // excel/observations/set-cells-excel.json: what Excel stored for each typed text
    assert_eq!(serial("2026-01-05"), 46027.0);
    assert_eq!(serial("1/5/2026"), 46027.0);
    assert_eq!(serial("2026-01-05 14:30").to_string(), "46027.604166666664");
    assert_eq!(serial("2026-01-05 14:30:15").to_string(), "46027.60434027778");
    assert_eq!(serial("14:30"), 0.604_166_666_666_666_6);
    assert_eq!(serial("14:30:15.1234"), serial("14:30:15.12345"));
    assert_eq!(serial("14:30:15.1234"), 0.604_341_701_388_888_9);
    assert_eq!(serial("0:00:00.0005"), 1.157_407_407_407_407_4e-8);
    assert_eq!(serial("0:00:00.0004"), 0.0);
    assert!(moment("23:59:59.9996", "mdy").is_err());
    assert_eq!(moment("2026-01-05 23:59:59.9996", "mdy"), moment("2026-01-06", "mdy"));
}

#[test]
fn forms_and_refusals() {
    assert_eq!(moment("20/10/2026", "dmy"), moment("2026-10-20", "mdy"));
    assert_eq!(
        moment("2026-10-20T14:30:15.250", "mdy").map(Moment::iso).as_deref(),
        Ok("2026-10-20T14:30:15.250000")
    );
    assert!(moment("5/1/26", "mdy").unwrap_err().starts_with("ambiguous"));
    assert_eq!(moment("2026-02-30", "mdy").unwrap_err(), NO_DAY);
    assert_eq!(moment("2026-01-05 24:00", "mdy").unwrap_err(), NO_CLOCK);
    assert!(moment("5/1/2026", "").unwrap_err().starts_with("a date as"));
    assert!(before_first(moment("1899-12-31", "mdy").unwrap(), false).is_some());
    assert_eq!(moment("2026-01-05 00:00", "mdy").map(Moment::kind), Ok("date"));
    assert_eq!(moment("09:05:01", "mdy").map(|m| m.builtin()), Ok(TIME_SECONDS));
}

#[test]
fn format_problems() {
    assert_eq!(
        format_problem(" ", "date").as_deref(),
        Some("a format is a number format code, as yyyy-mm-dd")
    );
    assert!(format_problem("0.00", "date").is_some());
    assert!(format_problem("hh:mm", "datetime").is_none());
    assert!(format_problem("yyyy-mm-dd", "time").is_some());
}
