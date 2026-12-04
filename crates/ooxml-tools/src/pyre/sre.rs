//! Owns: whether Python's `re.compile` refuses a pattern, and where ([`python_error`]): a
//! port of CPython 3.12's pattern parser (`re._parser`: its tokenizer, `_parse_sub`,
//! `_parse`, `_escape`, `_class_escape`, `_parse_flags`, the group state) for its refusals
//! alone, each at the position `re.error.pos` gives, and of the compiler's one refusal a
//! pattern can reach (`re._compiler`: a look-behind whose width is not fixed, which has no
//! position). The parse is the whole pattern's, as Python's is: a refusal is found wherever
//! it is, whatever construct the translation ([`super::translate`]) stops at before it.
//!
//! Must not: say Python refuses a pattern it compiles, nor give another position than
//! Python's; where it cannot tell (a `\N{...}` name, which needs Unicode's name list; a
//! repeat count past `re`'s limit, which raises `OverflowError`, not `re.error`; flags
//! `fix_flags` refuses with `ValueError`) it says so ([`Verdict::Unknown`]).

use super::identifier::{CONTINUE, START};

/// What Python's `re.compile` does with a pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// It compiles it (as far as the parser and the compiler's checks go).
    Compiles,
    /// It raises `re.error`, at this position (`None`: the error has none, as the
    /// compiler's look-behind refusal).
    Refuses(Option<usize>),
    /// Not told here (see the module's notes).
    Unknown,
}

/// What Python's `re.compile(pattern)` does with `pattern` (a `str`, no flags).
pub(crate) fn python_error(pattern: &str) -> Verdict {
    let mut source = match Tokenizer::new(pattern) {
        Ok(source) => source,
        Err(stop) => return stop.verdict(),
    };
    let mut state = State::default();
    let parsed = (|| -> Result<Sub, Stop> {
        let sub = parse_sub(&mut source, &mut state, false, 0)?;
        if source.next.is_some() {
            return Err(source.error(0)); // unbalanced parenthesis
        }
        if let Some(at) = state
            .grouprefpos
            .iter()
            .filter(|(g, _)| *g >= state.groups())
            .map(|(_, at)| *at)
            .next()
        {
            return Err(Stop::Error(Some(at))); // invalid group reference
        }
        Ok(sub)
    })();
    match parsed {
        Err(stop) => stop.verdict(),
        Ok(sub) => {
            if sub.lookbehind_fixed(&state) {
                Verdict::Compiles
            } else {
                Verdict::Refuses(None)
            }
        }
    }
}

/// `re._constants.MAXREPEAT`, `MAXGROUPS`; `re._parser.MAXWIDTH`; `_sre.MAXCODE`.
const MAXREPEAT: u128 = 1_073_741_823;
const MAXGROUPS: usize = 1_073_741_823;
const MAXWIDTH: u128 = 1 << 64;
const MAXCODE: u128 = (1 << 32) - 1;

const SPECIAL: &str = ".\\[{()*+?^$|";
const REPEAT: &str = "*+?{";
const FLAGS: &str = "iLmsxatu";
const WHITESPACE: &str = " \t\n\r\u{b}\u{c}";

/// Flags as `re` numbers them (those the parser reads).
const VERBOSE: u32 = 64;
const ASCII: u32 = 256;
const LOCALE: u32 = 4;
const UNICODE: u32 = 32;
const TEMPLATE: u32 = 1;
const TYPE_FLAGS: u32 = ASCII | LOCALE | UNICODE;
const GLOBAL_FLAGS: u32 = TEMPLATE;

fn flag(c: char) -> u32 {
    match c {
        'i' => 2,
        'L' => LOCALE,
        'm' => 8,
        's' => 16,
        'x' => VERBOSE,
        'a' => ASCII,
        't' => TEMPLATE,
        'u' => UNICODE,
        _ => 0,
    }
}

/// Why the parse stopped.
#[derive(Debug, Clone, Copy)]
enum Stop {
    /// `re.error` at this position.
    Error(Option<usize>),
    /// Something this port does not tell (see the module's notes).
    Unknown,
}

impl Stop {
    fn verdict(self) -> Verdict {
        match self {
            Stop::Error(at) => Verdict::Refuses(at),
            Stop::Unknown => Verdict::Unknown,
        }
    }
}

