//! Owns: the supply protocol driven over any reading that writes Markdown a piece at a time
//! ([`Supplied`] over a [`Pieces`]): the pieces held from the first one whose description is
//! not yet answered, in document order; the requests asked, at most [`Ahead::requests`]
//! outstanding; the answers taken in any order; a piece released, its descriptions framed in
//! ([`super::framed`]) and the reading's markers after them moved on, once all of its own
//! and those before it are answered; the text cut into chunks of a given size. Asked for
//! ([`Supplied::with_before`]), each request carries the text before its marker
//! ([`Before`]): the reading's own Markdown, without descriptions, so the same whatever
//! order answers come in; and it is asked only once the reading says its record is settled
//! ([`Pieces::settled`]: a Word picture's caption is read with the block after it).
//!
//! Memory, with the text before asked for: a tail of that many characters, and one such
//! text in each request outstanding.
//!
//! Asked to write a table cell's description after the table ([`Supplied::with_cells`]):
//! the reading gives, in the piece that closes the table, a second slot for each cell's
//! marker ([`Frame::AfterTable`]); it is never asked, it takes the cell's answer, and the
//! cell gets a pointer to it. An answer given before that slot comes is kept until then
//! (the descriptions of the cells of a table not yet closed).
//!
//! Must not: call the caller (requests are values the reading yields), know a format, or
//! hold more than [`Ahead::held_bytes`] but for the piece that passes it (and, while the
//! oldest request's record is not settled, the pieces read until it is).

use super::{definition, framed, label, moves, Frame};
use ooxml_base::supply::{Ahead, Before, CellDescriptions, Context as Asked, Described, Piece, Request, SupplyError};
use std::collections::HashMap;
use std::collections::VecDeque;

/// A description a piece asks for: what it describes, and where it goes in the piece.
#[derive(Debug, Clone)]
pub struct Slot {
    /// What it describes.
    pub kind: Described,
    /// Its record's place among those of its kind, from 1.
    pub ordinal: usize,
    /// The byte of the piece it is written at.
    pub at: usize,
    /// The byte of the piece its marker starts at (at most `at`).
    pub marker: usize,
    /// How it is framed there.
    pub frame: Frame,
}

impl Slot {
    /// Its request, a cell's description written as `cells` says.
    fn request(&self, cells: CellDescriptions) -> Request {
        let context = match cells {
            CellDescriptions::AfterTable if self.frame.in_cell() => Asked::AfterTable,
            _ => self.frame.context(),
        };
        Request {
            kind: self.kind,
            ordinal: self.ordinal,
            context,
        }
    }

    /// Whether it is the slot after a table of a cell's description ([`Frame::AfterTable`]).
    fn follows(&self) -> bool {
        matches!(self.frame, Frame::AfterTable(_))
    }
}

/// A reading that writes its Markdown a piece at a time, with the descriptions each piece
/// asks for.
pub trait Pieces {
    /// Its error.
    type Error;
    /// The next piece of text; `None` at the end.
    ///
    /// # Errors
    /// The reading's.
    fn next_text(&mut self) -> Result<Option<String>, Self::Error>;
    /// The descriptions the piece just written asks for, in marker order; then, where it
    /// closes a table, a slot after it ([`Frame::AfterTable`]) for each marker in its cells,
    /// in marker order (those of earlier pieces first).
    fn take_slots(&mut self) -> Vec<Slot>;
    /// The characters written so far (descriptions released included).
    fn written(&self) -> usize;
    /// `chars` characters were written at character `at`: the markers from there on are that
    /// much further on.
    fn inserted(&mut self, at: usize, chars: usize);
    /// Whether the record of `kind` `ordinal` is as the reading leaves it, so a request
    /// carrying it may be asked ([`Supplied::with_before`]); every record is at the end. By
    /// default, the moment its marker is written.
    fn settled(&self, kind: Described, ordinal: usize) -> bool {
        let _ = (kind, ordinal);
        true
    }
}

