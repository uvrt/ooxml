//! Owns: a formula's text read into a [`Formula`] -- a tree kept as one flat array, operands
//! before their operation, references relative to the cell the formula is in -- with Excel's
//! precedence (unary minus before `^`, `^` from the left), and each different relative
//! formula read once ([`Formulas`]).
//!
//! What it does not have (an array, a union, a spill...) is a node of its own, so a formula
//! that does not reach it still has a value.
//!
//! Must not: read a cell, or give a formula's text in a message.

use crate::alike::{Alike, Row};
use crate::functions::{self, Function, In, Kind};
use crate::grid::{column_of, number_of, MAX_COLUMN, MAX_ROW};
use crate::lexer::{spans, Span, TokenKind};
use crate::number;
use crate::value::{Area, Cell, ExcelError, Reason};
use foldhash::fast::RandomState;
use std::collections::HashMap;
use std::sync::Arc;

/// The most characters of a formula read (Excel's own limit).
pub const MAX_LENGTH: usize = 8192;
/// How deep parentheses and functions may nest (Excel's limit for functions is 64).
pub const MAX_DEPTH: usize = 128;
/// The most different formulas [`Formulas`] knows at once; past it, it starts again (a
/// formula read a second time is only read again).
const MAX_KNOWN: usize = 65_536;
/// The most bytes of formulas it knows at once, the same way.
const MAX_KNOWN_BYTES: usize = 16 << 20;

/// A row or column of a reference: `$` keeps it, else it is an offset from the formula's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Axis {
    value: i32,
    fixed: bool,
}

impl Axis {
    fn new(at: u32, fixed: bool, origin: u32) -> Axis {
        let value = i32::try_from(if fixed {
            i64::from(at)
        } else {
            i64::from(at) - i64::from(origin)
        });
        Axis {
            value: value.unwrap_or(0),
            fixed,
        }
    }

    /// The row or column for a formula at `origin`. Past the last one it is the first again,
    /// as Excel reads the member of a shared formula that far down or right.
    fn on(self, origin: u32, last: u32) -> u32 {
        if self.fixed {
            return self.value.unsigned_abs();
        }
        let at = (i64::from(origin) - 1 + i64::from(self.value)).rem_euclid(i64::from(last));
        u32::try_from(at).unwrap_or_default() + 1
    }
}

/// A corner of a reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Corner {
    row: Axis,
    column: Axis,
}

impl Corner {
    /// The cell on `sheet` for a formula at `origin`.
    pub(crate) fn on(self, sheet: u32, origin: Cell) -> Cell {
        Cell {
            sheet,
            row: self.row.on(origin.row, MAX_ROW),
            column: self.column.on(origin.column, MAX_COLUMN),
        }
    }
}

/// The rectangle between two corners given in any order.
pub(crate) fn area(a: Cell, b: Cell) -> Area {
    let corner = |row, column| Cell {
        sheet: a.sheet,
        row,
        column,
    };
    Area {
        first: corner(a.row.min(b.row), a.column.min(b.column)),
        last: corner(a.row.max(b.row), a.column.max(b.column)),
    }
}

/// An operation on one or two values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Operator {
    Same,
    Negate,
    Percent,
    Add,
    Subtract,
    Multiply,
    Divide,
    Power,
    Join,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
}

/// The functions that rest on which rows are hidden.
const SHOWN: [&str; 3] = ["SUBTOTAL", "AGGREGATE", "_xlfn.AGGREGATE"];

/// One step of a formula; `u32` fields index the formula's side tables.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Node {
    Number(f64),
    Text(u32),
    Bool(bool),
    Error(ExcelError),
    /// An argument left out.
    Missing,
    /// A cell, on the sheet `sheet` names (this one for `None`).
    Cell {
        sheet: Option<u32>,
        at: Corner,
    },
    Area {
        sheet: Option<u32>,
        first: Corner,
        last: Corner,
    },
    /// A defined name or a structured reference.
    Named(u32),
    One(Operator),
    /// `last`: the formula's last operation, outside parentheses (the near-zero rule).
    Two {
        operator: Operator,
        last: bool,
    },
    /// The range from the first of the two operands before it to the second (`:`).
    Between,
    /// The next node is done for each element of the `count` operands before it, where one is
    /// of more than one cell. Only inside an argument calculated as an array.
    Map(u8),
    /// A function over the `count` operands before it.
    Call {
        function: &'static Function,
        count: u8,
    },
    /// A function that picks which arguments to read; `blocks` of them start at `first` in
    /// the formula's block table, whose next entry is where it ends.
    Choose {
        function: &'static Function,
        count: u8,
        first: u32,
    },
    /// The end of argument `index` of the [`Node::Choose`] at `head`.
    Chosen {
        head: u32,
        index: u8,
    },
    /// What cannot be calculated.
    Not {
        reason: Reason,
        name: u32,
    },
}