/// A token: one character, or a backslash and the one after it.
type Token = String;

/// `re._parser.Tokenizer`, positions in characters.
struct Tokenizer {
    chars: Vec<char>,
    index: usize,
    next: Option<Token>,
}

impl Tokenizer {
    fn new(pattern: &str) -> Result<Tokenizer, Stop> {
        let mut t = Tokenizer {
            chars: pattern.chars().collect(),
            index: 0,
            next: None,
        };
        t.advance()?;
        Ok(t)
    }

    fn advance(&mut self) -> Result<(), Stop> {
        let mut index = self.index;
        let Some(&c) = self.chars.get(index) else {
            self.next = None;
            return Ok(());
        };
        let mut token = c.to_string();
        if c == '\\' {
            index += 1;
            match self.chars.get(index) {
                Some(&d) => token.push(d),
                // "bad escape (end of pattern)"
                None => return Err(Stop::Error(Some(self.chars.len() - 1))),
            }
        }
        self.index = index + 1;
        self.next = Some(token);
        Ok(())
    }

    fn next_is(&self, text: &str) -> bool {
        self.next.as_deref() == Some(text)
    }

    fn next_in(&self, set: &str) -> bool {
        self.next.as_deref().is_some_and(|t| is_in(t, set))
    }

    fn matches(&mut self, text: &str) -> Result<bool, Stop> {
        if self.next_is(text) {
            self.advance()?;
            return Ok(true);
        }
        Ok(false)
    }

    fn get(&mut self) -> Result<Option<Token>, Stop> {
        let this = self.next.clone();
        self.advance()?;
        Ok(this)
    }

    fn getwhile(&mut self, n: usize, set: &str) -> Result<String, Stop> {
        let mut out = String::new();
        for _ in 0..n {
            match &self.next {
                Some(c) if is_in(c, set) => {
                    out.push_str(c);
                    self.advance()?;
                }
                _ => break,
            }
        }
        Ok(out)
    }

    /// `getuntil`: the name up to `terminator` (as tokens).
    fn getuntil(&mut self, terminator: &str) -> Result<String, Stop> {
        let mut result = String::new();
        loop {
            let c = self.next.clone();
            self.advance()?;
            match c {
                None => {
                    let n = result.chars().count();
                    return Err(self.error(n)); // "missing ..." / unterminated name
                }
                Some(c) if c == terminator => {
                    if result.is_empty() {
                        return Err(self.error(1));
                    }
                    break;
                }
                Some(c) => result.push_str(&c),
            }
        }
        Ok(result)
    }

    fn tell(&self) -> usize {
        self.index - self.next.as_ref().map_or(0, |t| t.chars().count())
    }

    fn seek(&mut self, index: usize) -> Result<(), Stop> {
        self.index = index;
        self.advance()
    }

    fn error(&self, offset: usize) -> Stop {
        Stop::Error(Some(self.tell().saturating_sub(offset)))
    }

    fn checkgroupname(&self, name: &str, offset: usize) -> Result<(), Stop> {
        if is_identifier(name) {
            Ok(())
        } else {
            Err(self.error(name.chars().count() + offset))
        }
    }
}

/// Whether the one-character `token` is in `set` (a two-character one never is).
fn is_in(token: &str, set: &str) -> bool {
    let mut chars = token.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => set.contains(c),
        _ => false,
    }
}

fn len(text: &str) -> usize {
    text.chars().count()
}