/// Where a slot's answer stands.
#[derive(Debug)]
enum Answer {
    /// Not yet asked for.
    Unasked,
    /// Asked for, not yet answered.
    Asked,
    /// Answered (`None`: the marker alone).
    Given(Option<String>),
    /// A slot after a table, its cell's request not yet answered.
    Follows,
}

/// A piece of Markdown held until its descriptions and those before it are answered.
#[derive(Debug)]
struct Held {
    text: String,
    /// The character its text starts at, when it was held.
    start: usize,
    /// The characters released descriptions had added, when it was held.
    released: usize,
    /// The character its text starts at in the Markdown without descriptions (counted where
    /// the text before markers is asked for).
    plain_start: usize,
    slots: Vec<(Slot, Answer)>,
}

/// Where the text before each marker is asked for: the reading's own Markdown, without
/// descriptions.
#[derive(Debug)]
struct Context {
    /// The characters asked for before each marker.
    chars: usize,
    /// The last `chars` characters (at most) of the Markdown before the first piece held.
    tail: String,
    /// The characters in `tail`.
    tail_chars: usize,
    /// The characters of the Markdown taken so far.
    plain: usize,
}

impl Context {
    /// `text` comes after the tail.
    fn keep(&mut self, text: &str) {
        let (last, count) = last_chars(text, self.chars);
        self.tail.push_str(last);
        self.tail_chars += count;
        if self.tail_chars > self.chars {
            let excess = self.tail_chars - self.chars;
            let cut = self
                .tail
                .char_indices()
                .nth(excess)
                .map_or(self.tail.len(), |(at, _)| at);
            self.tail.drain(..cut);
            self.tail_chars = self.chars;
        }
    }

    /// What comes before the marker at byte `marker` of `held`'s piece `at`.
    fn before(&self, held: &VecDeque<Held>, at: usize, marker: usize) -> Before {
        let Some(piece) = held.get(at) else {
            return Before {
                text: String::new(),
                plain_offset: self.plain,
            };
        };
        let head = piece.text.get(..marker).unwrap_or(&piece.text);
        let (_, head_chars) = last_chars(head, usize::MAX);
        let earlier = held.iter().take(at).rev().map(|h| h.text.as_str());
        let mut parts = Vec::new();
        let mut need = self.chars;
        for text in std::iter::once(head)
            .chain(earlier)
            .chain(std::iter::once(self.tail.as_str()))
        {
            if need == 0 {
                break;
            }
            let (last, count) = last_chars(text, need);
            need -= count;
            parts.push(last);
        }
        Before {
            text: parts.iter().rev().copied().collect(),
            plain_offset: piece.plain_start + head_chars,
        }
    }
}

/// The last `n` characters of `text` (all of it where it has fewer), and how many they are.
fn last_chars(text: &str, n: usize) -> (&str, usize) {
    let mut count = 0;
    let mut start = text.len();
    for (at, _) in text.char_indices().rev() {
        if count == n {
            break;
        }
        start = at;
        count += 1;
    }
    (text.get(start..).unwrap_or_default(), count)
}

/// The pieces held and the requests in flight.
#[derive(Debug)]
struct Queue {
    ahead: Ahead,
    held: VecDeque<Held>,
    held_bytes: usize,
    unasked: usize,
    outstanding: usize,
    /// The characters released descriptions added.
    released: usize,
    outstanding_peak: usize,
    held_peak: usize,
    /// Where the text before each marker is asked for.
    context: Option<Context>,
    /// Where a table cell's description is written.
    cells: CellDescriptions,
    /// The answers of cells whose slot after the table has not come yet: what it writes.
    after: HashMap<(Described, usize), Option<String>>,
}

impl Queue {
    fn new(ahead: Ahead) -> Queue {
        Queue {
            ahead: Ahead {
                requests: ahead.requests.max(1),
                held_bytes: ahead.held_bytes,
            },
            held: VecDeque::new(),
            held_bytes: 0,
            unasked: 0,
            outstanding: 0,
            released: 0,
            outstanding_peak: 0,
            held_peak: 0,
            context: None,
            cells: CellDescriptions::Inline,
            after: HashMap::new(),
        }
    }

