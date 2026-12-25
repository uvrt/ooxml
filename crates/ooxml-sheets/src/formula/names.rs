//! Owns: the names in a formula as a file holds them ([`held`]): a function newer than the file
//! format with its prefix (`_xlfn.XLOOKUP`, `_xlfn._xlws.SORT`), the names `LET` and `LAMBDA` give
//! (`_xlpm.x`, `_xlop.x` for one that may be left out), a function given as an argument
//! (`_xleta.SUM`), and `@` and `#` as the functions they are. Excel does this as a formula is
//! entered; from a file it reads `XLOOKUP(...)` as `#NAME?`. Measured, name by name
//! (excel/observations/function-names-excel.json).
//!
//! A name with its prefix stays as written, and so does a function with a space before its
//! parenthesis, which Excel does not take. Must not: refuse, or change what it does not know.

use super::newer::{AS_TYPED, CALLS, NEWER, PASSED, SHEET_ONLY};
use crate::book::DefinedName;
use ooxml_base::pystr::casefold;
use ooxml_formula::{tokens, Token, TokenKind};

/// What a `(` or `{` opened.
#[derive(Debug, Default)]
struct Open {
    scope: Scope,
    /// The argument read, from 0.
    argument: usize,
    /// The names given so far, folded, each with the argument it is known from.
    names: Vec<(String, usize)>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Scope {
    Let,
    Lambda,
    /// The arguments of a function that calls another ([`CALLS`]).
    Calls,
    /// Parentheses that call nothing.
    Group,
    #[default]
    Other,
}

/// A token as a file holds it.
#[derive(Debug, Default)]
pub(super) struct Held {
    /// Its text, where that is another.
    pub(super) text: Option<String>,
    /// How many parentheses close after it.
    pub(super) closes: usize,
}

/// `found`, a formula's tokens, each as a file holds it, in a workbook that defines `names`: one of
/// a function's spelling goes before it where it is not called, and a `LAMBDA`'s also where it is.
pub(super) fn held(found: &[Token], names: &[DefinedName]) -> Vec<Held> {
    let own = |name: &str| names.iter().find(|n| casefold(&n.name) == casefold(name));
    let mut out: Vec<Held> = found.iter().map(|_| Held::default()).collect();
    let mut open: Vec<Open> = Vec::new();
    for (n, token) in found.iter().enumerate() {
        let before = n.checked_sub(1).and_then(|b| found.get(b));
        if before.is_some_and(|b| b.kind == TokenKind::Other && b.text.ends_with('!')) {
            continue; // a sheet's name, or another workbook's
        }
        let mut text = match token.kind {
            TokenKind::Other if token.text == "@" => match operand(found, n + 1) {
                Some(_) if open.iter().all(|o| o.scope == Scope::Group) => Some(String::new()), // as one cell is calculated
                Some(end) => {
                    if let Some(last) = out.get_mut(end) {
                        last.closes += 1;
                    }
                    Some("_xlfn.SINGLE(".to_owned())
                }
                None => None,
            },
            TokenKind::Other => {
                follow(&mut open, found, n);
                None
            }
            TokenKind::Name | TokenKind::Function | TokenKind::Structured => given(&mut open, found, n)
                .or_else(|| {
                    let excels = token.kind == TokenKind::Function && excels(&token.text);
                    (!excels && known(&open, &token.text)).then(|| format!("_xlpm.{}", token.text))
                })
                .or_else(|| match token.kind {
                    // Excel takes no function with a space after its name
                    TokenKind::Function if found.get(n + 1).is_some_and(|t| t.text == "(") => {
                        function(&token.text).filter(|_| !own(&token.text).is_some_and(calls))
                    }
                    TokenKind::Name => passed(&open, found, n).filter(|_| own(&token.text).is_none()),
                    _ => None,
                }),
            TokenKind::Ref if token.sheet.is_empty() => range_of_names(&open, &token.text),
            _ => None,
        };
        // `E9#`: the cells E9 spills over
        if matches!(token.kind, TokenKind::Ref | TokenKind::Name) && found.get(n + 1).is_some_and(hash) {
            text = Some(format!("_xlfn.ANCHORARRAY({}", text.as_deref().unwrap_or(&token.text)));
            if let Some(after) = out.get_mut(n + 1) {
                *after = Held {
                    text: Some(")".to_owned()),
                    closes: after.closes,
                };
            }
        }
        if let Some(slot) = out.get_mut(n).filter(|_| text.is_some()) {
            slot.text = text;
        }
    }
    out
}

fn hash(token: &Token) -> bool {
    token.kind == TokenKind::Other && token.text == "#"
}

/// Where the operand that starts at `from` ends: a reference, a name, a call or what stands in
/// parentheses, and a `#` after it.
fn operand(found: &[Token], from: usize) -> Option<usize> {
    let spaces = found
        .get(from..)?
        .iter()
        .take_while(|t| t.text.trim().is_empty())
        .count();
    let mut end = from + spaces;
    let first = found.get(end)?;
    match first.kind {
        TokenKind::Ref | TokenKind::Name | TokenKind::Structured => {}
        TokenKind::Function => end = closing(found, end + 1)?,
        TokenKind::Other if first.text == "(" => end = closing(found, end)?,
        _ => return None,
    }
    Some(end + usize::from(found.get(end + 1).is_some_and(hash)))
}

/// The parenthesis that closes the first one from `from`.
fn closing(found: &[Token], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (n, token) in found
        .iter()
        .enumerate()
        .skip(from)
        .filter(|(_, t)| t.kind == TokenKind::Other)
    {
        match token.text.as_str() {
            "(" => depth += 1,
            ")" if depth <= 1 => return Some(n),
            ")" => depth -= 1,
            _ => {}
        }
    }
    None
}

/// `text` without `prefix`, case aside.
fn without<'t>(text: &'t str, prefix: &str) -> Option<&'t str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| text.get(prefix.len()..))
        .flatten()
}