impl Node {
    fn is_reference(&self) -> bool {
        matches!(self, Node::Cell { .. } | Node::Area { .. } | Node::Named(_))
    }
}

/// A formula read, relative to its cell: cells holding the same relative formula share one.
#[derive(Debug, Default)]
pub struct Formula {
    pub(crate) nodes: Vec<Node>,
    pub(crate) texts: Vec<Arc<str>>,
    pub(crate) blocks: Vec<u32>,
    /// The references in parts that are not calculated.
    pub(crate) lost: Vec<Node>,
    /// Whether it calls `TODAY` or `NOW`, wherever.
    pub(crate) clocked: bool,
    /// Whether it may rest on cells that none of its references names (`INDIRECT`, a text that
    /// does not read).
    pub(crate) elsewhere: bool,
    /// Whether it rests on which rows of its references are hidden.
    pub(crate) shown: bool,
}

impl Formula {
    /// This formula not calculated, for `reason` and `name`: what it refers to stays known.
    #[must_use]
    pub fn refused(&self, reason: Reason, name: &str) -> Formula {
        let refers = self.nodes.iter().chain(&self.lost).filter(|n| n.is_reference());
        let mut texts = self.texts.clone();
        texts.push(name.into());
        Formula {
            nodes: vec![Node::Not {
                reason,
                name: u32::try_from(self.texts.len()).unwrap_or(u32::MAX),
            }],
            texts,
            lost: refers.copied().collect(),
            clocked: self.clocked,
            elsewhere: self.elsewhere,
            shown: self.shown,
            blocks: Vec::new(),
        }
    }

    /// Whether `SUBTOTAL` leaves out the cell that holds it: it calls `SUBTOTAL` or
    /// `AGGREGATE` itself, wherever.
    #[must_use]
    pub fn is_subtotal(&self) -> bool {
        self.shown
    }

    /// Whether what it comes to is a reference, as far as its text says.
    #[must_use]
    pub fn refers(&self) -> bool {
        let function = |head: u32| match self.nodes.get(head as usize) {
            Some(Node::Choose { function, .. }) => function.name,
            _ => "",
        };
        match self.nodes.last() {
            Some(Node::Call { function, .. }) => {
                matches!(function.kind, Kind::Refer(_)) || matches!(function.name, "INDEX" | "_xlfn.XLOOKUP")
            }
            Some(Node::Chosen { head, .. }) => {
                matches!(function(*head), "IF" | "CHOOSE" | "_xlfn.IFS" | "_xlfn.SWITCH")
            }
            Some(node) => node.is_reference() || matches!(node, Node::Between),
            None => false,
        }
    }

    /// Whether it is a constant alone, signs and percent signs with it.
    #[must_use]
    pub fn constant(&self) -> bool {
        let literal = |node: &Node| {
            matches!(
                node,
                Node::Number(_) | Node::Text(_) | Node::Bool(_) | Node::Error(_) | Node::One(_)
            )
        };
        !self.nodes.is_empty() && self.nodes.iter().all(literal)
    }

    /// Whether a structured reference stands in it.
    #[must_use]
    pub fn structured(&self) -> bool {
        let named = |node: &Node| matches!(node, Node::Named(name) if self.text(*name).contains('['));
        self.nodes.iter().chain(&self.lost).any(named)
    }

    pub(crate) fn text(&self, index: u32) -> Arc<str> {
        self.texts.get(index as usize).cloned().unwrap_or_else(|| "".into())
    }

    /// The bytes it takes, its texts included.
    #[must_use]
    pub fn bytes(&self) -> usize {
        size_of::<Formula>()
            + (self.nodes.capacity() + self.lost.capacity()) * size_of::<Node>()
            + self.blocks.capacity() * 4
            + self
                .texts
                .iter()
                .map(|t| size_of::<Arc<str>>() + 16 + t.len())
                .sum::<usize>()
    }