    /// `text`, the piece written last (ending at character `end`), with the descriptions it
    /// asks for: given back where nothing is held and it asks for none, else held.
    fn take(&mut self, text: String, slots: Vec<Slot>, end: usize) -> Option<String> {
        // a slot after a table: its cell's answer where given (nothing to write: none)
        let mut slots: Vec<(Slot, Answer)> = slots
            .into_iter()
            .filter_map(|slot| {
                if !slot.follows() {
                    return Some((slot, Answer::Unasked));
                }
                if self.cells == CellDescriptions::Inline {
                    return None;
                }
                match self.after.remove(&(slot.kind, slot.ordinal)) {
                    Some(Some(text)) => Some((slot, Answer::Given(Some(text)))),
                    Some(None) => None,
                    None => Some((slot, Answer::Follows)),
                }
            })
            .collect();
        let plain_start = self.context.as_ref().map_or(0, |c| c.plain);
        if let Some(context) = self.context.as_mut() {
            context.plain += text.chars().count();
        }
        if slots.is_empty() && self.held.is_empty() {
            if let Some(context) = self.context.as_mut() {
                context.keep(&text);
            }
            return Some(text);
        }
        self.unasked += slots.iter().filter(|(_, a)| matches!(a, Answer::Unasked)).count();
        self.held_bytes += text.len();
        self.held_peak = self.held_peak.max(self.held_bytes);
        self.held.push_back(Held {
            start: end - text.chars().count(),
            released: self.released,
            plain_start,
            text,
            slots: std::mem::take(&mut slots),
        });
        None
    }

    /// The next request to yield, in document order, while fewer than the bound are
    /// outstanding; where the text before markers is asked for, with it, once `reading`
    /// says the record is settled (or it has `ended`).
    fn ask(&mut self, reading: &impl Pieces, ended: bool) -> Option<(Request, Option<Before>)> {
        if self.unasked == 0 || self.outstanding >= self.ahead.requests {
            return None;
        }
        let (at, k) = self.held.iter().enumerate().find_map(|(at, h)| {
            let k = h.slots.iter().position(|(_, a)| matches!(a, Answer::Unasked))?;
            Some((at, k))
        })?;
        let (slot, _) = self.held.get(at)?.slots.get(k)?;
        let before = match &self.context {
            Some(_) if !ended && !reading.settled(slot.kind, slot.ordinal) => return None,
            Some(context) => Some(context.before(&self.held, at, slot.marker)),
            None => None,
        };
        let (slot, answer) = self.held.get_mut(at)?.slots.get_mut(k)?;
        *answer = Answer::Asked;
        self.unasked -= 1;
        self.outstanding += 1;
        self.outstanding_peak = self.outstanding_peak.max(self.outstanding);
        Some((slot.request(self.cells), before))
    }

    /// Whether the reading must wait for an answer before it reads on: something is held,
    /// its oldest description unanswered is asked for (else, one whose record is not yet
    /// settled, it reads on), and the reading has `ended`, the held Markdown has reached its
    /// bound, or the requests outstanding have.
    fn must_wait(&self, ended: bool) -> bool {
        let oldest = self
            .held
            .iter()
            .flat_map(|h| h.slots.iter())
            .find(|(_, a)| !matches!(a, Answer::Given(_)));
        matches!(oldest, Some((_, Answer::Asked)))
            && (ended
                || self.held_bytes >= self.ahead.held_bytes
                || (self.unasked > 0 && self.outstanding >= self.ahead.requests))
    }

    /// The oldest request outstanding: the one the text waits on.
    fn oldest(&self) -> Option<Request> {
        self.held
            .iter()
            .flat_map(|h| h.slots.iter())
            .find(|(_, a)| !matches!(a, Answer::Given(_)))
            .map(|(s, _)| s.request(self.cells))
    }

