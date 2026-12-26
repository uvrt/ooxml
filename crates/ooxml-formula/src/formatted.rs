//! Owns: `TEXT`: which format codes it was measured with, and the value it writes by one.
//! Writing is `ooxml-numfmt`'s, as in a cell.
//!
//! Must not: write a value by a code of marks it was not measured with, or in an application
//! that is not English: there the letters of a code are others.

use crate::evaluate::{Halt, Operand, Reader};
use crate::functions::number;
use crate::lookup;
use crate::strings::values;
use crate::text::{self, Reading};
use crate::value::{ExcelError, Fault, Value};
use foldhash::fast::RandomState;
use ooxml_numfmt::{accepted, cell_text, sections, tokens, CellFormat, CellValue, Token, TokenKind, EN_US};
use std::collections::HashMap;
use std::sync::Arc;

const VALUE: Halt = Halt::Fault(Fault::Error(ExcelError::Value));
const UNMEASURED: Fault = Fault::Unmeasured("text_format");
/// The most characters (UTF-16 units) of a code.
const MAX_CODE: usize = 255;

/// The letters that show themselves, and those Excel takes no code for; with others it was not
/// measured.
const SHOWN: &str = "xkKCT";
/// The marks that do, beside a space.
const MARKS: &str = "-+/():$€£.,!&^~{}<>='`";
/// The day after 31 December 9999.
const PAST: f64 = 2_958_466.0;
/// 1 January 1904, from 1900.
const FROM_1904: f64 = 1462.0;

/// Whether a section is one that was measured: of a number, of a date or time, of text or of
/// nothing but marks.
fn section(tokens: &[Token]) -> Result<(), Fault> {
    let has = |kinds: &[TokenKind]| tokens.iter().any(|t| kinds.contains(&t.kind));
    let digits = has(&[TokenKind::Digit, TokenKind::Exponent, TokenKind::Percent]);
    let times = has(&[TokenKind::Date, TokenKind::Time, TokenKind::Elapsed, TokenKind::AmPm]);
    let parts = [digits || times, has(&[TokenKind::General]), has(&[TokenKind::Text])];
    if parts.iter().filter(|part| **part).count() > 1 {
        return Err(UNMEASURED);
    }
    let is_digit = |token: &Token| token.kind == TokenKind::Digit;
    if tokens.iter().all(|token| token.text == ".") && !tokens.is_empty() {
        return Err(UNMEASURED);
    }
    for (place, token) in tokens.iter().enumerate() {
        let after = tokens.get(place + 1);
        let before = place.checked_sub(1).and_then(|at| tokens.get(at));
        let text = token.text.as_str();
        let known = match token.kind {
            TokenKind::Date | TokenKind::Time => {
                let lower = text.to_ascii_lowercase();
                let most = match lower.chars().next() {
                    Some('y' | 'd') => 4,
                    Some('m') => 5,
                    Some('h' | 's') => 2,
                    _ => 0,
                };
                lower.len() <= most
            }
            TokenKind::Digit => !times || (text == "0" && fraction(tokens)),
            TokenKind::Elapsed => text.len() <= 2,
            TokenKind::AmPm => text.is_ascii(),
            TokenKind::Letter => SHOWN.contains(text) && (!times || text == "T"),
            TokenKind::Literal => match text {
                ":" => !digits || times,
                // the digits before the point are those there are, a 0 too
                "." => !digits || before.is_some_and(|t| t.kind != TokenKind::Literal),
                _ => text == " " || MARKS.contains(text),
            },
            TokenKind::Exponent => text == "E+" && [before, after].iter().all(|t| t.is_some_and(is_digit)),
            TokenKind::Condition => condition(text),
            TokenKind::Percent => !times,
            TokenKind::Fill | TokenKind::Locale | TokenKind::Bracket => false,
            TokenKind::General
            | TokenKind::Text
            | TokenKind::Quoted
            | TokenKind::Escaped
            | TokenKind::Pad
            | TokenKind::Colour => true,
        };
        if !known {
            return Err(UNMEASURED);
        }
    }
    Ok(())
}

/// Whether the digits among times are the decimals of seconds alone: `ss.000`.
fn fraction(tokens: &[Token]) -> bool {
    let first = tokens.iter().position(|t| t.kind == TokenKind::Digit).unwrap_or(0);
    let count = tokens.iter().filter(|t| t.kind == TokenKind::Digit).count();
    let (before, after) = tokens.split_at_checked(first).unwrap_or((tokens, &[]));
    let seconds = matches!(before, [.., s, point] if point.text == "." && s.text.starts_with(['s', 'S']));
    seconds && count <= 3 && after.iter().take_while(|t| t.kind == TokenKind::Digit).count() == count
}

