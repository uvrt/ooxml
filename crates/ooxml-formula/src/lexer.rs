//! Owns: a formula's text as tokens (xlsx-agent 0.1.43's `formula.tokens`), as far as
//! references need: string literals, quoted and unquoted sheet names, another workbook's
//! index (`[1]`), cell and range references with their `$` anchors, whole columns and rows,
//! structured references, error literals, numbers, function names and defined names
//! ([`tokens`]). Joining every token's text gives the text back.
//!
//! Two formulas compared, and a formula moved, are [`crate::same`]'s; [`spans`] is the same
//! reading without a string per token, for the parser.
//!
//! Must not: evaluate anything, or give a formula's text in a message.

use crate::grid::{column_of, number_of, MAX_COLUMN, MAX_ROW};

/// What a token is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// A cell, range, whole-column or whole-row reference, with its sheet prefix.
    Ref,
    /// A defined name (or anything else spelled as one).
    Name,
    /// A function's name (an opening parenthesis follows).
    Function,
    /// A string literal, quotes and all.
    String,
    /// An error literal.
    Error,
    /// A number.
    Number,
    /// A structured reference, its table's name with it.
    Structured,
    /// Anything else: an operator, a space, a parenthesis.
    Other,
}

/// One piece of a formula's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// What it is.
    pub kind: TokenKind,
    /// As written.
    pub text: String,
    /// A reference's sheet prefix as written (`Stock!`, `'Q3 sales'!`, `[1]Prices!`; empty
    /// for none).
    pub sheet: String,
    /// Whether a reference names another workbook.
    pub book: bool,
}

impl Token {
    /// A reference's cells, after its sheet prefix (`$D$10:D14`).
    #[must_use]
    pub fn body(&self) -> &str {
        self.text.get(self.sheet.len()..).unwrap_or_default()
    }
}

/// A string, sheet name or bracket left open: the text cannot be read as tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unclosed {
    /// A string literal or a quoted sheet name.
    Quote,
    /// A bracket.
    Bracket,
}

impl Unclosed {
    /// What is not closed, as 0.1's lexer says it (its `ShiftError`).
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Unclosed::Quote => "a string or sheet name is not closed",
            Unclosed::Bracket => "a bracket is not closed",
        }
    }
}

/// The error literals of ECMA-376 Part 1, §18.17.2.8 and the ones later versions write.
const ERRORS: [&str; 16] = [
    "#NULL!",
    "#DIV/0!",
    "#VALUE!",
    "#REF!",
    "#NAME?",
    "#NUM!",
    "#N/A",
    "#GETTING_DATA",
    "#SPILL!",
    "#CALC!",
    "#FIELD!",
    "#BLOCKED!",
    "#CONNECT!",
    "#BUSY!",
    "#UNKNOWN!",
    "#PYTHON!",
];

/// `text` (a formula as a cell stores it, with or without its `=`) as tokens (see the
/// module's notes).
///
/// # Errors
/// [`Unclosed`] for an unclosed string, quote or bracket.
pub fn tokens(text: &str) -> Result<Vec<Token>, Unclosed> {
    let chars: Vec<char> = text.chars().collect();
    let mut found = Vec::new();
    spans(&chars, &mut found)?;
    let piece = |from: usize, to: usize| chars.get(from..to).unwrap_or_default().iter().collect();
    Ok(found
        .iter()
        .map(|span| Token {
            kind: span.kind,
            text: piece(span.from, span.to),
            sheet: piece(span.from, span.body),
            book: span.book,
        })
        .collect())
}

/// A token by its place in the text.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Span {
    pub(crate) kind: TokenKind,
    pub(crate) from: usize,
    /// Where a reference's cells start, after its sheet prefix (`from` for none).
    pub(crate) body: usize,
    pub(crate) to: usize,
    pub(crate) book: bool,
}

/// `text`'s tokens, written into `out`.
pub(crate) fn spans(text: &[char], out: &mut Vec<Span>) -> Result<(), Unclosed> {
    out.clear();
    Lexer { text, out }.lex()
}

struct Lexer<'t> {
    text: &'t [char],
    out: &'t mut Vec<Span>,
}

