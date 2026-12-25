//! Owns: whether a formula written in one cell shows less in Excel than the same text typed there
//! ([`shows`]). Typed, a result of many cells spills over the cells beside it and operators take
//! whole ranges; a file says so of a formula with an array's cell (`cm`, a metadata part), which no
//! tool here writes, and without it Excel shows one value. Measured
//! (excel/observations/function-names-excel.json).
//!
//! Must not: say anything of a text it cannot tell: `None` is no promise.

use ooxml_formula::{tokens, Token, TokenKind};

/// What of a formula's typed result its one cell does not show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    /// One value of many.
    One,
    /// Another value: an operator inside a function is given one cell of each range.
    Another,
}

/// The functions that give many cells, each measured with an example that spills.
#[rustfmt::skip]
const MANY: [&str; 37] = [
    "ANCHORARRAY", "BYCOL", "BYROW", "CHOOSECOLS", "CHOOSEROWS", "DROP", "EXPAND", "FILTER", "FREQUENCY", "GROUPBY", "GROWTH",
    "HSTACK", "LINEST", "LOGEST", "MAKEARRAY", "MAP", "MINVERSE", "MMULT", "MODE.MULT", "MUNIT", "PIVOTBY",
    "RANDARRAY", "SCAN", "SEQUENCE", "SORT", "SORTBY", "TAKE", "TEXTSPLIT", "TOCOL", "TOROW", "TRANSPOSE", "TREND",
    "TRIMRANGE", "UNIQUE", "VSTACK", "WRAPCOLS", "WRAPROWS",
];
/// Those that give another value, or an error, where an argument is calculated from a range.
#[rustfmt::skip]
const OVER: [&str; 21] = [
    "AND", "AVERAGE", "CONCAT", "COUNT", "COUNTA", "LARGE", "LET", "MATCH", "MAX", "MEDIAN", "MIN", "OR",
    "PERCENTILE.INC", "PRODUCT", "SMALL", "STDEV", "STDEV.S", "SUM", "SUMSQ", "TEXTJOIN", "VAR.S",
];
/// Those that take whole ranges in what an operator calculates, in any formula.
const ARRAYS: [&str; 7] = ["FILTER", "LOOKUP", "SORT", "SUMPRODUCT", "UNIQUE", "XLOOKUP", "XMATCH"];
/// Those done for each cell of their first argument when typed, and for one in a file.
const EACH: [&str; 5] = ["ABS", "IFERROR", "LEN", "ROUND", "YEAR"];
/// As deep as Excel lets functions nest.
const DEEPEST: usize = 64;

/// What `text`, a formula, does not show in one cell; `None` for one that shows all, and one this
/// cannot tell.
#[must_use]
pub fn shows(text: &str) -> Option<Shows> {
    let found: Vec<Token> = tokens(text.strip_prefix('=').unwrap_or(text)).ok()?;
    let found: Vec<&Token> = found.iter().filter(|t| !t.text.trim().is_empty()).collect();
    if another(&found) {
        Some(Shows::Another)
    } else {
        many(&found, 0).then_some(Shows::One)
    }
}

