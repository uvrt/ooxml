//! Owns: the addresses this session gave that name another editor's shape, slide or layout
//! since their version came in ([`Given`], kept in the deck's ledger, `crate::ledger`): what
//! each was given for goes by now, and who brought what the file has under it. And what a
//! call's address is against it ([`Given::sent`]): one given here is never acted on for
//! another's; the refusal names both, theirs by the address with `!` after the part that both
//! have (`256.7!`, `s:257!`, `257!.2`, `L12!`), which is accepted only of an address kept here.
//!
//! Must not: know the store or a tool, or resolve an address on a deck.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// What an address was given for, now that it names another editor's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// Its address now; `None`: it is gone, or has none of its own.
    pub now: Option<String>,
    /// The editor whose version brought what the address names now.
    pub by: String,
}

/// The addresses given here that name another editor's now, as replies print them (`256.7`,
/// `s:257`, `L12`): a slide's or a layout's stands for every address on it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Given(BTreeMap<String, Moved>);

/// An address a call sent that was given for something else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doubt {
    /// The address as sent.
    pub sent: String,
    /// What it was given for, as the call would name it now; `None`: gone.
    pub ours: Option<String>,
    /// What the file has under it now, as the call names it.
    pub theirs: String,
    /// Who brought that.
    pub by: String,
}

impl Doubt {
    /// The refusal's words: both, and the address of each.
    #[must_use]
    pub fn message(&self) -> String {
        let Doubt { sent, ours, theirs, by } = self;
        match ours {
            Some(ours) => format!(
                "{sent} was given for what is {ours} since {by}'s version came in; the file's {sent} is \
                 {by}'s: send {ours}, or {theirs} for {by}'s"
            ),
            None => format!(
                "what {sent} was given for is gone since {by}'s version came in; the file's {sent} is \
                 {by}'s: send {theirs} for it"
            ),
        }
    }
}

/// An address sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sent {
    /// It names one thing: as the tools read it, any `!` taken off.
    Address(String),
    /// It was given for another.
    Doubt(Doubt),
    /// It has a `!` where the address was given for one thing: the address without.
    Single(String),
}

/// An address read in its parts.
struct Parts<'t> {
    /// `s:`, as written.
    lead: &'t str,
    sheet: &'t str,
    sheet_theirs: bool,
    local: Option<&'t str>,
    local_theirs: bool,
    /// What follows (`/cell0,1`, `/notes`).
    rest: &'t str,
}

impl<'t> Parts<'t> {
    fn of(text: &'t str) -> Option<Parts<'t>> {
        let bare = text.strip_prefix("s:").unwrap_or(text);
        let lead = text.get(..text.len() - bare.len())?;
        let letter = usize::from(lead.is_empty() && bare.starts_with(['L', 'M']));
        let digits = bare.get(letter..)?.bytes().take_while(u8::is_ascii_digit).count();
        let (sheet, rest) = bare.split_at_checked(letter + digits).filter(|_| digits > 0)?;
        let (sheet_theirs, rest) = theirs(rest);
        let (local, local_theirs, rest) = match rest.strip_prefix('.') {
            Some(rest) => {
                let end = rest.find(['/', '!']).unwrap_or(rest.len());
                let (local, rest) = rest.split_at_checked(end).filter(|(local, _)| !local.is_empty())?;
                let (local_theirs, rest) = theirs(rest);
                (Some(local), local_theirs, rest)
            }
            None => (None, false, rest),
        };
        (rest.is_empty() || rest.starts_with('/')).then_some(Parts {
            lead,
            sheet,
            sheet_theirs,
            local,
            local_theirs,
            rest,
        })
    }

    /// The address with the sheet `sheet` and the local id `local`.
    fn with(&self, sheet: &str, local: Option<&str>) -> String {
        let dot = local.map_or_else(String::new, |local| format!(".{local}"));
        format!("{}{sheet}{dot}{}", self.lead, self.rest)
    }

    /// The sheet's address as a reply prints it.
    fn printed(&self) -> String {
        if self.sheet.starts_with(['L', 'M']) {
            self.sheet.to_owned()
        } else {
            format!("s:{}", self.sheet)
        }
    }
}

/// Whether `text` starts with `!`, and what follows it.
fn theirs(text: &str) -> (bool, &str) {
    text.strip_prefix('!').map_or((false, text), |rest| (true, rest))
}

impl Given {
    /// Whether every address given names what it was given for.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Those of `other` as here.
    pub fn extend(&mut self, other: &Given) {
        self.0
            .extend(other.0.iter().map(|(was, moved)| (was.clone(), moved.clone())));
    }

    /// What `by`'s version did to the addresses given before it, `pairs` (each as given, and
    /// what it was given for goes by now), beside what is kept here: an address that already
    /// named another's still stands for what it was first given for, wherever that is now.
    #[must_use]
    pub fn after(&self, pairs: &BTreeMap<String, Option<String>>, by: &str) -> Given {
        let mut out = Given::default();
        for (was, moved) in &self.0 {
            if let Some(now) = moved.now.as_ref().and_then(|now| pairs.get(now)) {
                let moved = Moved {
                    now: now.clone(),
                    by: moved.by.clone(),
                };
                out.0.insert(was.clone(), moved);
            }
        }
        for (was, now) in pairs {
            let first = out.0.get(was).or_else(|| self.0.get(was)).map(|kept| kept.now.clone());
            let moved = Moved {
                now: first.unwrap_or_else(|| now.clone()),
                by: by.to_owned(),
            };
            out.0.insert(was.clone(), moved);
        }
        out
    }