fn within(c: char, ranges: &[(u32, u32)]) -> bool {
    let code = u32::from(c);
    ranges
        .binary_search_by(|&(a, b)| {
            if b < code {
                std::cmp::Ordering::Less
            } else if a > code {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

/// Python's `str.isidentifier`.
fn is_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| within(c, START)) && chars.all(|c| within(c, CONTINUE))
}

/// `re._parser.State`: the groups, their widths once closed, the look-behind being read.
#[derive(Default)]
struct State {
    flags: u32,
    /// Group names and their numbers.
    groupdict: Vec<(String, usize)>,
    /// Each group's width once closed, from group 1 (group 0 is always there).
    groupwidths: Vec<Option<(u128, u128)>>,
    lookbehindgroups: Option<usize>,
    /// The position of each numbered conditional reference, first seen.
    grouprefpos: Vec<(usize, usize)>,
}

impl State {
    fn groups(&self) -> usize {
        self.groupwidths.len() + 1
    }

    fn checkgroup(&self, gid: usize) -> bool {
        gid >= 1 && gid < self.groups() && self.groupwidths.get(gid - 1).is_some_and(Option::is_some)
    }

    fn checklookbehindgroup(&self, gid: usize, source: &Tokenizer) -> Result<(), Stop> {
        if let Some(first) = self.lookbehindgroups {
            if !self.checkgroup(gid) || gid >= first {
                return Err(source.error(0));
            }
        }
        Ok(())
    }

    fn width_of(&self, gid: usize) -> (u128, u128) {
        self.groupwidths
            .get(gid.wrapping_sub(1))
            .copied()
            .flatten()
            .unwrap_or((0, 0))
    }
}

/// One item of a subpattern, as far as the refusals and widths need it.
#[derive(Debug, Clone)]
enum Item {
    /// A character, a class, `.`.
    Unit,
    /// `^`, `$`, `\A`, `\Z`, `\b`, `\B`.
    At,
    Repeat {
        min: u128,
        max: u128,
        body: Sub,
    },
    /// A group (capturing or not, with flags or atomic).
    Group(Sub),
    Assert {
        behind: bool,
        body: Sub,
    },
    GroupRef(usize),
    GroupRefExists {
        yes: Sub,
        no: Option<Sub>,
    },
}

/// A subpattern: a sequence, or the branches of an alternation.
#[derive(Debug, Clone)]
enum Sub {
    Seq(Vec<Item>),
    Branch(Vec<Sub>),
}

impl Sub {
    fn width(&self, state: &State) -> (u128, u128) {
        match self {
            Sub::Branch(items) => {
                let (mut i, mut j) = (MAXWIDTH, 0);
                for item in items {
                    let (l, h) = item.width(state);
                    i = i.min(l);
                    j = j.max(h);
                }
                (i.min(MAXWIDTH), j.min(MAXWIDTH))
            }
            Sub::Seq(items) => {
                let (mut lo, mut hi): (u128, u128) = (0, 0);
                for item in items {
                    let (i, j) = match item {
                        Item::Unit => (1, 1),
                        Item::At | Item::Assert { .. } => (0, 0),
                        Item::Group(sub) => sub.width(state),
                        Item::GroupRef(gid) => state.width_of(*gid),
                        Item::GroupRefExists { yes, no } => {
                            let (mut i, mut j) = yes.width(state);
                            match no {
                                Some(no) => {
                                    let (l, h) = no.width(state);
                                    i = i.min(l);
                                    j = j.max(h);
                                }
                                None => i = 0,
                            }
                            (i, j)
                        }
                        Item::Repeat { min, max, body } => {
                            let (i, j) = body.width(state);
                            lo = lo.saturating_add(i.saturating_mul(*min));
                            if *max == MAXREPEAT && j > 0 {
                                hi = MAXWIDTH;
                            } else {
                                hi = hi.saturating_add(j.saturating_mul(*max));
                            }
                            continue;
                        }
                    };
                    lo = lo.saturating_add(i);
                    hi = hi.saturating_add(j);
                }
                (lo.min(MAXWIDTH), hi.min(MAXWIDTH))
            }
        }
    }

    /// Whether every look-behind in it has a fixed width the compiler takes.
    fn lookbehind_fixed(&self, state: &State) -> bool {
        match self {
            Sub::Branch(items) => items.iter().all(|s| s.lookbehind_fixed(state)),
            Sub::Seq(items) => items.iter().all(|item| match item {
                Item::Unit | Item::At | Item::GroupRef(_) => true,
                Item::Group(sub) | Item::Repeat { body: sub, .. } => sub.lookbehind_fixed(state),
                Item::Assert { behind, body } => {
                    let fixed = !behind || {
                        let (lo, hi) = body.width(state);
                        lo <= MAXCODE && lo == hi
                    };
                    fixed && body.lookbehind_fixed(state)
                }
                Item::GroupRefExists { yes, no } => {
                    yes.lookbehind_fixed(state) && no.as_ref().is_none_or(|n| n.lookbehind_fixed(state))
                }
            }),
        }
    }
}

/// `_parse_sub`: branches separated by `|`.
fn parse_sub(source: &mut Tokenizer, state: &mut State, verbose: bool, nested: usize) -> Result<Sub, Stop> {
    let mut items = Vec::new();
    let mut verbose = verbose;
    loop {
        let first = nested == 0 && items.is_empty();
        items.push(parse(source, state, verbose, nested + 1, first)?);
        if !source.matches("|")? {
            break;
        }
        if nested == 0 {
            verbose = state.flags & VERBOSE != 0;
        }
    }
    if items.len() == 1 {
        return Ok(items.pop().unwrap_or(Sub::Seq(Vec::new())));
    }
    Ok(Sub::Branch(items))
}

/// `_parse`: one branch.
fn parse(source: &mut Tokenizer, state: &mut State, verbose: bool, nested: usize, first: bool) -> Result<Sub, Stop> {
    let mut items: Vec<Item> = Vec::new();
    let mut verbose = verbose;
    while let Some(this) = source.next.clone() {
        if this == "|" || this == ")" {
            break;
        }
        source.get()?;
        if verbose && skipped(source, &this)? {
            continue;
        }
        if this.starts_with('\\') {
            items.push(escape(source, &this, state)?);
        } else if !is_in(&this, SPECIAL) || this == "." {
            items.push(Item::Unit);
        } else if this == "[" {
            class(source)?;
            items.push(Item::Unit);
        } else if is_in(&this, REPEAT) {
            repeat(source, &mut items, &this)?;
        } else if this == "(" {
            let mut group = Group {
                source,
                state,
                verbose,
                nested,
            };
            match group.open(first && items.is_empty())? {
                Opened::Item(item) => items.push(item),
                Opened::Nothing => {}
                Opened::GlobalFlags => verbose = group.state.flags & VERBOSE != 0,
            }
        } else {
            items.push(Item::At); // ^ and $
        }
    }
    Ok(Sub::Seq(items))
}

/// Whether `this`, in a verbose pattern, is white space or starts a comment (skipped to
/// its line's end).
fn skipped(source: &mut Tokenizer, this: &str) -> Result<bool, Stop> {
    if is_in(this, WHITESPACE) {
        return Ok(true);
    }
    if this != "#" {
        return Ok(false);
    }
    while let Some(c) = source.get()? {
        if c == "\n" {
            break;
        }
    }
    Ok(true)
}

/// A repeat (`this` one of `*+?{`) of the last item, or `{` as itself.
fn repeat(source: &mut Tokenizer, items: &mut Vec<Item>, this: &str) -> Result<(), Stop> {
    let here = source.tell();
    let (min, max) = match this {
        "?" => (0, 1),
        "*" => (0, MAXREPEAT),
        "+" => (1, MAXREPEAT),
        _ => match braces(source, here)? {
            Some(counts) => counts,
            None => {
                items.push(Item::Unit);
                return Ok(());
            }
        },
    };
    let offset = source.tell() - here + len(this);
    match items.last() {
        // nothing to repeat; multiple repeat
        None | Some(Item::At | Item::Repeat { .. }) => return Err(source.error(offset)),
        _ => {}
    }
    let body = match items.pop() {
        Some(Item::Group(sub)) => sub,
        Some(other) => Sub::Seq(vec![other]),
        None => Sub::Seq(Vec::new()),
    };
    if !source.matches("?")? {
        source.matches("+")?;
    }
    items.push(Item::Repeat { min, max, body });
    Ok(())
}

/// The counts of a `{m,n}` after its `{` (read from `here`), or `None` where `{` is itself
/// (the reading put back).
fn braces(source: &mut Tokenizer, here: usize) -> Result<Option<(u128, u128)>, Stop> {
    if source.next_is("}") {
        return Ok(None);
    }
    let (mut lo, mut hi) = (String::new(), String::new());
    while source.next_in("0123456789") {
        lo.push_str(&source.get()?.unwrap_or_default());
    }
    if source.matches(",")? {
        while source.next_in("0123456789") {
            hi.push_str(&source.get()?.unwrap_or_default());
        }
    } else {
        hi.clone_from(&lo);
    }
    if !source.matches("}")? {
        source.seek(here)?;
        return Ok(None);
    }
    let mut min = 0;
    let mut max = MAXREPEAT;
    if !lo.is_empty() {
        min = lo.parse::<u128>().unwrap_or(u128::MAX);
        if min >= MAXREPEAT {
            return Err(Stop::Unknown); // OverflowError
        }
    }
    if !hi.is_empty() {
        max = hi.parse::<u128>().unwrap_or(u128::MAX);
        if max >= MAXREPEAT {
            return Err(Stop::Unknown); // OverflowError
        }
        if max < min {
            return Err(source.error(source.tell() - here)); // min repeat greater than max
        }
    }
    Ok(Some((min, max)))
}

/// What a `(` opened.
enum Opened {
    Item(Item),
    /// A comment.
    Nothing,
    /// Flags for the whole pattern, at its start.
    GlobalFlags,
}

/// A group being read: the `(` taken.
struct Group<'p> {
    source: &'p mut Tokenizer,
    state: &'p mut State,
    verbose: bool,
    nested: usize,
}

/// How a group's content is read.
struct Content {
    capture: bool,
    name: Option<String>,
    add_flags: u32,
    del_flags: u32,
}

impl Group<'_> {
    /// The group after its `(`; `at_start`: nothing before it in the pattern's first branch.
    fn open(&mut self, at_start: bool) -> Result<Opened, Stop> {
        let start = self.source.tell() - 1;
        let mut content = Content {
            capture: true,
            name: None,
            add_flags: 0,
            del_flags: 0,
        };
        if self.source.matches("?")? {
            match self.extension(start, at_start)? {
                Ok(found) => content = found,
                Err(opened) => return Ok(opened),
            }
        }
        let group = if content.capture {
            let gid = self.state.groups();
            self.state.groupwidths.push(None);
            if let Some(found) = &content.name {
                if self.state.groupdict.iter().any(|(n, _)| n == found) {
                    return Err(self.source.error(len(found) + 1)); // redefinition
                }
                self.state.groupdict.push((found.clone(), gid));
            }
            Some(gid)
        } else {
            None
        };
        let verbose = (self.verbose || content.add_flags & VERBOSE != 0) && content.del_flags & VERBOSE == 0;
        let body = parse_sub(self.source, self.state, verbose, self.nested + 1)?;
        if !self.source.matches(")")? {
            return Err(self.source.error(self.source.tell() - start)); // unterminated subpattern
        }
        if let Some(gid) = group {
            let width = body.width(self.state);
            if let Some(slot) = self.state.groupwidths.get_mut(gid - 1) {
                *slot = Some(width);
            }
        }
        Ok(Opened::Item(Item::Group(body)))
    }

    /// What follows `(?`: the content of a group still to read, or what it opened whole.
    fn extension(&mut self, start: usize, at_start: bool) -> Result<Result<Content, Opened>, Stop> {
        let mut content = Content {
            capture: false,
            name: None,
            add_flags: 0,
            del_flags: 0,
        };
        let Some(char) = self.source.get()? else {
            return Err(self.source.error(0)); // unexpected end of pattern
        };
        match char.as_str() {
            "P" => return self.named(),
            ":" | ">" => {}
            "#" => {
                loop {
                    if self.source.next.is_none() {
                        return Err(self.source.error(self.source.tell() - start));
                    }
                    if self.source.get()?.as_deref() == Some(")") {
                        break;
                    }
                }
                return Ok(Err(Opened::Nothing));
            }
            "=" | "!" | "<" => return self.assertion(&char, start).map(Err),
            "(" => return self.conditional(start).map(Err),
            _ if is_in(&char, FLAGS) || char == "-" => match parse_flags(self.source, self.state, &char)? {
                None => {
                    if !at_start {
                        return Err(self.source.error(self.source.tell() - start));
                        // global flags
                    }
                    return Ok(Err(Opened::GlobalFlags));
                }
                Some((add, del)) => {
                    content.add_flags = add;
                    content.del_flags = del;
                }
            },
            _ => return Err(self.source.error(len(&char) + 1)), // unknown extension
        }
        Ok(Ok(content))
    }

    /// `(?P<name>`, `(?P=name)` or a refusal.
    fn named(&mut self) -> Result<Result<Content, Opened>, Stop> {
        if self.source.matches("<")? {
            let found = self.source.getuntil(">")?;
            self.source.checkgroupname(&found, 1)?;
            return Ok(Ok(Content {
                capture: true,
                name: Some(found),
                add_flags: 0,
                del_flags: 0,
            }));
        }
        if self.source.matches("=")? {
            let found = self.source.getuntil(")")?;
            self.source.checkgroupname(&found, 1)?;
            let offset = len(&found) + 1;
            let gid = self.state.groupdict.iter().find(|(n, _)| *n == found).map(|(_, g)| *g);
            let Some(gid) = gid else {
                return Err(self.source.error(offset)); // unknown group name
            };
            if !self.state.checkgroup(gid) {
                return Err(self.source.error(offset)); // cannot refer to an open group
            }
            self.state.checklookbehindgroup(gid, self.source)?;
            return Ok(Err(Opened::Item(Item::GroupRef(gid))));
        }
        let Some(char) = self.source.get()? else {
            return Err(self.source.error(0));
        };
        Err(self.source.error(len(&char) + 2)) // unknown extension ?P.
    }

    /// A look-ahead or look-behind after its `(?` and `char`.
    fn assertion(&mut self, char: &str, start: usize) -> Result<Opened, Stop> {
        let mut behind = false;
        let mut outer = None;
        if char == "<" {
            let Some(that) = self.source.get()? else {
                return Err(self.source.error(0));
            };
            if !is_in(&that, "=!") {
                return Err(self.source.error(len(&that) + 2)); // unknown extension ?<.
            }
            behind = true;
            outer = Some(self.state.lookbehindgroups);
            if self.state.lookbehindgroups.is_none() {
                self.state.lookbehindgroups = Some(self.state.groups());
            }
        }
        let body = parse_sub(self.source, self.state, self.verbose, self.nested + 1)?;
        if behind && outer == Some(None) {
            self.state.lookbehindgroups = None;
        }
        if !self.source.matches(")")? {
            return Err(self.source.error(self.source.tell() - start));
        }
        Ok(Opened::Item(Item::Assert { behind, body }))
    }

    /// `(?(group)yes|no)` after its `(?(`.
    fn conditional(&mut self, start: usize) -> Result<Opened, Stop> {
        let condname = self.source.getuntil(")")?;
        let offset = len(&condname) + 1;
        let condgroup = if condname.chars().all(|c| c.is_ascii_digit()) {
            let number = condname.parse::<usize>().unwrap_or(usize::MAX);
            if number == 0 || number >= MAXGROUPS {
                return Err(self.source.error(offset)); // bad group number; invalid reference
            }
            if !self.state.grouprefpos.iter().any(|(g, _)| *g == number) {
                self.state.grouprefpos.push((number, self.source.tell() - offset));
            }
            number
        } else {
            self.source.checkgroupname(&condname, 1)?;
            match self.state.groupdict.iter().find(|(n, _)| *n == condname) {
                Some((_, g)) => *g,
                None => return Err(self.source.error(offset)), // unknown group name
            }
        };
        self.state.checklookbehindgroup(condgroup, self.source)?;
        let yes = parse(self.source, self.state, self.verbose, self.nested + 1, false)?;
        let no = if self.source.matches("|")? {
            let no = parse(self.source, self.state, self.verbose, self.nested + 1, false)?;
            if self.source.next_is("|") {
                return Err(self.source.error(0)); // more than two branches
            }
            Some(no)
        } else {
            None
        };
        if !self.source.matches(")")? {
            return Err(self.source.error(self.source.tell() - start));
        }
        Ok(Opened::Item(Item::GroupRefExists { yes, no }))
    }
}