    /// A formula that is not calculated, for this reason: what a host gives for one it knows
    /// it cannot have calculated (an array formula).
    #[must_use]
    pub fn not(reason: Reason, name: &str) -> Formula {
        Formula {
            nodes: vec![Node::Not { reason, name: 0 }],
            texts: vec![name.into()],
            elsewhere: true,
            ..Formula::default()
        }
    }
}

/// The formulas read so far, each different relative one once.
#[derive(Debug, Default)]
pub struct Formulas {
    known: HashMap<Box<[u8]>, Arc<Formula>, RandomState>,
    bytes: usize,
    // kept between calls for their room
    chars: Vec<char>,
    spans: Vec<Span>,
    key: Vec<u8>,
    /// The last one read in each column, and the rows of the one being read.
    pub(crate) alike: Alike,
    rows: Vec<Row>,
}

impl Formulas {
    /// `text` (as a cell stores it, with or without its `=`) in the cell `at`. A text that
    /// does not read is a formula too: one not calculated, with why.
    pub fn read(&mut self, text: &str, at: Cell) -> Arc<Formula> {
        let text = text.strip_prefix('=').unwrap_or(text);
        if let Some(known) = self.alike.get(text, at) {
            return known;
        }
        self.chars.clear();
        self.chars.extend(text.chars().take(MAX_LENGTH + 1));
        if self.chars.len() > MAX_LENGTH {
            return Arc::new(Formula::not(Reason::Unreadable, "formula_length"));
        }
        if spans(&self.chars, &mut self.spans).is_err() {
            return Arc::new(Formula::not(Reason::Unreadable, "formula"));
        }
        self.key.clear();
        self.rows.clear();
        for span in &self.spans {
            let body = self.chars.get(span.body..span.to).unwrap_or_default();
            let corners = (span.kind == TokenKind::Ref).then(|| corners(body, at)).flatten();
            let plain = if corners.is_some() {
                span.from..span.body
            } else {
                span.from..span.to
            };
            for c in self.chars.get(plain).unwrap_or_default() {
                match u8::try_from(*c) {
                    Ok(byte) if byte.is_ascii() => self.key.push(byte),
                    _ => self.key.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
                }
            }
            if let Some((first, last)) = corners {
                relative_rows(body, span.body, [Some(first), last], &mut self.rows);
                self.key.push(0xFF); // no UTF-8 text holds it
                for axis in [Some(first), last]
                    .into_iter()
                    .flatten()
                    .flat_map(|c| [c.row, c.column])
                {
                    self.key.push(u8::from(axis.fixed));
                    self.key.extend_from_slice(&axis.value.to_le_bytes());
                }
                self.key.push(0xFF);
            }
        }
        let formula = self.known.get(self.key.as_slice()).cloned();
        let formula = formula.unwrap_or_else(|| self.parsed(at));
        self.alike.keep(text, at, &self.rows, &formula);
        formula
    }

    /// The formula in the tokens and the key read last, known from here on.
    fn parsed(&mut self, at: Cell) -> Arc<Formula> {
        let formula = Arc::new(Parser::new(&self.chars, &self.spans, at).formula());
        if self.known.len() >= MAX_KNOWN || self.bytes >= MAX_KNOWN_BYTES {
            self.known.clear();
            self.bytes = 0;
        }
        self.bytes += self.key.len() + formula.bytes();
        self.known.insert(self.key.as_slice().into(), Arc::clone(&formula));
        formula
    }

    /// The bytes of the formulas it knows.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes + self.alike.bytes()
    }

    /// How many different formulas it knows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.known.len()
    }

    /// Whether none was.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }
}

/// A reference's corners (`$D$10:D14`, `A:C`, `3:5`; one for a cell) for a formula at `at`.
fn corners(body: &[char], at: Cell) -> Option<(Corner, Option<Corner>)> {
    let mut sides = body.split(|c| *c == ':');
    let (first, second) = (side(sides.next()?)?, sides.next().map(side));
    let corner = |(column, row): Side, whole: u32| {
        // a whole column's rows and a whole row's columns are the grid's, whatever the cell
        let (column, column_fixed) = column.unwrap_or((whole.min(MAX_COLUMN), true));
        let (row, row_fixed) = row.unwrap_or((whole, true));
        Corner {
            row: Axis::new(row, row_fixed, at.row),
            column: Axis::new(column, column_fixed, at.column),
        }
    };
    Some(match second {
        Some(second) => (corner(first, 1), Some(corner(second?, MAX_ROW))),
        None => (corner(first, 1), None),
    })
}