/// Whether a name is a `LAMBDA`'s, called as a function is.
fn calls(name: &DefinedName) -> bool {
    let text = name.formula.trim_start_matches(['=', ' ']);
    ["LAMBDA(", "_xlfn.LAMBDA("].iter().any(|l| without(text, l).is_some())
}

/// Whether `name` is a function of Excel's, as typed or as a file holds it.
fn excels(name: &str) -> bool {
    let name = bare(name);
    [&NEWER[..], &SHEET_ONLY, &AS_TYPED]
        .iter()
        .any(|names| names.binary_search(&name.as_str()).is_ok())
}

/// Whether `text`, a formula as a file holds it, calls what is neither a function of Excel's, a
/// name `names` defines nor one the formula gives: Excel may show `#NAME?`. A name of another
/// sheet's or workbook's, and one with a prefix, are not told.
pub(super) fn unmeasured(text: &str, names: &[DefinedName]) -> bool {
    let Ok(found) = tokens(text) else { return false };
    let mut before = "";
    found.iter().any(|token| {
        let elsewhere = std::mem::replace(&mut before, token.text.as_str()).ends_with('!');
        let own = || names.iter().any(|n| casefold(&n.name) == casefold(&token.text));
        let plain = token.kind == TokenKind::Function && without(&token.text, "_xl").is_none();
        plain && !elsewhere && !excels(&token.text) && !own()
    })
}

/// `XLOOKUP` of `_xlfn.xlookup`.
fn bare(name: &str) -> String {
    let name = without(name, "_xlfn.").unwrap_or(name);
    without(name, "_xlws.").unwrap_or(name).to_ascii_uppercase()
}

/// The function `name` as a file spells it, where that is not `name` itself.
fn function(name: &str) -> Option<String> {
    let bare = bare(name);
    let among = |names: &[&str]| names.binary_search(&bare.as_str()).is_ok();
    if among(&SHEET_ONLY) {
        Some(format!("_xlfn._xlws.{bare}"))
    } else {
        among(&NEWER).then(|| format!("_xlfn.{bare}"))
    }
}