/// `_parse_flags`, `char` the first flag (or `-`): `None` for global flags (`(?i)`), else
/// the flags turned on and off.
fn parse_flags(source: &mut Tokenizer, state: &mut State, char: &str) -> Result<Option<(u32, u32)>, Stop> {
    let mut add_flags = 0;
    let mut del_flags = 0;
    let mut char = char.to_owned();
    if char != "-" {
        loop {
            let f = char.chars().next().map_or(0, flag);
            if char == "L" {
                return Err(source.error(0)); // 'L' with a str pattern
            }
            add_flags |= f;
            if f & TYPE_FLAGS != 0 && add_flags & TYPE_FLAGS != f {
                return Err(source.error(0)); // 'a', 'u' and 'L' incompatible
            }
            let Some(next) = source.get()? else {
                return Err(source.error(0)); // missing -, : or )
            };
            char = next;
            if is_in(&char, ")-:") {
                break;
            }
            if !is_in(&char, FLAGS) {
                return Err(source.error(len(&char)));
            }
        }
    }
    if char == ")" {
        state.flags |= add_flags;
        return Ok(None);
    }
    if add_flags & GLOBAL_FLAGS != 0 {
        return Err(source.error(1));
    }
    if char == "-" {
        let Some(next) = source.get()? else {
            return Err(source.error(0)); // missing flag
        };
        char = next;
        if !is_in(&char, FLAGS) {
            return Err(source.error(len(&char)));
        }
        loop {
            let f = char.chars().next().map_or(0, flag);
            if f & TYPE_FLAGS != 0 {
                return Err(source.error(0));
            }
            del_flags |= f;
            let Some(next) = source.get()? else {
                return Err(source.error(0)); // missing :
            };
            char = next;
            if char == ":" {
                break;
            }
            if !is_in(&char, FLAGS) {
                return Err(source.error(len(&char)));
            }
        }
    }
    if del_flags & GLOBAL_FLAGS != 0 {
        return Err(source.error(1));
    }
    if add_flags & del_flags != 0 {
        return Err(source.error(1));
    }
    Ok(Some((add_flags, del_flags)))
}

