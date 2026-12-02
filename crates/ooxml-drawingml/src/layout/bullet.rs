//! Owns: a paragraph's bullet as the layout places it (ooxml-common's `textbody` bullet
//! functions): its text -- a character, or an automatic number in its scheme, counted per
//! scheme and level across a body -- whether it is a picture, and its size.
//!
//! Must not: choose the face a bullet is drawn in, or draw it (the painter does).

use crate::drawable::{Bullet, ParagraphProperties};
use std::collections::HashMap;

/// The automatic numbers counted so far in a body: per scheme and level.
pub type Counters = HashMap<String, i64>;

/// Whether the paragraph's bullet is a picture.
pub fn is_picture(props: &ParagraphProperties) -> bool {
    matches!(props.bullet, Some(Bullet::Picture { .. }))
}

/// The bullet's text, counting an automatic number; `None` for none or a picture.
pub fn bullet_text(props: &ParagraphProperties, counters: &mut Counters) -> Option<String> {
    match props.bullet.as_ref()? {
        Bullet::Char(c) => Some(c.clone()),
        Bullet::AutoNumber { scheme, start } => {
            let key = format!("{scheme}-{}", props.level);
            let count = counters.entry(key).or_insert(0);
            *count += 1;
            Some(format_auto_num(scheme, start + *count - 1))
        }
        Bullet::None | Bullet::Picture { .. } => None,
    }
}

/// An automatic number as its scheme writes it.
pub fn format_auto_num(scheme: &str, index: i64) -> String {
    match scheme {
        "arabicParenR" => format!("{index})"),
        "arabicPlain" => index.to_string(),
        "romanUcPeriod" => format!("{}.", roman(index)),
        "romanLcPeriod" => format!("{}.", roman(index).to_lowercase()),
        "alphaUcPeriod" => format!("{}.", alpha(index)),
        "alphaLcPeriod" => format!("{}.", alpha(index).to_lowercase()),
        "alphaUcParenR" => format!("{})", alpha(index)),
        "alphaLcParenR" => format!("{})", alpha(index).to_lowercase()),
        _ => format!("{index}."),
    }
}

fn roman(number: i64) -> String {
    const NUMERALS: [(i64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    let mut remaining = number;
    for (value, symbol) in NUMERALS {
        while remaining >= value {
            out.push_str(symbol);
            remaining -= value;
        }
    }
    out
}

fn alpha(number: i64) -> String {
    let mut out = Vec::new();
    let mut remaining = number;
    while remaining > 0 {
        remaining -= 1;
        out.push(char::from(b'A' + u8::try_from(remaining.rem_euclid(26)).unwrap_or(0)));
        remaining = remaining.div_euclid(26);
    }
    out.iter().rev().collect()
}

/// The bullet's size, points, for text of `text_size` points.
pub fn bullet_size_pt(props: &ParagraphProperties, text_size: f64) -> f64 {
    if let Some(points) = props.bullet_size_points {
        return points;
    }
    if let Some(percent) = props.bullet_size_percent {
        return text_size * (percent / 100_000.0);
    }
    text_size
}