/// The digits of the rows without `$` of the reference `body`, at `from` in its formula's
/// characters, whose corners are `corners`, put after `out`.
fn relative_rows(body: &[char], from: usize, corners: [Option<Corner>; 2], out: &mut Vec<Row>) {
    let mut at = from;
    for (side, corner) in body.split(|c| *c == ':').zip(corners) {
        let digits = side.iter().rev().take_while(|c| c.is_ascii_digit()).count();
        let to = at + side.len();
        if let Some(row) = corner.map(|c| c.row).filter(|row| digits > 0 && !row.fixed) {
            out.push(Row {
                from: to - digits,
                to,
                offset: row.value,
            });
        }
        at = to + 1;
    }
}

/// A column and a row as written, each with whether `$` keeps it.
type Side = (Option<(u32, bool)>, Option<(u32, bool)>);

fn side(text: &[char]) -> Option<Side> {
    let (first, rest) = dollar(text);
    let letters = rest.iter().take_while(|c| c.is_ascii_alphabetic()).count();
    let (name, rest) = rest.split_at_checked(letters)?;
    let (second, digits) = dollar(rest);
    let column = (letters > 0).then(|| (column_of(name.iter().copied()), first));
    let row = if digits.is_empty() {
        None
    } else {
        let row = u32::try_from(number_of(digits.iter().copied())).ok()?;
        Some((row, if letters > 0 { second } else { first }))
    };
    (column.is_some() || row.is_some()).then_some((column, row))
}

fn dollar(text: &[char]) -> (bool, &[char]) {
    match text {
        ['$', rest @ ..] => (true, rest),
        _ => (false, text),
    }
}

/// Why a text is not a formula.
type Broken = &'static str;

/// How what is being read is calculated.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Of a range, one cell where a value is needed.
    Plain,
    /// Operators for each element, value functions as in `Plain`: what a function over many
    /// values (`MAX`) is given inside `Arrays`.
    Operators,
    /// Operators and functions for each element: an argument of `SUMPRODUCT`.
    Arrays,
}

impl Mode {
    /// That of an argument, inside a function read in this one.
    fn within(self, argument: In) -> Mode {
        match argument {
            In::Array => Mode::Arrays,
            In::Whole if self != Mode::Plain => Mode::Operators,
            In::Each | In::Made if self == Mode::Arrays => Mode::Arrays,
            _ => Mode::Plain,
        }
    }
}

struct Parser<'t> {
    chars: &'t [char],
    spans: &'t [Span],
    next: usize,
    at: Cell,
    depth: usize,
    mode: Mode,
    out: Formula,
}

/// What an operator's text is, and how tightly it binds (`^` tightest).
const OPERATORS: [(&str, Operator, u8); 12] = [
    ("<=", Operator::LessEqual, 1),
    (">=", Operator::GreaterEqual, 1),
    ("<>", Operator::NotEqual, 1),
    ("=", Operator::Equal, 1),
    ("<", Operator::Less, 1),
    (">", Operator::Greater, 1),
    ("&", Operator::Join, 2),
    ("+", Operator::Add, 3),
    ("-", Operator::Subtract, 3),
    ("*", Operator::Multiply, 4),
    ("/", Operator::Divide, 4),
    ("^", Operator::Power, 5),
];