/// What an escape outside a class is, or its refusal (`_escape`).
fn escape(source: &mut Tokenizer, escape: &str, state: &State) -> Result<Item, Stop> {
    let c = escape.chars().nth(1).unwrap_or('\\');
    match c {
        'A' | 'Z' | 'b' | 'B' => return Ok(Item::At),
        'd' | 'D' | 's' | 'S' | 'w' | 'W' | 'a' | 'f' | 'n' | 'r' | 't' | 'v' | '\\' => return Ok(Item::Unit),
        _ => {}
    }
    let mut escape = escape.to_owned();
    match c {
        'x' | 'u' | 'U' => {
            let n = match c {
                'x' => 2,
                'u' => 4,
                _ => 8,
            };
            escape.push_str(&source.getwhile(n, "0123456789abcdefABCDEF")?);
            if len(&escape) != n + 2 {
                return Err(source.error(len(&escape))); // incomplete escape
            }
            if c == 'U' {
                let code = u32::from_str_radix(&escape[2..], 16).unwrap_or(u32::MAX);
                if code > 0x10_FFFF {
                    return Err(source.error(len(&escape))); // bad escape
                }
            }
            Ok(Item::Unit)
        }
        'N' => Err(Stop::Unknown),
        '0' => {
            source.getwhile(2, "01234567")?;
            Ok(Item::Unit)
        }
        '1'..='9' => {
            if source.next_in("0123456789") {
                escape.push_str(&source.get()?.unwrap_or_default());
                let digits: Vec<char> = escape.chars().collect();
                let octal = |d: char| ('0'..='7').contains(&d);
                if digits.get(1).copied().is_some_and(octal)
                    && digits.get(2).copied().is_some_and(octal)
                    && source.next_in("01234567")
                {
                    escape.push_str(&source.get()?.unwrap_or_default());
                    let value = u32::from_str_radix(&escape[1..], 8).unwrap_or(u32::MAX);
                    if value > 0o377 {
                        return Err(source.error(len(&escape)));
                    }
                    return Ok(Item::Unit);
                }
            }
            let group: usize = escape[1..].parse().unwrap_or(usize::MAX);
            if group < state.groups() {
                if !state.checkgroup(group) {
                    return Err(source.error(len(&escape))); // cannot refer to an open group
                }
                state.checklookbehindgroup(group, source)?;
                return Ok(Item::GroupRef(group));
            }
            Err(source.error(len(&escape) - 1)) // invalid group reference
        }
        c if c.is_ascii_alphabetic() => Err(source.error(len(&escape))), // bad escape
        _ => Ok(Item::Unit),
    }
}

