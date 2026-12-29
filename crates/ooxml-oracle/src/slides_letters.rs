//! Owns: a drawn slide's text written without where its letters stand (decision
//! text-eighths-2026-12-29), for the comparison with 0.3.10's drawing ([`crate::slides_svg`]).
//!
//! Must not: be used by any library; it is a test instrument.

use regex::{Captures, Regex};
use std::sync::OnceLock;

/// A span's opening tag, what a line's later span says of its place, and how letters are spaced.
struct Patterns {
    span: Regex,
    place: Regex,
    spacing: Regex,
}

fn patterns() -> &'static Patterns {
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        let re = |p: &str| Regex::new(p).unwrap_or_else(|e| unreachable!("{e}"));
        Patterns {
            span: re(r"(</tspan>)?<tspan\b([^>]*)>"),
            place: re(r#" (x|text-anchor)="([^" ]*)[^"]*""#),
            spacing: re(r#" (letter-spacing="[^"]*"|style="(font-variant-ligatures:[a-z]+;)?font-kerning:none")"#),
        }
    })
}

/// `element`, a `text`, with one place a line, its first span's (the one with a line advance), no
/// word of its letters' spacing and kerning, and a run cut into several spans as one again.
pub(crate) fn one_place_a_line(element: &str) -> String {
    let p = patterns();
    let mut open = String::new();
    let element = p.spacing.replace_all(element, "");
    p.span
        .replace_all(&element, |m: &Captures<'_>| {
            let says = &m[2];
            let first = says.contains(" dy=");
            let place = |m: &Captures<'_>| match first {
                true => format!(" {}=\"{}\"", &m[1], &m[2]),
                false => String::new(),
            };
            let says = p.place.replace_all(says, place).into_owned();
            // (what a span says beside where its line stands)
            let look = says.split_once(" text-anchor=").map_or(says.as_str(), |(_, rest)| {
                rest.trim_start_matches('"')
                    .split_once('"')
                    .map_or("", |(_, look)| look)
            });
            let goes_on = m.get(1).is_some() && !first && look == open;
            open = look.to_owned();
            if goes_on {
                return String::new();
            }
            format!("{}<tspan{says}>", m.get(1).map_or("", |m| m.as_str()))
        })
        .into_owned()
}
