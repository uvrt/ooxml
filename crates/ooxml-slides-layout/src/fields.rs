//! Owns: a text field (`a:fld`) evaluated for the slide it is drawn on, as PowerPoint draws
//! it and pptx2svg 0.3.10 evaluates it (`resolve/fields.py`, measured by its
//! `tools/make_field_probe.py`): a slide number is the slide's position plus
//! `p:presentation@firstSlideNum` less one, wherever the field sits; `datetime`,
//! `datetime1`..`datetime13` and `datetimeFigureOut` are the clock formatted by the field's
//! language ([`DATE_FORMATS`]; a language without a table falls back to the caller's, else
//! en-US); any other field keeps its cached text.
//!
//! Must not: read the machine's clock or locale (the caller states both).

/// The date formats `datetime1`..`datetime13` draw in, by language, as PowerPoint drew them.
pub const DATE_FORMATS: [(&str, [&str; 13]); 5] = [
    (
        "en-US",
        [
            "M/d/yy",
            "EEEE, MMMM d, yyyy",
            "d MMMM yyyy",
            "MMMM d, yyyy",
            "d-MMM-yy",
            "MMMM yy",
            "MMM-yy",
            "M/d/yy h:mm a",
            "M/d/yy h:mm:ss a",
            "H:mm",
            "H:mm:ss",
            "h:mm a",
            "h:mm:ss a",
        ],
    ),
    (
        "en-GB",
        [
            "dd/MM/yyyy",
            "EEEE, d MMMM yyyy",
            "d MMMM, yyyy",
            "d MMMM yyyy",
            "d-MMM-yy",
            "MMMM yy",
            "MMM-yy",
            "dd/MM/yyyy HH:mm",
            "dd/MM/yyyy HH:mm:ss",
            "HH:mm",
            "HH:mm:ss",
            "h:mm a",
            "h:mm:ss a",
        ],
    ),
    (
        "nl-NL",
        [
            "dd-MM-yyyy",
            "EEEE d MMMM yyyy",
            "dd/MM/yy",
            "d MMMM yyyy",
            "d-MMM-yy",
            "MMMM \u{2019}yy",
            "MMM-yy",
            "dd-MM-yyyy HH:mm",
            "dd-MM-yyyy HH:mm:ss",
            "HH:mm",
            "HH:mm:ss",
            "h:mm a",
            "h:mm:ss a",
        ],
    ),
    (
        "de-DE",
        [
            "dd.MM.yy",
            "EEEE, d. MMMM yyyy",
            "dd/MM/yyyy",
            "d. MMMM yyyy",
            "yy-MM-dd",
            "MMMM yy",
            "MMM-yy",
            "dd.MM.yy HH:mm",
            "dd.MM.yy HH:mm:ss",
            "HH:mm",
            "HH:mm:ss",
            "h:mm a",
            "h:mm:ss a",
        ],
    ),
    (
        "fr-FR",
        [
            "dd/MM/yyyy",
            "EEEE d MMMM yyyy",
            "dd.MM.yy",
            "d MMMM yyyy",
            "d-MMM-yy",
            "MMMM yy",
            "MMM-yy",
            "dd/MM/yyyy HH:mm",
            "dd/MM/yyyy HH:mm:ss",
            "HH:mm",
            "HH:mm:ss",
            "h:mm a",
            "h:mm:ss a",
        ],
    ),
];

/// Month names, short month names, weekday names (Monday first) and the AM/PM markers.
type Names = (
    &'static [&'static str; 12],
    &'static [&'static str; 12],
    &'static [&'static str; 7],
    [&'static str; 2],
);

const NL: Names = (
    &[
        "januari",
        "februari",
        "maart",
        "april",
        "mei",
        "juni",
        "juli",
        "augustus",
        "september",
        "oktober",
        "november",
        "december",
    ],
    &[
        "jan", "feb", "mrt", "apr", "mei", "jun", "jul", "aug", "sep", "okt", "nov", "dec",
    ],
    &[
        "maandag",
        "dinsdag",
        "woensdag",
        "donderdag",
        "vrijdag",
        "zaterdag",
        "zondag",
    ],
    ["AM", "PM"],
);

const DE: Names = (
    &[
        "Januar",
        "Februar",
        "M\u{e4}rz",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ],
    &[
        "Jan", "Feb", "M\u{e4}r", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
    ],
    &[
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
        "Sonntag",
    ],
    ["AM", "PM"],
);

