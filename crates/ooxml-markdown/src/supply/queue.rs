//! Owns: the supply protocol driven over any reading that writes Markdown a piece at a time
//! ([`Supplied`] over a [`Pieces`]): the pieces held from the first one whose description is
//! not yet answered, in document order; the requests asked, at most [`Ahead::requests`]
//! outstanding; the answers taken in any order; a piece released, its descriptions framed in
//! ([`super::framed`]) and the reading's markers after them moved on, once all of its own
//! and those before it are answered; the text cut into chunks of a given size.
//!
//! Must not: call the caller (requests are values the reading yields), know a format, or
//! hold more than [`Ahead::held_bytes`] but for the piece that passes it.

use super::{framed, Frame};
use ooxml_base::supply::{Ahead, Described, Piece, Request, SupplyError};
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
    /// How it is framed there.
    pub frame: Frame,
}

impl Slot {
    fn request(&self) -> Request {
        Request {
            kind: self.kind,
            ordinal: self.ordinal,
            context: self.frame.context(),
        }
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
    /// The descriptions the piece just written asks for, in marker order.
    fn take_slots(&mut self) -> Vec<Slot>;
    /// The characters written so far (descriptions released included).
    fn written(&self) -> usize;
    /// `chars` characters were written at character `at`: the markers from there on are that
    /// much further on.
    fn inserted(&mut self, at: usize, chars: usize);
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
}

/// A piece of Markdown held until its descriptions and those before it are answered.
#[derive(Debug)]
struct Held {
    text: String,
    /// The character its text starts at, when it was held.
    start: usize,
    /// The characters released descriptions had added, when it was held.
    released: usize,
    slots: Vec<(Slot, Answer)>,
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
        }
    }

    /// `text`, the piece written last (ending at character `end`), with the descriptions it
    /// asks for: given back where nothing is held and it asks for none, else held.
    fn take(&mut self, text: String, slots: Vec<Slot>, end: usize) -> Option<String> {
        if slots.is_empty() && self.held.is_empty() {
            return Some(text);
        }
        self.unasked += slots.len();
        self.held_bytes += text.len();
        self.held_peak = self.held_peak.max(self.held_bytes);
        self.held.push_back(Held {
            start: end - text.chars().count(),
            released: self.released,
            text,
            slots: slots.into_iter().map(|s| (s, Answer::Unasked)).collect(),
        });
        None
    }

    /// The next request to yield, in document order, while fewer than the bound are
    /// outstanding.
    fn ask(&mut self) -> Option<Request> {
        if self.unasked == 0 || self.outstanding >= self.ahead.requests {
            return None;
        }
        let (slot, answer) = self
            .held
            .iter_mut()
            .flat_map(|h| h.slots.iter_mut())
            .find(|(_, a)| matches!(a, Answer::Unasked))?;
        *answer = Answer::Asked;
        self.unasked -= 1;
        self.outstanding += 1;
        self.outstanding_peak = self.outstanding_peak.max(self.outstanding);
        Some(slot.request())
    }

    /// Whether the reading must wait for an answer before it reads on: something is held,
    /// and the reading has `ended`, the held Markdown has reached its bound, or the requests
    /// outstanding have.
    fn must_wait(&self, ended: bool) -> bool {
        !self.held.is_empty()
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
            .map(|(s, _)| s.request())
    }

    /// The answer to the request for `kind` `ordinal`: `None` or empty text, the marker
    /// alone.
    fn answer(&mut self, kind: Described, ordinal: usize, text: Option<&str>) -> Result<(), SupplyError> {
        let slot = self
            .held
            .iter_mut()
            .flat_map(|h| h.slots.iter_mut())
            .find(|(s, _)| s.kind == kind && s.ordinal == ordinal);
        match slot {
            Some((_, answer @ Answer::Asked)) => {
                *answer = Answer::Given(text.filter(|t| !t.is_empty()).map(str::to_owned));
                self.outstanding -= 1;
                Ok(())
            }
            Some((_, Answer::Given(_))) => Err(SupplyError::Answered { kind, ordinal }),
            _ => Err(SupplyError::NotAsked { kind, ordinal }),
        }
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
            let mut order: Vec<usize> = (0..held.slots.len()).collect();
            order.sort_by_key(|&k| held.slots.get(k).map_or(0, |(s, _)| s.at));
            // the last insertion first: the bytes before each stay where they were
            for &k in order.iter().rev() {
                let Some((slot, Answer::Given(Some(given)))) = held.slots.get(k) else {
                    continue;
                };
                let piece = framed(given, &slot.frame);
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
            if let Some(request) = self.queue.ask() {
                return Some(Ok(Piece::Request(request)));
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