/// What an escape in a class is (`_class_escape`): `true` for a category (`\d`), which
/// cannot end a range.
fn class_escape(source: &mut Tokenizer, escape: &str) -> Result<bool, Stop> {
    let c = escape.chars().nth(1).unwrap_or('\\');
    match c {
        'a' | 'b' | 'f' | 'n' | 'r' | 't' | 'v' | '\\' => return Ok(false),
        'd' | 'D' | 's' | 'S' | 'w' | 'W' => return Ok(true),
        _ => {}
    }
    let mut escape = escape.to_owned();
    match c {
        'x' | 'u' | 'U' => {
            let n = match c {
                'x' => 2,
                'u' => 4,
                _ => 8,
            };
            escape.push_str(&source.getwhile(n, "0123456789abcdefABCDEF")?);
            if len(&escape) != n + 2 {
                return Err(source.error(len(&escape)));
            }
            if c == 'U' && u32::from_str_radix(&escape[2..], 16).unwrap_or(u32::MAX) > 0x10_FFFF {
                return Err(source.error(len(&escape)));
            }
            Ok(false)
        }
        'N' => Err(Stop::Unknown),
        '0'..='7' => {
            escape.push_str(&source.getwhile(2, "01234567")?);
            let value = u32::from_str_radix(&escape[1..], 8).unwrap_or(u32::MAX);
            if value > 0o377 {
                return Err(source.error(len(&escape)));
            }
            Ok(false)
        }
        c if c.is_ascii_digit() || c.is_ascii_alphabetic() => Err(source.error(len(&escape))),
        _ => Ok(false),
    }
}