const FR: Names = (
    &[
        "janvier",
        "f\u{e9}vrier",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "ao\u{fb}t",
        "septembre",
        "octobre",
        "novembre",
        "d\u{e9}cembre",
    ],
    &[
        "janv.",
        "f\u{e9}vr.",
        "mars",
        "avr.",
        "mai",
        "juin",
        "juil.",
        "ao\u{fb}t",
        "sept.",
        "oct.",
        "nov.",
        "d\u{e9}c.",
    ],
    &["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"],
    ["AM", "PM"],
);

const EN: Names = (
    &[
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ],
    &[
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ],
    &[
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ],
    ["AM", "PM"],
);

fn names(language: &str) -> Names {
    match language.split('-').next().unwrap_or("en") {
        "nl" => NL,
        "de" => DE,
        "fr" => FR,
        _ if language == "en-GB" => (EN.0, EN.1, EN.2, ["am", "pm"]),
        _ => EN,
    }
}

/// The language a field states no known table for falls back to.
pub const DEFAULT_LANGUAGE: &str = "en-US";

/// A moment on the caller's clock (the proleptic Gregorian calendar, no time zone).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    /// The year.
    pub year: i64,
    /// 1..=12.
    pub month: u32,
    /// 1..=31.
    pub day: u32,
    /// 0..=23.
    pub hour: u32,
    /// 0..=59.
    pub minute: u32,
    /// 0..=59.
    pub second: u32,
}

impl Clock {
    /// The time `seconds` after 1970-01-01 00:00 UTC (Howard Hinnant's civil algorithm).
    #[must_use]
    pub fn from_unix(seconds: i64) -> Clock {
        let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        let part = |v: i64| u32::try_from(v).unwrap_or(0);
        Clock {
            year,
            month: part(month),
            day: part(day),
            hour: part(rest / 3600),
            minute: part(rest % 3600 / 60),
            second: part(rest % 60),
        }
    }

    /// The weekday, Monday 0.
    pub fn weekday(&self) -> usize {
        // days since 1970-01-01 (a Thursday), by Howard Hinnant's civil algorithm
        let y = if self.month <= 2 { self.year - 1 } else { self.year };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        usize::try_from((days + 3).rem_euclid(7)).unwrap_or(0)
    }
}

/// `1..=13` for a date field's type, `None` for any other.
pub fn date_format_index(field_type: &str) -> Option<usize> {
    let kind = field_type.to_lowercase();
    if kind == "datetime" || kind == "datetimefigureout" {
        return Some(1);
    }
    let number = kind.strip_prefix("datetime")?;
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    number.parse::<usize>().ok().filter(|n| (1..=13).contains(n))
}

/// The table key for `lang`, matched without regard to case (`_` read as `-`).
pub fn table_language(lang: Option<&str>) -> Option<&'static str> {
    let wanted = lang.filter(|l| !l.is_empty())?.replace('_', "-").to_lowercase();
    DATE_FORMATS
        .iter()
        .map(|(key, _)| *key)
        .find(|key| key.to_lowercase() == wanted)
}

/// What a field is evaluated against.
#[derive(Debug, Clone, Copy)]
pub struct FieldContext<'a> {
    /// The slide's number as shown (its position plus `firstSlideNum` less one); `None` on
    /// a template view, where a slide-number field shows its own text (`‹#›`).
    pub slide_number: Option<i64>,
    /// The clock.
    pub now: Clock,
    /// The caller's language (a field with none, or none measured, is drawn in its table
    /// where it has one, else en-US's).
    pub language: Option<&'a str>,
}

/// The text PowerPoint draws for a run of field type `field_type` whose cached text is
/// `cached`, in language `lang`.
pub fn evaluate(field_type: Option<&str>, cached: &str, lang: Option<&str>, at: &FieldContext<'_>) -> String {
    let Some(field_type) = field_type.filter(|f| !f.is_empty()) else {
        return cached.to_owned();
    };
    if field_type.eq_ignore_ascii_case("slidenum") {
        return at.slide_number.map_or_else(|| cached.to_owned(), |n| n.to_string());
    }
    let Some(index) = date_format_index(field_type) else {
        return cached.to_owned();
    };
    let language = table_language(lang)
        .or_else(|| table_language(at.language))
        .unwrap_or(DEFAULT_LANGUAGE);
    let pattern = DATE_FORMATS
        .iter()
        .find(|(key, _)| *key == language)
        .and_then(|(_, formats)| formats.get(index - 1))
        .copied()
        .unwrap_or("M/d/yy");
    format_date(&at.now, pattern, language)
}