impl<'t> Parser<'t> {
    fn new(chars: &'t [char], spans: &'t [Span], at: Cell) -> Parser<'t> {
        let out = Formula::default();
        Parser {
            chars,
            spans,
            next: 0,
            at,
            depth: 0,
            mode: Mode::Plain,
            out,
        }
    }

    fn formula(mut self) -> Formula {
        let read = self.expression(1).and_then(|()| {
            self.spaces();
            if self.next == self.spans.len() {
                Ok(())
            } else {
                Err("formula")
            }
        });
        if let Err(name) = read {
            return Formula::not(Reason::Unreadable, name);
        }
        // parentheses leave a `Same` behind, so the last node is an outer operation
        if let Some(Node::Two { last, .. }) = self.out.nodes.last_mut() {
            *last = true;
        }
        self.out.nodes.shrink_to_fit();
        self.out
    }

    fn piece(&self, span: &Span) -> &'t [char] {
        self.chars.get(span.from..span.to).unwrap_or_default()
    }

    /// The next token's one character, where it is other text.
    fn mark(&self) -> Option<char> {
        let span = self.spans.get(self.next).filter(|s| s.kind == TokenKind::Other)?;
        match self.piece(span) {
            [one] => Some(*one),
            _ => None,
        }
    }

    fn take(&mut self, mark: char) -> bool {
        let found = self.mark() == Some(mark);
        self.next += usize::from(found);
        found
    }

    fn spaces(&mut self) -> bool {
        let from = self.next;
        while self.mark().is_some_and(|c| " \t\r\n\u{a0}".contains(c)) {
            self.next += 1;
        }
        self.next > from
    }

    fn keep(&mut self, text: &str) -> u32 {
        self.out.texts.push(text.into());
        u32::try_from(self.out.texts.len() - 1).unwrap_or(u32::MAX)
    }

    fn push(&mut self, node: Node) {
        self.out.nodes.push(node);
    }

    /// An operation over the `count` operands before it.
    fn operation(&mut self, count: u8, node: Node) {
        if self.mode != Mode::Plain {
            self.push(Node::Map(count));
        }
        self.push(node);
    }

    fn here(&self) -> u32 {
        u32::try_from(self.out.nodes.len()).unwrap_or(u32::MAX)
    }

    /// The operand written since `from` is a part this crate does not have.
    fn unsupported(&mut self, from: usize, feature: &str) {
        self.lose(from);
        let node = self.not(Reason::Unsupported, feature);
        self.push(node);
    }

    /// The nodes since `from` taken out, their references kept.
    fn lose(&mut self, from: usize) {
        let lost = self.out.nodes.drain(from.min(self.out.nodes.len())..);
        self.out.lost.extend(lost.filter(Node::is_reference));
    }

    /// Whether the references at two nodes are of as many rows and columns, as far as the text
    /// says: two columns of one table are (`Sales[Item]`, `Sales[Qty]`).
    fn of_one_size(&self, one: u32, two: u32) -> bool {
        let node = |at: u32| self.out.nodes.get(at as usize).copied();
        let size = |node| {
            let (first, last) = match node {
                Node::Cell { at, .. } => (at, at),
                Node::Area { first, last, .. } => (first, last),
                _ => return None,
            };
            let area = area(first.on(0, self.at), last.on(0, self.at));
            Some((area.last.row - area.first.row, area.last.column - area.first.column))
        };
        match (node(one), node(two)) {
            (Some(Node::Named(a)), Some(Node::Named(b))) => {
                let (a, b) = (self.out.text(a), self.out.text(b));
                let table = |text| str::split_once(text, '[').filter(|(_, column)| !column.contains(['[', '#', '@']));
                table(&a)
                    .zip(table(&b))
                    .is_some_and(|((a, _), (b, _))| a.eq_ignore_ascii_case(b))
            }
            (Some(a), Some(b)) => size(a).is_some_and(|a| size(b) == Some(a)),
            _ => false,
        }
    }

    fn not(&mut self, reason: Reason, name: &str) -> Node {
        Node::Not {
            reason,
            name: self.keep(name),
        }
    }

    fn operator(&mut self) -> Option<(Operator, u8, usize)> {
        let first = self.mark()?;
        let pair = match self.chars.get(self.spans.get(self.next)?.to) {
            Some(second) => String::from_iter([first, *second]),
            None => first.into(),
        };
        let found = OPERATORS.iter().find(|(text, _, _)| pair.starts_with(text))?;
        Some((found.1, found.2, found.0.len()))
    }

    /// Operands joined by operators binding at least as tightly as `least`, from the left.
    fn expression(&mut self, least: u8) -> Result<(), Broken> {
        self.unary()?;
        loop {
            self.spaces();
            let Some((operator, binds, tokens)) = self.operator().filter(|(_, b, _)| *b >= least) else {
                return Ok(());
            };
            self.next += tokens;
            self.expression(binds + 1)?;
            self.operation(2, Node::Two { operator, last: false });
        }
    }

    /// Signs, an operand and percent signs.
    fn unary(&mut self) -> Result<(), Broken> {
        let mut signs = Vec::new();
        let mut implicit = false;
        let from = self.out.nodes.len();
        loop {
            self.spaces();
            match self.mark() {
                Some('-') => signs.push(Operator::Negate),
                Some('+') => signs.push(Operator::Same),
                Some('@') => implicit = true,
                _ => break,
            }
            self.next += 1;
        }
        self.reference()?;
        if implicit {
            self.unsupported(from, "implicit_intersection_operator");
        }
        for sign in signs.into_iter().rev() {
            self.operation(1, Node::One(sign));
        }
        loop {
            self.spaces();
            if !self.take('%') {
                return Ok(());
            }
            self.operation(1, Node::One(Operator::Percent));
        }
    }

    /// An operand and the reference operators after it, of which this crate has `:`.
    fn reference(&mut self) -> Result<(), Broken> {
        let from = self.out.nodes.len();
        self.operand()?;
        loop {
            let (back, spaced) = (self.next, self.spaces());
            let ranges = self.mark() == Some(':');
            let feature = match self.spans.get(self.next) {
                Some(_) if self.take('#') => {
                    self.unsupported(from, "spill");
                    continue;
                }
                Some(_) if self.take(':') => "",
                Some(span) if spaced && (span.kind != TokenKind::Other || self.mark() == Some('(')) => "intersection",
                _ => {
                    self.next = back;
                    return Ok(());
                }
            };
            self.spaces();
            self.operand()?;
            if ranges {
                self.out.elsewhere = true; // the cells between the two
                self.push(Node::Between);
            } else {
                self.unsupported(from, feature);
            }
        }
    }

    fn operand(&mut self) -> Result<(), Broken> {
        let span = *self.spans.get(self.next).ok_or("formula")?;
        let piece = self.piece(&span);
        let text = || piece.iter().collect::<String>();
        self.next += 1;
        let node = match span.kind {
            TokenKind::Number => Node::Number(number::read(&text()).ok_or("number")?),
            TokenKind::String => {
                let inner = piece.get(1..piece.len().saturating_sub(1)).unwrap_or_default();
                let inner = inner.iter().collect::<String>().replace("\"\"", "\"");
                Node::Text(self.keep(&inner))
            }
            TokenKind::Error => match ExcelError::from_code(&text()) {
                Some(error) => Node::Error(error),
                None => self.not(Reason::Unsupported, &text()),
            },
            TokenKind::Name | TokenKind::Structured => match crate::text::logical(&text()) {
                Some(logical) => Node::Bool(logical),
                None => Node::Named(self.keep(&text())),
            },
            TokenKind::Ref => self.cells(&span)?,
            TokenKind::Function => return self.function(&text()),
            TokenKind::Other => match piece {
                ['('] => return self.parenthesis(),
                ['{'] => return self.array(),
                // another workbook's name (`[1]!Rate`)
                ['[', book @ ..] => {
                    self.out.elsewhere |= book.starts_with(&['0', ']']); // `[0]`: this one's
                    self.next += 1;
                    self.not(Reason::Unsupported, "external_name")
                }
                // a sheet's own name (`Stock!Rate`), or what a deleted sheet left
                [_, .., '!'] => {
                    let after = *self.spans.get(self.next).ok_or("formula")?;
                    self.next += 1;
                    match after.kind {
                        TokenKind::Name => {
                            let name = text() + &self.piece(&after).iter().collect::<String>();
                            Node::Named(self.keep(&name))
                        }
                        TokenKind::Error => Node::Error(ExcelError::Reference),
                        _ => return Err("formula"),
                    }
                }
                _ => return Err("formula"),
            },
        };
        self.push(node);
        Ok(())
    }

    fn cells(&mut self, span: &Span) -> Result<Node, Broken> {
        let body = self.chars.get(span.body..span.to).unwrap_or_default();
        let (first, last) = corners(body, self.at).ok_or("formula")?;
        let sheet = (span.body > span.from).then(|| {
            let prefix = self.chars.get(span.from..span.body - 1).unwrap_or_default();
            self.keep(&prefix.iter().collect::<String>())
        });
        Ok(match last {
            Some(last) => Node::Area { sheet, first, last },
            None => Node::Cell { sheet, at: first },
        })
    }

    fn deeper(&mut self) -> Result<(), Broken> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            Err("depth")
        } else {
            Ok(())
        }
    }

    /// What `(` opened: an operand, or a union of them.
    fn parenthesis(&mut self) -> Result<(), Broken> {
        self.deeper()?;
        let from = self.out.nodes.len();
        self.expression(1)?;
        let mut union = false;
        while self.take(',') {
            self.expression(1)?;
            union = true;
        }
        if union {
            self.unsupported(from, "union");
        }
        // an operation in parentheses is not the formula's last; a reference stays one
        if let Some(Node::Two { .. }) = self.out.nodes.last().filter(|_| self.mode == Mode::Plain) {
            self.push(Node::One(Operator::Same));
        }
        self.depth -= 1;
        if self.take(')') {
            Ok(())
        } else {
            Err("formula")
        }
    }

    /// An array constant, to its `}`.
    fn array(&mut self) -> Result<(), Broken> {
        while !self.take('}') {
            if self.next >= self.spans.len() {
                return Err("formula");
            }
            self.next += 1;
        }
        self.unsupported(self.out.nodes.len(), "array");
        Ok(())
    }

    fn function(&mut self, name: &str) -> Result<(), Broken> {
        self.deeper()?;
        self.spaces();
        self.next += 1; // its parenthesis: the lexer saw it
        let from = self.out.nodes.len();
        let mode = self.mode;
        let function = functions::find(name, mode != Mode::Plain);
        self.out.clocked |= function.is_some_and(|f| matches!(f.name, "TODAY" | "NOW"));
        // of references many may come (not calculated): never one cell of a range
        let refers = function.is_some_and(|f| matches!(f.kind, Kind::Refer(_)));
        self.out.elsewhere |= refers;
        let chooses = function.is_some_and(|f| matches!(f.kind, Kind::Choose(_)));
        let head = self.here();
        if chooses {
            self.push(Node::Missing); // its place
        }
        let mut starts = Vec::new();
        self.spaces();
        let mut more = !self.take(')');
        while more {
            let index = u8::try_from(starts.len()).unwrap_or(u8::MAX);
            self.mode = function.map_or(mode, |f| match (f.within)(index) {
                In::Each if refers && mode != Mode::Plain => Mode::Arrays,
                within => mode.within(within),
            });
            starts.push(self.here());
            self.spaces();
            if matches!(self.mark(), Some(',' | ')')) {
                self.push(Node::Missing);
            } else {
                self.expression(1)?;
            }
            if chooses {
                self.push(Node::Chosen { head, index });
            }
            more = self.take(',');
            if !more && !self.take(')') {
                return Err("formula");
            }
        }
        self.depth -= 1;
        self.mode = mode;
        self.out.shown |= SHOWN.iter().any(|f| f.eq_ignore_ascii_case(name));
        let Some(function) = function else {
            self.lose(from);
            let node = self.not(Reason::UnknownFunction, name);
            self.push(node);
            return Ok(());
        };
        let count = u8::try_from(starts.len())
            .ok()
            .filter(|n| (function.least..=function.most).contains(n));
        let count = count.ok_or("arguments")?;
        if let ("SUMIF" | "AVERAGEIF", [range, _, sum]) = (function.name, starts.as_slice()) {
            self.out.elsewhere |= !self.of_one_size(*range, *sum); // as many cells as the first has
        }
        if let ("LOOKUP", [_, looked, given]) = (function.name, starts.as_slice()) {
            self.out.elsewhere |= !self.of_one_size(*looked, *given); // read on past its end
        }
        if chooses {
            let first = u32::try_from(self.out.blocks.len()).unwrap_or(u32::MAX);
            self.out.blocks.extend(starts);
            self.out.blocks.push(self.here());
            if let Some(place) = self.out.nodes.get_mut(from) {
                *place = Node::Choose { function, count, first };
            }
        } else {
            let mapped = (0..count).any(|index| match (function.within)(index) {
                In::Each if refers => mode != Mode::Plain,
                In::Each | In::Made => mode == Mode::Arrays,
                In::Range => mode != Mode::Plain,
                In::Whole | In::Array | In::Plain => false,
            });
            if mapped {
                self.push(Node::Map(count));
            }
            self.push(Node::Call { function, count });
        }
        Ok(())
    }
}