/// The class's code value of a range's end (`None`: a category), for the range check.
fn class_value(token: &str, escaped: &str) -> Option<u32> {
    let mut chars = token.chars();
    let first = chars.next()?;
    if first != '\\' {
        return Some(u32::from(first));
    }
    let c = chars.next()?;
    let value = match c {
        'a' => 7,
        'b' => 8,
        'f' => 12,
        'n' => 10,
        'r' => 13,
        't' => 9,
        'v' => 11,
        'x' | 'u' | 'U' => u32::from_str_radix(escaped.get(2..)?, 16).ok()?,
        '0'..='7' => u32::from_str_radix(escaped.get(1..)?, 8).ok()?,
        'd' | 'D' | 's' | 'S' | 'w' | 'W' => return None,
        other => u32::from(other),
    };
    Some(value)
}

/// A class after its `[`, to its `]`.
fn class(source: &mut Tokenizer) -> Result<(), Stop> {
    let here = source.tell() - 1;
    source.matches("^")?;
    let mut set = false;
    loop {
        let Some(this) = source.get()? else {
            return Err(source.error(source.tell() - here)); // unterminated character set
        };
        if this == "]" && set {
            break;
        }
        // what an escape read past its token (\x41's digits), for its value
        let (category, first) = if this.starts_with('\\') {
            let before = source.tell();
            let category = class_escape(source, &this)?;
            let taken: String = source.chars.get(before..source.tell()).unwrap_or(&[]).iter().collect();
            (category, class_value(&this, &format!("{this}{taken}")))
        } else {
            (false, class_value(&this, &this))
        };
        set = true;
        if source.matches("-")? {
            let Some(that) = source.get()? else {
                return Err(source.error(source.tell() - here));
            };
            if that == "]" {
                break;
            }
            let (that_category, second) = if that.starts_with('\\') {
                let before = source.tell();
                let category = class_escape(source, &that)?;
                let taken: String = source.chars.get(before..source.tell()).unwrap_or(&[]).iter().collect();
                (category, class_value(&that, &format!("{that}{taken}")))
            } else {
                (false, class_value(&that, &that))
            };
            let offset = len(&this) + 1 + len(&that);
            match (category || that_category, first, second) {
                (false, Some(lo), Some(hi)) if hi >= lo => {}
                _ => return Err(source.error(offset)), // bad character range
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refusals_are_where_python_puts_them() {
        assert_eq!(python_error("(?P<Bolt"), Verdict::Refuses(Some(4)));
        assert_eq!(python_error("a{2,1}"), Verdict::Refuses(Some(2)));
        assert_eq!(python_error("x**"), Verdict::Refuses(Some(2)));
        assert_eq!(python_error("(?<=a+)b"), Verdict::Refuses(None));
        assert_eq!(python_error("(?L)a"), Verdict::Refuses(Some(3)));
        assert_eq!(python_error("[z-a]"), Verdict::Refuses(Some(1)));
        assert_eq!(python_error(r"(a)\2"), Verdict::Refuses(Some(4)));
        assert_eq!(python_error("a{99999999999}"), Verdict::Unknown);
        assert_eq!(python_error(r"B-\d"), Verdict::Compiles);
        assert_eq!(python_error("(?x) a # b"), Verdict::Compiles);
    }
}