impl Lexer<'_> {
    fn len(&self) -> usize {
        self.text.len()
    }

    fn at(&self, i: usize) -> Option<char> {
        self.text.get(i).copied()
    }

    fn slice(&self, from: usize, to: usize) -> String {
        self.text
            .get(from..to.min(self.len()))
            .unwrap_or_default()
            .iter()
            .collect()
    }

    fn piece(&self, from: usize, to: usize) -> impl Iterator<Item = char> + '_ {
        self.text.get(from..to).unwrap_or_default().iter().copied()
    }

    fn push(&mut self, kind: TokenKind, from: usize, to: usize) {
        self.out.push(Span {
            kind,
            from,
            body: from,
            to: to.min(self.len()),
            book: false,
        });
    }

    fn lex(mut self) -> Result<(), Unclosed> {
        let n = self.len();
        let mut i = 0;
        while let Some(char) = self.at(i) {
            i = match char {
                '"' => {
                    let end = self.closing(i, '"')?;
                    self.push(TokenKind::String, i, end);
                    end
                }
                '#' => self.error(i),
                '\'' => {
                    let end = self.closing(i, '\'')?;
                    if self.at(end) == Some('!') {
                        self.reference(i, end + 1, false)
                    } else {
                        self.push(TokenKind::Other, i, end);
                        end
                    }
                }
                '[' => self.bracket(i)?,
                c if c.is_ascii_digit() || (c == '.' && self.at(i + 1).is_some_and(|d| d.is_ascii_digit())) => {
                    if let Some(row) = self.rows(i) {
                        self.push(TokenKind::Ref, i, row);
                        row
                    } else {
                        let end = self.number(i);
                        self.push(TokenKind::Number, i, end);
                        end
                    }
                }
                c if c == '$' || c.is_ascii_alphabetic() || c == '_' || c == '\\' || u32::from(c) >= 0xA1 => {
                    self.word_token(i)?
                }
                _ => {
                    self.push(TokenKind::Other, i, i + 1);
                    i + 1
                }
            };
            debug_assert!(i <= n);
        }
        Ok(())
    }

    /// An error literal at `i`, or `#` as other text (a spill reference's).
    fn error(&mut self, i: usize) -> usize {
        let found = ERRORS.iter().find(|e| {
            let width = e.chars().count();
            let piece = self.slice(i, i + width);
            piece == **e || piece.chars().flat_map(char::to_uppercase).collect::<String>() == **e
        });
        match found {
            Some(e) => {
                let end = i + e.chars().count();
                self.push(TokenKind::Error, i, end);
                end
            }
            None => {
                self.push(TokenKind::Other, i, i + 1);
                i + 1
            }
        }
    }

    /// What starts with `[` at `i`: another workbook's reference, its name (`[1]!Name`), or
    /// a structured reference.
    fn bracket(&mut self, i: usize) -> Result<usize, Unclosed> {
        let n = self.len();
        if let Some(after) = self.book(i).filter(|_| self.starts_token(i)) {
            let word = self.word(after);
            if after < n && self.at(after) == Some('!') {
                self.push(TokenKind::Other, i, after + 1);
                return Ok(after + 1);
            }
            if after < n && self.at(after) == Some('\'') {
                let end = self.closing(after, '\'')?;
                if self.at(end) == Some('!') {
                    return Ok(self.reference(i, end + 1, true));
                }
            }
            if let Some(end) = word.filter(|e| self.at(*e) == Some('!')) {
                return Ok(self.reference(i, end + 1, true));
            }
        }
        let end = self.brackets(i)?;
        self.push(TokenKind::Structured, i, end);
        Ok(end)
    }

    /// A word at `i`: a reference with its sheet (or sheets), a reference, a function, a
    /// structured reference or a name.
    fn word_token(&mut self, i: usize) -> Result<usize, Unclosed> {
        let n = self.len();
        let end = self.word(i).unwrap_or(i + 1);
        if self.at(end) == Some('!') {
            return Ok(self.reference(i, end + 1, false));
        }
        if self.at(end) == Some(':') {
            if let Some(other) = self.word(end + 1).filter(|o| *o < n && self.at(*o) == Some('!')) {
                return Ok(self.reference(i, other + 1, false));
            }
        }
        if let Some(span) = self.span(i) {
            self.push(TokenKind::Ref, i, span);
            return Ok(span);
        }
        let mut next = end;
        while self.at(next) == Some(' ') {
            next += 1;
        }
        match self.at(next) {
            Some('(') => self.push(TokenKind::Function, i, end),
            Some('[') => {
                let close = self.brackets(next)?;
                self.push(TokenKind::Structured, i, close);
                return Ok(close);
            }
            _ => self.push(TokenKind::Name, i, end),
        }
        Ok(end)
    }

    /// The end of `[0-9]+]` after the `[` at `i` (`_BOOK`), or `None`.
    fn book(&self, i: usize) -> Option<usize> {
        let digits = self.digits(i + 1, usize::MAX);
        (self.at(i) == Some('[') && digits > 0 && self.at(i + 1 + digits) == Some(']')).then_some(i + 2 + digits)
    }

    /// The end of a run of word characters from `i` (`_WORD`), or `None` for none.
    fn word(&self, i: usize) -> Option<usize> {
        let mut j = i;
        while self.at(j).is_some_and(word_char) {
            j += 1;
        }
        (j > i).then_some(j)
    }

    /// How many ASCII digits start at `i`, at most `most`.
    fn digits(&self, i: usize, most: usize) -> usize {
        let mut j = i;
        while j - i < most && self.at(j).is_some_and(|c| c.is_ascii_digit()) {
            j += 1;
        }
        j - i
    }

    /// Whether position `i` starts a token: not inside a name.
    fn starts_token(&self, i: usize) -> bool {
        match i.checked_sub(1).and_then(|b| self.at(b)) {
            None => true,
            Some(before) => !(before.is_alphanumeric() || matches!(before, '_' | '.' | '\\' | ']' | '?')),
        }
    }

    /// The position after the quote that closes the one at `i` (a doubled quote is one
    /// inside).
    fn closing(&self, i: usize, quote: char) -> Result<usize, Unclosed> {
        let mut j = i + 1;
        loop {
            while self.at(j).is_some_and(|c| c != quote) {
                j += 1;
            }
            if self.at(j).is_none() {
                return Err(Unclosed::Quote);
            }
            if self.at(j + 1) == Some(quote) {
                j += 2;
                continue;
            }
            return Ok(j + 1);
        }
    }

    /// The position after the `]` that closes the `[` at `i`; inside, `'` escapes the next
    /// character.
    fn brackets(&self, i: usize) -> Result<usize, Unclosed> {
        let (mut depth, mut j) = (0i64, i);
        while let Some(c) = self.at(j) {
            match c {
                '\'' => {
                    j += 2;
                    continue;
                }
                '[' => depth += 1,
                ']' => {
                    depth -= 1;
                    if depth == 0 {
                        return Ok(j + 1);
                    }
                }
                _ => {}
            }
            j += 1;
        }
        Err(Unclosed::Bracket)
    }

    /// `\$?([A-Za-z]{1,3})\$?([0-9]{1,7})` at `i` (`_CELL`): its end, its column and its
    /// row, or `None`.
    fn cell_match(&self, i: usize) -> Option<(usize, u32, u64)> {
        let mut j = i;
        if self.at(j) == Some('$') {
            j += 1;
        }
        let letters = self.letters(j);
        if letters == 0 {
            return None;
        }
        let column = column_of(self.piece(j, j + letters));
        j += letters;
        if self.at(j) == Some('$') {
            j += 1;
        }
        let digits = self.digits(j, 7);
        if digits == 0 {
            return None;
        }
        let row = number_of(self.piece(j, j + digits));
        Some((j + digits, column, row))
    }

    /// How many ASCII letters start at `i`, at most 3.
    fn letters(&self, i: usize) -> usize {
        let mut j = i;
        while j - i < 3 && self.at(j).is_some_and(|c| c.is_ascii_alphabetic()) {
            j += 1;
        }
        j - i
    }

    /// A cell on the grid at `i` (`_cell` of `_CELL`'s match): its end.
    fn cell(&self, i: usize) -> Option<usize> {
        self.cell_match(i)
            .filter(|(_, column, row)| *column <= MAX_COLUMN && (1..=u64::from(MAX_ROW)).contains(row))
            .map(|(end, _, _)| end)
    }

    /// `\$?([A-Za-z]{1,3})` at `i` (`_COLUMN`): its end and its column.
    fn column(&self, i: usize) -> Option<(usize, u32)> {
        let j = i + usize::from(self.at(i) == Some('$'));
        let letters = self.letters(j);
        (letters > 0).then(|| (j + letters, column_of(self.piece(j, j + letters))))
    }

    /// `\$?([0-9]{1,7})` at `i` (`_ROW`): its end and its row.
    fn row(&self, i: usize) -> Option<(usize, u64)> {
        let j = i + usize::from(self.at(i) == Some('$'));
        let digits = self.digits(j, 7);
        (digits > 0).then(|| (j + digits, number_of(self.piece(j, j + digits))))
    }

    /// Whether a reference may end at `j`: no letter, digit, `_`, `.`, `\`, `?`, `(`, `[` or
    /// `$` follows.
    fn boundary(&self, j: usize) -> bool {
        self.at(j)
            .is_none_or(|c| !(c.is_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?' | '(' | '[' | '$')))
    }

    /// The end of a cell, range or whole-column reference at `i` (`_span`), or `None`.
    fn span(&self, i: usize) -> Option<usize> {
        if let Some(end) = self.cell(i) {
            if self.at(end) == Some(':') {
                if let Some(other) = self.cell(end + 1).filter(|o| self.boundary(*o)) {
                    return Some(other);
                }
            }
            return self.boundary(end).then_some(end);
        }
        let (end, column) = self.column(i)?;
        if column > MAX_COLUMN || self.at(end) != Some(':') {
            return None;
        }
        let (other, last) = self.column(end + 1)?;
        (last <= MAX_COLUMN && self.boundary(other) && self.cell_match(end + 1).is_none()).then_some(other)
    }

    /// The end of a whole-row reference (`3:5`, `$3:$5`) at `i` (`_rows`), or `None`.
    fn rows(&self, i: usize) -> Option<usize> {
        let (end, first) = self.row(i)?;
        if self.at(end) != Some(':') {
            return None;
        }
        let (other, last) = self.row(end + 1)?;
        let on = |r: u64| (1..=u64::from(MAX_ROW)).contains(&r);
        (self.boundary(other) && on(first) && on(last)).then_some(other)
    }

    /// The number at `i` (`_NUMBER`): its end.
    fn number(&self, i: usize) -> usize {
        let mut j = i + self.digits(i, usize::MAX);
        if j > i {
            if self.at(j) == Some('.') {
                j += 1 + self.digits(j + 1, usize::MAX);
            }
        } else {
            // `.` and a digit
            j += 1 + self.digits(i + 1, usize::MAX);
        }
        if matches!(self.at(j), Some('e' | 'E')) {
            let sign = usize::from(matches!(self.at(j + 1), Some('+' | '-')));
            let digits = self.digits(j + 1 + sign, usize::MAX);
            if digits > 0 {
                j += 1 + sign + digits;
            }
        }
        j
    }

    /// The reference whose sheet prefix runs from `start` to `body` (`_reference`): its end.
    fn reference(&mut self, start: usize, body: usize, book: bool) -> usize {
        let end = self.reference_end(body);
        if end == body {
            self.push(TokenKind::Other, start, body);
            return body;
        }
        let book = book || self.at(start) == Some('[') || self.at(start + 1) == Some('[');
        self.out.push(Span {
            kind: TokenKind::Ref,
            from: start,
            body,
            to: end,
            book,
        });
        end
    }

    fn reference_end(&self, body: usize) -> usize {
        if let Some(span) = self.span(body) {
            return span;
        }
        let rows = if self.at(body).is_some_and(|c| c.is_ascii_digit() || c == '$') {
            self.rows(body)
        } else {
            None
        };
        rows.unwrap_or(body)
    }
}

/// A character a name, a function, a sheet or a reference is spelled with (`_WORD`).
fn word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '\\' | '?' | '$') || u32::from(c) >= 0xA1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(TokenKind, String)> {
        tokens(text)
            .expect("reads")
            .into_iter()
            .map(|t| (t.kind, t.text))
            .collect()
    }

    #[test]
    fn references_names_functions_and_literals() {
        use TokenKind::*;
        let t = |k, s: &str| (k, s.to_owned());
        assert_eq!(
            kinds("SUM(Stock!$D$10:D14)*Markup"),
            vec![
                t(Function, "SUM"),
                t(Other, "("),
                t(Ref, "Stock!$D$10:D14"),
                t(Other, ")"),
                t(Other, "*"),
                t(Name, "Markup")
            ]
        );
        assert_eq!(kinds("\"S,M,L\""), vec![t(String, "\"S,M,L\"")]);
        assert_eq!(kinds("Rates[Category]"), vec![t(Structured, "Rates[Category]")]);
        assert_eq!(kinds("3:5"), vec![t(Ref, "3:5")]);
        assert_eq!(kinds("A:C"), vec![t(Ref, "A:C")]);
        assert_eq!(kinds("1.5e3"), vec![t(Number, "1.5e3")]);
        assert_eq!(kinds("#n/a"), vec![t(Error, "#n/a")]);
        assert_eq!(kinds("'Q3 sales'!B2"), vec![t(Ref, "'Q3 sales'!B2")]);
        let external = tokens("[1]Prices!$B$2*2").expect("reads");
        assert!(external[0].book);
        assert_eq!(external[0].sheet, "[1]Prices!");
        assert_eq!(external[0].body(), "$B$2");
        assert_eq!(kinds("ABCD1"), vec![t(Name, "ABCD1")]);
        assert_eq!(tokens("\"open"), Err(Unclosed::Quote));
        assert_eq!(tokens("T[x"), Err(Unclosed::Bracket));
    }
}