/// A call: its function's name without a prefix, and its arguments.
fn call<'t>(part: &'t [&'t Token]) -> Option<(String, Vec<&'t [&'t Token]>)> {
    let [name, inside @ ..] = part else { return None };
    let inside = wrapped(inside).filter(|_| name.kind == TokenKind::Function)?;
    Some((bare(name), split(inside, |t| t.text == ",")))
}

fn bare(name: &Token) -> String {
    let name = name.text.to_ascii_uppercase();
    name.trim_start_matches("_XLFN.")
        .trim_start_matches("_XLWS.")
        .to_owned()
}

/// What stands between the parentheses that are all of `part`.
fn wrapped<'t>(part: &'t [&'t Token]) -> Option<&'t [&'t Token]> {
    match part {
        [first, inside @ .., last] if first.text == "(" && last.text == ")" => {
            let whole = split(part, |_| true).len() == 1;
            whole.then_some(inside)
        }
        _ => None,
    }
}

/// `part` split at the tokens `at` that no parenthesis or brace encloses.
fn split<'t>(part: &'t [&'t Token], at: impl Fn(&Token) -> bool) -> Vec<&'t [&'t Token]> {
    let (mut out, mut from, mut depth) = (Vec::new(), 0, 0usize);
    for (n, token) in part.iter().enumerate() {
        let other = token.kind == TokenKind::Other;
        match token.text.as_str() {
            "(" | "{" if other => depth += 1,
            ")" | "}" if other => depth = depth.saturating_sub(1),
            _ if depth == 0 && at(token) => {
                out.extend(part.get(from..n));
                from = n + 1;
            }
            _ => {}
        }
    }
    out.extend(part.get(from..));
    out
}

fn operator(token: &Token) -> bool {
    token.kind == TokenKind::Other
        && matches!(
            token.text.as_str(),
            "+" | "-" | "*" | "/" | "^" | "&" | "=" | "<" | ">" | "%"
        )
}

/// Whether a reference's text is of more than one cell.
fn wide(token: &Token) -> bool {
    let body = token.body().replace('$', "");
    token.kind == TokenKind::Ref
        && body.split_once(':').is_some_and(|(first, last)| {
            let cell =
                first.starts_with(|c: char| c.is_ascii_alphabetic()) && first.ends_with(|c: char| c.is_ascii_digit());
            first != last || !cell
        })
}

/// Whether `part` comes to many cells. A table's column is not told: in the table's own rows it
/// is that row's cell.
fn many(part: &[&Token], depth: usize) -> bool {
    let deeper = |part: &[&Token]| depth < DEEPEST && many(part, depth + 1);
    match part {
        [one] => return wide(one),
        [first, inside @ .., _] if first.text == "{" && split(part, |_| true).len() == 1 => {
            return inside.iter().any(|t| matches!(t.text.as_str(), "," | ";"));
        }
        _ => {}
    }
    if let Some(inside) = wrapped(part) {
        return deeper(inside);
    }
    if let Some((name, arguments)) = call(part) {
        return match name.as_str() {
            "IF" | "IFERROR" => arguments.iter().any(|a| deeper(a)),
            "LET" => arguments.last().is_some_and(|a| deeper(a)),
            // `TAKE(SORT(A2:A9),1)`: the first alone, as far as the text says
            "TAKE" if arguments.len() == 2 => !matches!(arguments.get(1), Some([one]) if one.text == "1"),
            name => MANY.contains(&name),
        };
    }
    let operands = split(part, operator);
    operands.len() > 1 && operands.iter().any(|o| deeper(o))
}

/// Whether `part` is a range (`false` for `calculated`), or is calculated from one cell by cell.
fn ranged(part: &[&Token], calculated: bool, depth: usize) -> bool {
    let deeper = |part: &[&Token], calculated| depth < DEEPEST && ranged(part, calculated, depth + 1);
    if let [one] = part {
        let column = one.kind == TokenKind::Structured && !one.text.contains(['#', '@']);
        return !calculated && (wide(one) || column);
    }
    if let Some(inside) = wrapped(part) {
        return deeper(inside, calculated);
    }
    if let Some((name, arguments)) = call(part) {
        let place = match name.as_str() {
            "COUNTIF" => 1,
            name if EACH.contains(&name) => 0,
            _ => return false,
        };
        return arguments.get(place).is_some_and(|a| deeper(a, false));
    }
    let operands = split(part, operator);
    operands.len() > 1 && operands.iter().any(|o| deeper(o, false))
}

/// Whether `IF` picks by a condition calculated from a range.
fn picks(part: &[&Token]) -> bool {
    call(part).is_some_and(|(name, arguments)| name == "IF" && arguments.first().is_some_and(|a| ranged(a, true, 0)))
}

/// Whether a function in `found` is given what an operator calculates from many cells, where it
/// takes one of each.
fn another(found: &[&Token]) -> bool {
    let mut open: Vec<(usize, bool)> = Vec::new(); // where, and whether arrays are calculated there
    for (n, token) in found.iter().enumerate().filter(|(_, t)| t.kind == TokenKind::Other) {
        match token.text.as_str() {
            "(" | "{" => {
                let name = n
                    .checked_sub(1)
                    .and_then(|b| found.get(b))
                    .filter(|t| t.kind == TokenKind::Function);
                let arrays = name.is_some_and(|t| ARRAYS.contains(&bare(t).as_str()));
                open.push((n, arrays || open.last().is_some_and(|(_, arrays)| *arrays)));
                if open.len() > DEEPEST {
                    return false; // Excel takes no such formula
                }
            }
            ")" | "}" => {
                let Some((from, arrays)) = open.pop() else { return false };
                let part = found.get(from.saturating_sub(1)..=n).unwrap_or_default();
                let wrong = |(name, mut arguments): (String, Vec<&[&Token]>)| {
                    if name == "LET" {
                        arguments.pop(); // its result
                    }
                    let one = !arrays && OVER.contains(&name.as_str());
                    let any = |a: &&[&Token]| (one && ranged(a, true, 0)) || picks(a);
                    (one || name == "SUMPRODUCT") && arguments.iter().any(any)
                };
                if call(part).is_some_and(wrong) {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}