fn condition(text: &str) -> bool {
    let number = text.trim_start_matches(['<', '>', '=']);
    let number = number.strip_prefix('-').unwrap_or(number);
    !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit() || b == b'.') && number.parse::<f64>().is_ok()
}

/// A code that was measured, read once for the values written by it.
#[derive(Debug)]
struct Code {
    format: CellFormat,
    /// It writes a date or a time, and one of those as a time that goes on.
    dates: bool,
    elapsed: bool,
    /// It is one section, not one for each kind of value.
    one: bool,
    /// It is one of text alone.
    text: bool,
}

impl Code {
    /// `code` read; `#VALUE!` where Excel takes none such.
    fn read(code: &str) -> Result<Code, Fault> {
        if code.encode_utf16().count() > MAX_CODE || accepted::refusal(code).is_some() {
            return Err(Fault::Error(ExcelError::Value));
        }
        let sections: Vec<_> = sections(code).iter().map(|section| tokens(section)).collect();
        for each in &sections {
            section(each)?;
        }
        let has = |kinds: &[TokenKind]| sections.iter().flatten().any(|token| kinds.contains(&token.kind));
        let one = sections.len() == 1;
        Ok(Code {
            format: CellFormat::new(Some(code), &EN_US),
            dates: has(&[TokenKind::Date, TokenKind::Time, TokenKind::Elapsed]),
            elapsed: has(&[TokenKind::Elapsed]),
            one,
            text: one && has(&[TokenKind::Text]),
        })
    }

    /// A number as it writes it; `#VALUE!` where a cell would show no date.
    fn written(&self, n: f64, from_1904: bool) -> Result<String, Fault> {
        let past = if from_1904 { PAST - FROM_1904 } else { PAST };
        if self.dates && !(0.0..past).contains(&n) {
            // written with a sign from 1904, and as a time that goes on
            let known = self.one && !self.elapsed && (!from_1904 || n > 0.0);
            return Err(if known {
                Fault::Error(ExcelError::Value)
            } else {
                UNMEASURED
            });
        }
        let value = CellValue::Number(n);
        let text = if self.text {
            // as it is, the marks beside it left out
            cell_text(value, None, &EN_US, from_1904)
        } else {
            self.format.text(value, from_1904)
        };
        text.ok_or(Fault::Error(ExcelError::Value))
    }
}

/// The codes a calculation has read: a column of formulas has one, and reading it takes longer
/// than writing a value.
#[derive(Debug, Default)]
pub(crate) struct Codes(HashMap<Arc<str>, Arc<Code>, RandomState>);

impl Codes {
    /// The most codes kept.
    const MOST: usize = 32;

    fn read(&mut self, code: &Arc<str>) -> Result<Arc<Code>, Fault> {
        if let Some(read) = self.0.get(code) {
            return Ok(read.clone());
        }
        let read = Arc::new(Code::read(code)?);
        if self.0.len() >= Self::MOST {
            self.0.clear();
        }
        self.0.insert(code.clone(), read.clone());
        Ok(read)
    }
}

pub(crate) fn formatted(reader: &mut dyn Reader, arguments: &[Operand]) -> Result<Operand, Halt> {
    let [value, code] = values(reader, arguments)?;
    let setup = reader.setup();
    let (en_us, english, from_1904) = (setup.en_us, setup.english, setup.from_1904);
    if let Value::Error(e) = value {
        return Err(Fault::Error(e).into());
    }
    let code = match code {
        Value::Bool(_) => return Err(VALUE),
        Value::Blank => Arc::from(""),
        code => text::of(&code, en_us)?,
    };
    if !english {
        return Err(Fault::Unmeasured("application_locale").into());
    }
    let number = match &value {
        Value::Text(t) if matches!(text::reading(t, en_us), Reading::Words) => {
            if lookup::too_long(t) {
                return Err(Fault::Unmeasured("text_length").into()); // `#VALUE!` for the longest
            }
            None
        }
        Value::Bool(_) => None,
        value => Some(number(value)?),
    };
    let read = reader.codes().read(&code)?;
    let text = match number {
        Some(_) if code.is_empty() => String::new(),
        Some(n) => read.written(n, from_1904)?,
        // by a code of nothing as it is, too
        None => {
            let text = text::of(&value, en_us)?;
            let shown = read.format.text(CellValue::Text(&text), from_1904);
            shown.ok_or(VALUE)?
        }
    };
    Ok(Operand::Value(Value::Text(text.into())))
}