    /// The answer to the request for `kind` `ordinal`: `None` or empty text, the marker
    /// alone. A cell's, written after its table: given to its slot there too (kept until it
    /// comes).
    fn answer(&mut self, kind: Described, ordinal: usize, text: Option<&str>) -> Result<(), SupplyError> {
        let slot = self
            .held
            .iter_mut()
            .flat_map(|h| h.slots.iter_mut())
            .find(|(s, _)| s.kind == kind && s.ordinal == ordinal && !s.follows());
        let given = text.filter(|t| !t.is_empty()).map(str::to_owned);
        let in_cell = match slot {
            Some((slot, answer @ Answer::Asked)) => {
                *answer = Answer::Given(given.clone());
                self.outstanding -= 1;
                slot.frame.in_cell()
            }
            Some((_, Answer::Given(_))) => return Err(SupplyError::Answered { kind, ordinal }),
            _ => return Err(SupplyError::NotAsked { kind, ordinal }),
        };
        if in_cell && self.cells != CellDescriptions::Inline {
            let after = given.filter(|t| moves(t, self.cells));
            let follower = self
                .held
                .iter_mut()
                .flat_map(|h| h.slots.iter_mut())
                .find(|(s, a)| s.kind == kind && s.ordinal == ordinal && matches!(a, Answer::Follows));
            match follower {
                Some((_, answer)) => *answer = Answer::Given(after),
                None => {
                    self.after.insert((kind, ordinal), after);
                }
            }
        }
        Ok(())
    }

    /// The pieces whose descriptions, and those before them, are all answered: released into
    /// `out` in document order, each description framed in and the markers after it moved
    /// on (`reading`'s records). The characters released.
    fn release(&mut self, reading: &mut impl Pieces, out: &mut String) -> usize {
        let mut chars = 0;
        while self
            .held
            .front()
            .is_some_and(|h| h.slots.iter().all(|(_, a)| matches!(a, Answer::Given(_))))
        {
            let Some(held) = self.held.pop_front() else { break };
            self.held_bytes -= held.text.len();
            let start = held.start + (self.released - held.released);
            let mut text = held.text;
            if let Some(context) = self.context.as_mut() {
                context.keep(&text);
            }
            let mut order: Vec<usize> = (0..held.slots.len()).collect();
            order.sort_by_key(|&k| held.slots.get(k).map_or(0, |(s, _)| s.at));
            // the last insertion first: the bytes before each stay where they were
            for &k in order.iter().rev() {
                let Some((slot, Answer::Given(Some(given)))) = held.slots.get(k) else {
                    continue;
                };
                let piece = match &slot.frame {
                    Frame::AfterTable(how) => definition(slot.kind, slot.ordinal, given, how),
                    frame if frame.in_cell() && moves(given, self.cells) => {
                        format!("[^{}]", label(slot.kind, slot.ordinal))
                    }
                    frame => framed(given, frame),
                };
                if piece.is_empty() || !text.is_char_boundary(slot.at) {
                    continue;
                }
                let at = start + text.get(..slot.at).unwrap_or_default().chars().count();
                text.insert_str(slot.at, &piece);
                let added = piece.chars().count();
                reading.inserted(at, added);
                self.released += added;
            }
            chars += text.chars().count();
            out.push_str(&text);
        }
        chars
    }
}

/// A reading's Markdown in chunks of at most a given number of characters, read as they are
/// asked for, with the descriptions its markers ask for: its pieces ([`Supplied::next_piece`])
/// are text and requests, answered in any order ([`Supplied::supply`]).
#[derive(Debug)]
pub struct Supplied<R> {
    reading: R,
    buffer: String,
    /// The characters in `buffer`.
    chars: usize,
    chunk_chars: usize,
    failed: bool,
    queue: Queue,
    /// Whether the reading is read to its end.
    ended: bool,
}

impl<R: Pieces> Supplied<R> {
    /// `reading` in chunks of at most `chunk_chars` characters (at least 1), reading ahead
    /// within `ahead` while answers are outstanding.
    pub fn new(reading: R, chunk_chars: usize, ahead: Ahead) -> Supplied<R> {
        Supplied {
            reading,
            buffer: String::new(),
            chars: 0,
            chunk_chars: chunk_chars.max(1),
            failed: false,
            queue: Queue::new(ahead),
            ended: false,
        }
    }