/// The function named at `n` as an argument of its own of one that calls it: `SUM` in
/// `BYROW(A2:C9,SUM)`.
fn passed(open: &[Open], found: &[Token], n: usize) -> Option<String> {
    let name = found.get(n)?.text.to_ascii_uppercase();
    let alone = stands(found, n, false, "(,") && stands(found, n, true, ",)");
    let calls = open.last().is_some_and(|o| match o.scope {
        Scope::Calls => true,
        Scope::Let => o.argument % 2 == 1,
        _ => false,
    });
    (alone && calls && PASSED.contains(&name.as_str())).then(|| format!("_xleta.{name}"))
}

/// Whether one of `marks` stands before `n` or after it, spaces aside.
fn stands(found: &[Token], n: usize, after: bool, marks: &str) -> bool {
    beside(found, n, after).is_some_and(|t| t.kind == TokenKind::Other && marks.contains(t.text.as_str()))
}

/// The parentheses, braces and commas at `n`.
fn follow(open: &mut Vec<Open>, found: &[Token], n: usize) {
    match found.get(n).map(|t| t.text.as_str()) {
        Some("(") => {
            let name = n
                .checked_sub(1)
                .and_then(|b| found.get(b))
                .filter(|t| t.kind == TokenKind::Function);
            let name = name.map(|t| without(&t.text, "_xlfn.").unwrap_or(&t.text).to_ascii_uppercase());
            let scope = match name.as_deref() {
                Some("LET") => Scope::Let,
                Some("LAMBDA") => Scope::Lambda,
                Some(name) if CALLS.contains(&name) => Scope::Calls,
                Some(_) => Scope::Other,
                None => Scope::Group,
            };
            open.push(Open {
                scope,
                ..Open::default()
            });
        }
        Some("{") => open.push(Open::default()),
        Some(")" | "}") => {
            open.pop();
        }
        Some(",") => {
            if let Some(top) = open.last_mut() {
                top.argument += 1;
            }
        }
        _ => {}
    }
}

/// The token before `n` or after it, spaces aside.
fn beside(found: &[Token], n: usize, after: bool) -> Option<&Token> {
    let seen = |t: &&Token| !(t.kind == TokenKind::Other && t.text.trim().is_empty());
    if after {
        found.get(n + 1..)?.iter().find(seen)
    } else {
        found.get(..n)?.iter().rev().find(seen)
    }
}

/// The token at `n` where it gives a name (`x` in `LET(x,1,x)`, `x` and `[y]` in
/// `LAMBDA(x,[y],x)`): it stands alone in an argument, not the last.
fn given(open: &mut [Open], found: &[Token], n: usize) -> Option<String> {
    let top = open.last_mut()?;
    let from = match top.scope {
        Scope::Let if top.argument % 2 == 0 => top.argument + 2,
        Scope::Lambda => top.argument + 1,
        _ => return None,
    };
    if !stands(found, n, false, "(,") || !stands(found, n, true, ",") {
        return None;
    }
    let token = found.get(n)?;
    let (name, prefix) = match token.kind {
        TokenKind::Name => (token.text.as_str(), "_xlpm."),
        TokenKind::Structured if top.scope == Scope::Lambda => {
            (token.text.strip_prefix('[')?.strip_suffix(']')?.trim(), "_xlop.")
        }
        _ => return None,
    };
    let bare = without(name, "_xlpm.")
        .or_else(|| without(name, "_xlop."))
        .unwrap_or(name);
    top.names.push((casefold(bare), from));
    Some(if bare == name {
        format!("{prefix}{name}")
    } else {
        name.to_owned()
    })
}

/// Whether `name` is one given around it.
fn known(open: &[Open], name: &str) -> bool {
    let name = casefold(name);
    open.iter()
        .any(|o| o.names.iter().any(|(n, from)| *n == name && o.argument >= *from))
}

/// `x:y`, read as columns, of names given.
fn range_of_names(open: &[Open], text: &str) -> Option<String> {
    let (first, last) = text.split_once(':')?;
    let (a, b) = (known(open, first), known(open, last));
    let spelled = |name: &str, given: bool| format!("{}{name}", if given { "_xlpm." } else { "" });
    (a || b).then(|| format!("{}:{}", spelled(first, a), spelled(last, b)))
}