    /// `text`, an address a call sent (or several shapes', parted by commas), against those kept; the
    /// `!`s are read, and taken off.
    #[must_use]
    pub fn sent(&self, text: &str) -> Sent {
        if self.is_empty() && !text.contains('!') {
            return Sent::Address(text.to_owned());
        }
        // (several only where each is a shape's: `256.7/cell0,1` is one)
        let shape = |piece: &str| Parts::of(piece.trim()).is_some_and(|parts| parts.local.is_some());
        if !text.split(',').all(shape) {
            return self.one(text);
        }
        let mut out = Vec::new();
        for piece in text.split(',') {
            match self.one(piece.trim()) {
                Sent::Address(address) => out.push(piece.replacen(piece.trim(), &address, 1)),
                other => return other,
            }
        }
        Sent::Address(out.join(","))
    }

    fn one(&self, text: &str) -> Sent {
        let Some(parts) = Parts::of(text) else {
            return Sent::Address(text.to_owned());
        };
        let sheet = self.0.get(&parts.printed());
        let shape = parts
            .local
            .and_then(|local| self.0.get(&format!("{}.{local}", parts.sheet)));
        if (parts.sheet_theirs && sheet.is_none()) || (parts.local_theirs && shape.is_none()) {
            return Sent::Single(parts.with(parts.sheet, parts.local));
        }
        let doubt = |moved: &Moved, ours: Option<String>, theirs: String| {
            Sent::Doubt(Doubt {
                sent: text.to_owned(),
                ours,
                theirs,
                by: moved.by.clone(),
            })
        };
        if let Some(moved) = sheet.filter(|_| !parts.sheet_theirs) {
            let now = moved.now.as_deref().map(|now| now.strip_prefix("s:").unwrap_or(now));
            return doubt(
                moved,
                now.map(|now| parts.with(now, parts.local)),
                parts.with(&format!("{}!", parts.sheet), parts.local),
            );
        }
        if let (Some(moved), Some(local)) = (shape.filter(|_| !parts.local_theirs), parts.local) {
            let now = moved.now.as_deref().and_then(|now| now.split_once('.'));
            return doubt(
                moved,
                now.map(|(sheet, local)| parts.with(sheet, Some(local))),
                parts.with(parts.sheet, Some(&format!("{local}!"))),
            );
        }
        Sent::Address(parts.with(parts.sheet, parts.local))
    }

    /// The address `address`, of theirs, as a call sends it: with its `!`s.
    #[must_use]
    pub fn theirs(&self, address: &str) -> String {
        match self.one(address) {
            Sent::Doubt(doubt) => doubt.theirs,
            _ => address.to_owned(),
        }
    }

    /// The addresses kept that `text` names, each with who brought what it names now: one
    /// for a shape, a slide or a layout however often it is there.
    #[must_use]
    pub fn named_in(&self, text: &str) -> Vec<(&str, &Moved)> {
        let bytes = text.as_bytes();
        let part_of = |at: Option<&u8>| at.is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'.');
        self.0
            .iter()
            .filter(|(was, _)| {
                let bare = was.strip_prefix("s:").unwrap_or(was);
                let slide = bare.len() < was.len();
                text.match_indices(bare).any(|(at, _)| {
                    let before = at.checked_sub(1).and_then(|k| bytes.get(k));
                    let after = at + bare.len();
                    // (a bare number is an address only after `s:` or before a shape's id)
                    let whole = if bare.contains('.') {
                        !part_of(bytes.get(after)) || bytes.get(after..).is_some_and(|rest| rest.len() < 2)
                    } else {
                        let shape = bytes.get(after) == Some(&b'.');
                        let led = text.get(..at).is_some_and(|head| head.ends_with("s:"));
                        (shape || !part_of(bytes.get(after))) && (shape || led || !slide)
                    };
                    whole && !part_of(before)
                })
            })
            .map(|(was, moved)| (was.as_str(), moved))
            .collect()
    }

    /// As JSON, for the state saved beside the deck.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let entry = |(was, moved): (&String, &Moved)| (was.clone(), json!({"now": moved.now, "by": moved.by}));
        Value::Object(self.0.iter().map(entry).collect::<Map<String, Value>>())
    }

    /// Those [`Given::to_json`] wrote; `None` for anything else.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Given> {
        let entry = |(was, moved): (&String, &Value)| {
            let now = match moved.get("now")? {
                Value::Null => None,
                now => Some(now.as_str()?.to_owned()),
            };
            let by = moved.get("by")?.as_str()?.to_owned();
            Some((was.clone(), Moved { now, by }))
        };
        value.as_object()?.iter().map(entry).collect::<Option<_>>().map(Given)
    }
}

#[cfg(test)]
mod tests;