    /// As it is, a table cell's description written as `cells` says: in the cell (the
    /// default), or after the table, a note the cell points to (always, or where the answer
    /// is more than a line: [`super::moves`]). Requested so, a cell's request's context is
    /// [`Asked::AfterTable`] ([`CellDescriptions::Auto`]: [`Asked::Cell`]).
    #[must_use]
    pub fn with_cells(mut self, cells: CellDescriptions) -> Supplied<R> {
        self.queue.cells = cells;
        self
    }

    /// As it is, each request carrying the last `chars` characters (at most) of the
    /// reading's own Markdown before its marker, and where the marker starts in it
    /// ([`Before`]): the Markdown written without descriptions, so the same whatever order
    /// answers come in. A request is asked once the reading says its record is settled
    /// ([`Pieces::settled`]). Memory: a tail of `chars` characters, and one such text per
    /// request outstanding.
    #[must_use]
    pub fn with_before(mut self, chars: usize) -> Supplied<R> {
        self.queue.context = Some(Context {
            chars,
            tail: String::new(),
            tail_chars: 0,
            plain: 0,
        });
        self
    }

    /// The reading.
    pub fn reading(&self) -> &R {
        &self.reading
    }

    /// The most requests outstanding at once, and the most Markdown held at once behind an
    /// unanswered request, in bytes.
    pub fn peaks(&self) -> (usize, usize) {
        (self.queue.outstanding_peak, self.queue.held_peak)
    }

    /// The next piece: a request (the description of a marker just read, to answer in any
    /// order with [`Supplied::supply`]); a wait (a bound, or the end, is reached: nothing
    /// more comes until that request, the oldest outstanding, is answered; it comes again
    /// until then); or text, at most the chunk size, released in document order with the
    /// descriptions answered framed in. `None` at the end, and after an error.
    pub fn next_piece(&mut self) -> Option<Result<Piece, R::Error>> {
        if self.failed {
            return None;
        }
        loop {
            if let Some((request, before)) = self.queue.ask(&self.reading, self.ended) {
                return Some(Ok(Piece::Request(request, before)));
            }
            self.chars += self.queue.release(&mut self.reading, &mut self.buffer);
            if self.chars >= self.chunk_chars {
                return Some(Ok(Piece::Text(self.take())));
            }
            if self.queue.must_wait(self.ended) {
                if !self.buffer.is_empty() {
                    return Some(Ok(Piece::Text(self.take())));
                }
                return self.queue.oldest().map(|r| Ok(Piece::Wait(r)));
            }
            if self.ended {
                return (!self.buffer.is_empty()).then(|| Ok(Piece::Text(self.take())));
            }
            match self.reading.next_text() {
                Ok(Some(text)) => {
                    let slots = self.reading.take_slots();
                    if let Some(text) = self.queue.take(text, slots, self.reading.written()) {
                        self.chars += text.chars().count();
                        self.buffer.push_str(&text);
                    }
                }
                Ok(None) => self.ended = true,
                Err(error) => {
                    self.failed = true;
                    return Some(Err(error));
                }
            }
        }
    }

    /// The answer to the request for the description of `kind` `ordinal`: `None` or empty
    /// text, the marker alone; else the text, framed where it goes.
    ///
    /// # Errors
    /// [`SupplyError`]: no such request is outstanding, or it was answered.
    pub fn supply(&mut self, kind: Described, ordinal: usize, text: Option<&str>) -> Result<(), SupplyError> {
        self.queue.answer(kind, ordinal, text)
    }

    /// The next chunk of text, a reading that asks for nothing read so (`None` at the end,
    /// or at a request).
    pub fn next_text(&mut self) -> Option<Result<String, R::Error>> {
        match self.next_piece()? {
            Ok(Piece::Text(text)) => Some(Ok(text)),
            Ok(_) => None,
            Err(error) => Some(Err(error)),
        }
    }

