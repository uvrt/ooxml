//! Owns: the alike texts of one chart or diagram as one entry ([`Alikes`]): the first of them with
//! how many there are (`count`), out of how many of its part where some read (`of`).
//!
//! Must not: weigh a text.

use super::Contrast;

/// What a text of a chart or a diagram is alike by: its kind of part, and of which axis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) struct Scope(pub &'static str, pub &'static str);

/// The texts of one chart or diagram, as they are weighed.
#[derive(Default)]
pub(super) struct Alikes {
    /// How many texts each part has.
    all: Vec<(Scope, usize)>,
    low: Vec<Contrast>,
}

impl Alikes {
    /// A text of `scope`, what of it is `low`: its words, symbols of its, nothing.
    pub fn add(&mut self, scope: Scope, low: Vec<Contrast>) {
        match self.all.iter_mut().find(|(other, _)| *other == scope) {
            Some((_, count)) => *count += 1,
            None => self.all.push((scope, 1)),
        }
        for found in low {
            let found = Contrast {
                scope: Some(scope),
                count: 1,
                ..found
            };
            match self.low.iter_mut().find(|other| other.alike(&found)) {
                Some(first) => first.count += 1,
                None => self.low.push(found),
            }
        }
    }

    /// Each entry with its scope, in the order of the texts.
    pub fn into_found(self) -> Vec<(Scope, Contrast)> {
        let all = self.all;
        let told = |mut found: Contrast| {
            let scope = found.scope?;
            found.of = all.iter().find(|(other, _)| *other == scope).map_or(0, |(_, n)| *n);
            Some((scope, found))
        };
        self.low.into_iter().filter_map(told).collect()
    }
}
