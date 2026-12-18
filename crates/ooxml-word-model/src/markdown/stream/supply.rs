//! Owns: a reading's descriptions in flight (the supply protocol, round 71): the pieces of
//! Markdown held from the first one whose description is not yet answered, in document
//! order; the requests asked, at most [`Ahead::requests`] outstanding; the answers taken in
//! any order; a piece released, its descriptions framed in (ooxml-markdown's `supply`) and
//! the markers after them moved on, once all of its own and those before it are answered.
//!
//! Must not: call the caller (requests are values the reading yields), read the body, or
//! hold more than [`Ahead::held_bytes`] but for the piece that passes it.

use super::body::Body;
use ooxml_base::supply::{Ahead, Described, Request, SupplyError};
use ooxml_markdown::supply::{framed, Frame};
use std::collections::VecDeque;

/// A description a piece asks for: what it describes, and where it goes in the piece.
#[derive(Debug, Clone)]
pub(crate) struct Slot {
    pub(crate) kind: Described,
    pub(crate) ordinal: usize,
    /// The byte of the piece it is written at.
    pub(crate) at: usize,
    pub(crate) frame: Frame,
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
pub(crate) struct Queue {
    ahead: Ahead,
    held: VecDeque<Held>,
    held_bytes: usize,
    unasked: usize,
    outstanding: usize,
    /// The characters released descriptions added.
    released: usize,
    /// The most requests outstanding at once.
    pub(crate) outstanding_peak: usize,
    /// The most Markdown held at once, in bytes.
    pub(crate) held_peak: usize,
}

impl Queue {
    pub(crate) fn new(ahead: Ahead) -> Queue {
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

    /// `text`, the piece the body wrote last, with the descriptions it asks for: given back
    /// where nothing is held and it asks for none, else held.
    pub(crate) fn take(&mut self, text: String, slots: Vec<Slot>, body: &Body<'_>) -> Option<String> {
        if slots.is_empty() && self.held.is_empty() {
            return Some(text);
        }
        self.unasked += slots.len();
        self.held_bytes += text.len();
        self.held_peak = self.held_peak.max(self.held_bytes);
        self.held.push_back(Held {
            start: body.written() - text.chars().count(),
            released: self.released,
            text,
            slots: slots.into_iter().map(|s| (s, Answer::Unasked)).collect(),
        });
        None
    }

    /// The next request to yield, in document order, while fewer than the bound are
    /// outstanding.
    pub(crate) fn ask(&mut self) -> Option<Request> {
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
    /// and the body has `ended`, the held Markdown has reached its bound, or the requests
    /// outstanding have.
    pub(crate) fn must_wait(&self, ended: bool) -> bool {
        !self.held.is_empty()
            && (ended
                || self.held_bytes >= self.ahead.held_bytes
                || (self.unasked > 0 && self.outstanding >= self.ahead.requests))
    }

    /// The oldest request outstanding: the one the text waits on.
    pub(crate) fn oldest(&self) -> Option<Request> {
        self.held
            .iter()
            .flat_map(|h| h.slots.iter())
            .find(|(_, a)| !matches!(a, Answer::Given(_)))
            .map(|(s, _)| s.request())
    }

    /// The answer to the request for `kind` `ordinal`: `None` or empty text, the marker
    /// alone.
    pub(crate) fn answer(&mut self, kind: Described, ordinal: usize, text: Option<&str>) -> Result<(), SupplyError> {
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
    /// on (`body`'s records).
    pub(crate) fn release(&mut self, body: &mut Body<'_>, out: &mut String) -> usize {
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
                body.inserted(at, added);
                self.released += added;
            }
            chars += text.chars().count();
            out.push_str(&text);
        }
        chars
    }
}