    /// The first `chunk_chars` characters of the buffer, taken.
    fn take(&mut self) -> String {
        let cut = self
            .buffer
            .char_indices()
            .nth(self.chunk_chars)
            .map_or(self.buffer.len(), |(at, _)| at);
        let rest = self.buffer.split_off(cut);
        self.chars = self.chars.saturating_sub(self.chunk_chars);
        std::mem::replace(&mut self.buffer, rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::supply::Lines;
    use std::cell::Cell;

    /// Made-up pieces, each with the markers it shows (`![p]` at each `@`); a record
    /// settled only once `late` more pieces are read after its own.
    struct Fake {
        pieces: Vec<&'static str>,
        next: usize,
        written: usize,
        slots: Vec<Slot>,
        ordinal: usize,
        /// Per ordinal: the piece it was met in.
        met: Vec<usize>,
        late: usize,
        asked_early: Cell<bool>,
    }

    impl Fake {
        fn new(pieces: Vec<&'static str>, late: usize) -> Fake {
            Fake {
                pieces,
                next: 0,
                written: 0,
                slots: Vec::new(),
                ordinal: 0,
                met: Vec::new(),
                late,
                asked_early: Cell::new(false),
            }
        }
    }

    impl Pieces for Fake {
        type Error = ();

        fn next_text(&mut self) -> Result<Option<String>, ()> {
            let Some(piece) = self.pieces.get(self.next) else {
                return Ok(None);
            };
            let text = piece.replace('@', "![p]");
            for (marker, _) in text.match_indices("![p]") {
                self.ordinal += 1;
                self.met.push(self.next);
                self.slots.push(Slot {
                    kind: Described::Picture,
                    ordinal: self.ordinal,
                    at: text.len(),
                    marker,
                    frame: Frame::Block(Lines::Top),
                });
            }
            self.next += 1;
            self.written += text.chars().count();
            Ok(Some(text))
        }

        fn take_slots(&mut self) -> Vec<Slot> {
            std::mem::take(&mut self.slots)
        }

        fn written(&self) -> usize {
            self.written
        }

        fn inserted(&mut self, _at: usize, chars: usize) {
            self.written += chars;
        }

        fn settled(&self, _kind: Described, ordinal: usize) -> bool {
            let settled = self.met.get(ordinal - 1).is_some_and(|m| self.next > m + self.late);
            settled
        }
    }

    const PIECES: [&str; 6] = [
        "# Fünf\n\n",
        "Before @ the first.\n",
        "",
        "Two: @ and @\n",
        "A long plain line with nothing in it at all.\n",
        "Last @\n",
    ];

    /// The text and the requests (with what comes before each), answered last first (or
    /// in order), at most `ahead` outstanding.
    fn read(
        late: usize,
        before: Option<usize>,
        ahead: usize,
        last_first: bool,
    ) -> (String, Vec<(usize, Option<Before>)>) {
        let fake = Fake::new(PIECES.to_vec(), late);
        let bounds = Ahead {
            requests: ahead,
            held_bytes: 1 << 20,
        };
        let mut supplied = Supplied::new(fake, 7, bounds);
        if let Some(chars) = before {
            supplied = supplied.with_before(chars);
        }
        let (mut text, mut asked, mut open) = (String::new(), Vec::new(), Vec::new());
        while let Some(piece) = supplied.next_piece() {
            match piece.unwrap_or_else(|()| unreachable!()) {
                Piece::Text(t) => text.push_str(&t),
                Piece::Request(r, b) => {
                    let reading = supplied.reading();
                    if before.is_some() && !reading.settled(r.kind, r.ordinal) && reading.next < reading.pieces.len() {
                        reading.asked_early.set(true);
                    }
                    asked.push((r.ordinal, b));
                    open.push(r);
                    if !last_first {
                        let r = open.remove(0);
                        assert_eq!(
                            supplied.supply(r.kind, r.ordinal, Some(&format!("D{}", r.ordinal))),
                            Ok(())
                        );
                    }
                }
                Piece::Wait(_) => {
                    while let Some(r) = open.pop() {
                        assert_eq!(
                            supplied.supply(r.kind, r.ordinal, Some(&format!("D{}", r.ordinal))),
                            Ok(())
                        );
                    }
                }
            }
        }
        assert!(!supplied.reading().asked_early.get());
        (text, asked)
    }

    #[test]
    fn the_text_before_each_marker_is_the_plain_texts_whatever_the_answers_order() {
        let plain: String = PIECES.concat().replace('@', "![p]");
        let (described, asked) = read(0, Some(12), 64, true);
        let (in_order, again) = read(0, Some(12), 1, false);
        assert_eq!((described.clone(), asked.clone()), (in_order, again));
        assert!(described.contains("![p] the first.\n\nD1\n"), "{described}");
        let chars: Vec<char> = plain.chars().collect();
        let markers: Vec<usize> = (0..chars.len())
            .filter(|&k| chars[k..].starts_with(&['!', '[']))
            .collect();
        assert_eq!(asked.len(), 4);
        for ((ordinal, before), at) in asked.iter().zip(&markers) {
            let before = before.as_ref().unwrap();
            assert_eq!(before.plain_offset, *at, "{ordinal}");
            let expected: String = chars[at.saturating_sub(12)..*at].iter().collect();
            assert_eq!(before.text, expected, "{ordinal}");
        }
        // more than all the text before: all of it; none asked: none carried
        let (_, whole) = read(0, Some(1000), 3, true);
        assert_eq!(
            whole[3].1.as_ref().unwrap().text,
            chars[..markers[3]].iter().collect::<String>()
        );
        let (_, zero) = read(0, Some(0), 3, true);
        assert!(zero.iter().all(|(_, b)| b.as_ref().unwrap().text.is_empty()));
        let (text, none) = read(0, None, 64, true);
        assert_eq!(text, described);
        assert!(none.iter().all(|(_, b)| b.is_none()));
    }

    #[test]
    fn a_request_waits_until_its_record_is_settled() {
        // each record settled two pieces after its own (the empty one too): the same
        // requests and text, none asked before, at most `ahead` outstanding
        let (text, asked) = read(2, Some(12), 64, true);
        assert_eq!((text, asked), read(0, Some(12), 64, true));
        let (text, asked) = read(2, Some(12), 1, false);
        assert_eq!((text, asked), read(0, Some(12), 1, false));
        // without the text before, the reading never asks whether it is settled
        assert_eq!(read(9, None, 2, true), read(0, None, 2, true));
    }

    /// Made-up pieces of a table in two windows, closed at the start of the third piece,
    /// each piece with its slots.
    struct Table {
        pieces: Vec<(&'static str, Vec<Slot>)>,
        next: usize,
        written: usize,
        slots: Vec<Slot>,
    }

    impl Pieces for Table {
        type Error = ();

        fn next_text(&mut self) -> Result<Option<String>, ()> {
            let Some((text, slots)) = self.pieces.get(self.next) else {
                return Ok(None);
            };
            self.slots = slots.clone();
            self.next += 1;
            self.written += text.chars().count();
            Ok(Some((*text).to_owned()))
        }

        fn take_slots(&mut self) -> Vec<Slot> {
            std::mem::take(&mut self.slots)
        }

        fn written(&self) -> usize {
            self.written
        }

        fn inserted(&mut self, _at: usize, chars: usize) {
            self.written += chars;
        }
    }

    fn slot(ordinal: usize, at: usize, frame: Frame) -> Slot {
        Slot {
            kind: Described::Picture,
            ordinal,
            at,
            marker: at.saturating_sub(4),
            frame,
        }
    }

    /// The text of the table read with `cells`, each answer `answers` gives (answered as
    /// asked, or last first when the reading waits), and the requests' contexts.
    fn table(cells: CellDescriptions, last_first: bool, answers: [Option<&str>; 3]) -> (String, Vec<Asked>) {
        let after = || Frame::AfterTable(Lines::Top);
        let reading = Table {
            pieces: vec![
                (
                    "| ![p] | ![p] |\n|---|---|\n",
                    vec![slot(1, 6, Frame::GfmCell), slot(2, 13, Frame::GfmCell)],
                ),
                ("| ![p] | x |\n", vec![slot(3, 6, Frame::GfmCell)]),
                (
                    "\nAfter.\n",
                    vec![slot(1, 0, after()), slot(2, 0, after()), slot(3, 0, after())],
                ),
            ],
            next: 0,
            written: 0,
            slots: Vec::new(),
        };
        let ahead = Ahead {
            requests: if last_first { 64 } else { 1 },
            held_bytes: 1 << 20,
        };
        let mut supplied = Supplied::new(reading, 5, ahead).with_cells(cells);
        let (mut text, mut contexts, mut open) = (String::new(), Vec::new(), Vec::new());
        while let Some(piece) = supplied.next_piece() {
            match piece.unwrap_or_else(|()| unreachable!()) {
                Piece::Text(t) => text.push_str(&t),
                Piece::Request(r, _) => {
                    contexts.push(r.context);
                    open.push(r);
                    if !last_first {
                        let r = open.remove(0);
                        assert_eq!(supplied.supply(r.kind, r.ordinal, answers[r.ordinal - 1]), Ok(()));
                    }
                }
                Piece::Wait(_) => {
                    while let Some(r) = open.pop() {
                        assert_eq!(supplied.supply(r.kind, r.ordinal, answers[r.ordinal - 1]), Ok(()));
                    }
                }
            }
        }
        assert!(supplied.queue.after.is_empty() && supplied.queue.held.is_empty());
        (text, contexts)
    }

    #[test]
    fn a_cells_description_goes_after_its_table_whatever_the_answers_order() {
        let answers = [Some("One line"), None, Some("| a | b |\n|---|---|\n| 1 | 2 |")];
        let (text, contexts) = table(CellDescriptions::AfterTable, false, answers);
        assert_eq!(
            text,
            "| ![p][^picture-1] | ![p] |\n|---|---|\n| ![p][^picture-3] | x |\n\n[^picture-1]: One line\n\n\
             [^picture-3]: | a | b |\n    |---|---|\n    | 1 | 2 |\n\nAfter.\n"
        );
        assert_eq!(contexts, vec![Asked::AfterTable; 3]);
        // answered last first, the slots after the table met before the answers: the same
        assert_eq!(table(CellDescriptions::AfterTable, true, answers), (text, contexts));
        // auto: the one-line answer stays in its cell
        let (auto, contexts) = table(CellDescriptions::Auto, true, answers);
        assert_eq!(
            auto,
            "| ![p] One line | ![p] |\n|---|---|\n| ![p][^picture-3] | x |\n\n\
             [^picture-3]: | a | b |\n    |---|---|\n    | 1 | 2 |\n\nAfter.\n"
        );
        assert_eq!(contexts, vec![Asked::Cell; 3]);
        assert_eq!(table(CellDescriptions::Auto, false, answers).0, auto);
        // inline: as without the slots after the table
        let (inline, contexts) = table(CellDescriptions::Inline, true, answers);
        assert_eq!(
            inline,
            "| ![p] One line | ![p] |\n|---|---|\n| ![p] \\| a \\| b \\|<br>\\|---\\|---\\|<br>\\| 1 \\| 2 \\| | x |\n\nAfter.\n"
        );
        assert_eq!(contexts, vec![Asked::Cell; 3]);
        // nothing but white space: nothing anywhere
        let blank = [Some(" \n"), Some(""), None];
        let plain = "| ![p] | ![p] |\n|---|---|\n| ![p] | x |\n\nAfter.\n";
        for cells in [CellDescriptions::AfterTable, CellDescriptions::Auto] {
            assert_eq!(table(cells, true, blank).0, plain);
            assert_eq!(table(cells, false, blank).0, plain);
        }
    }
}
