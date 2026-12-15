#[test]
fn a_call_s_clock_is_its_date_else_the_epoch() {
    use ooxml_slides_layout::fields::Clock;
    let at = |date: &str| super::clock_of(date);
    assert_eq!(
        at("2026-01-05T09:08:07Z"),
        Some(Clock {
            year: 2026,
            month: 1,
            day: 5,
            hour: 9,
            minute: 8,
            second: 7
        })
    );
    assert_eq!(at("2026-01-05T09:08:07.250+01:00").map(|c| c.second), Some(7));
    assert_eq!(at("2026-13-05T09:08:07Z"), None);
    assert_eq!(at("2026-01-05"), None);
    assert_eq!(at(""), None);
    assert_eq!(Clock::from_unix(0).year, 1970);
}