fn padded(value: impl std::fmt::Display, width: usize) -> String {
    format!("{value:0width$}")
}

/// `moment` in `pattern` (`d dd M MM MMM MMMM yy yyyy EEEE H HH h mm ss a`, as Unicode's date
/// patterns; any other character is literal).
pub fn format_date(moment: &Clock, pattern: &str, language: &str) -> String {
    let (months, short_months, weekdays, markers) = names(language);
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut index = 0;
    while let Some(&letter) = chars.get(index) {
        let mut end = index;
        while chars.get(end) == Some(&letter) {
            end += 1;
        }
        let count = end - index;
        index = end;
        let month = usize::try_from(moment.month).unwrap_or(1).saturating_sub(1);
        match letter {
            'd' => out.push_str(&padded(moment.day, count)),
            'M' if count >= 4 => out.push_str(months.get(month).copied().unwrap_or("")),
            'M' if count == 3 => out.push_str(short_months.get(month).copied().unwrap_or("")),
            'M' => out.push_str(&padded(moment.month, count)),
            'y' if count == 2 => out.push_str(&padded(moment.year.rem_euclid(100), 2)),
            'y' => out.push_str(&padded(moment.year, 4)),
            'E' => out.push_str(weekdays.get(moment.weekday()).copied().unwrap_or("")),
            'H' => out.push_str(&padded(moment.hour, count)),
            'h' => out.push_str(&padded(
                if moment.hour.rem_euclid(12) == 0 {
                    12
                } else {
                    moment.hour.rem_euclid(12)
                },
                count,
            )),
            'm' => out.push_str(&padded(moment.minute, 2)),
            's' => out.push_str(&padded(moment.second, 2)),
            'a' => out.push_str(markers.get(usize::from(moment.hour >= 12)).copied().unwrap_or("")),
            other => out.extend(std::iter::repeat_n(other, count)),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unix_time_is_the_civil_time_it_names() {
        // 2026-01-31 09:00:00 UTC, a Saturday; and the day before 1970
        let clock = Clock::from_unix(1_769_850_000);
        assert_eq!(
            (
                clock.year,
                clock.month,
                clock.day,
                clock.hour,
                clock.minute,
                clock.second
            ),
            (2026, 1, 31, 9, 0, 0)
        );
        assert_eq!(clock.weekday(), 5);
        let before = Clock::from_unix(-1);
        assert_eq!((before.year, before.month, before.day, before.hour), (1969, 12, 31, 23));
    }

    const CLOCK: Clock = Clock {
        year: 2026,
        month: 1,
        day: 31,
        hour: 9,
        minute: 0,
        second: 0,
    };

    fn at(language: Option<&str>) -> FieldContext<'_> {
        FieldContext {
            slide_number: Some(7),
            now: CLOCK,
            language,
        }
    }

    #[test]
    fn slide_numbers_dates_and_others() {
        assert_eq!(evaluate(Some("slidenum"), "\u{2039}#\u{203a}", None, &at(None)), "7");
        let template = FieldContext {
            slide_number: None,
            ..at(None)
        };
        assert_eq!(
            evaluate(Some("slidenum"), "\u{2039}#\u{203a}", None, &template),
            "\u{2039}#\u{203a}"
        );
        assert_eq!(evaluate(Some("datetime1"), "x", Some("en-US"), &at(None)), "1/31/26");
        assert_eq!(
            evaluate(Some("datetime2"), "x", Some("en-US"), &at(None)),
            "Saturday, January 31, 2026"
        );
        assert_eq!(evaluate(Some("datetime12"), "x", Some("en-GB"), &at(None)), "9:00 am");
        assert_eq!(
            evaluate(Some("datetime1"), "x", Some("ja-JP"), &at(Some("de-DE"))),
            "31.01.26"
        );
        assert_eq!(evaluate(Some("datetimeFigureOut"), "x", None, &at(None)), "1/31/26");
        assert_eq!(evaluate(Some("datetime14"), "kept", None, &at(None)), "kept");
        assert_eq!(evaluate(Some("footer"), "kept", None, &at(None)), "kept");
        assert_eq!(evaluate(None, "plain", None, &at(None)), "plain");
    }
}
