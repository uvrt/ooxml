//! Owns: the serde machinery the typed fields' readers share ([`super::table_rows`],
//! [`super::cells_in`]): a [`Part`] of a field read by one visitor from text or from a
//! `Value` alike ([`Seed`]), an array of parts ([`array_of`]), a member's name read as one of
//! a field's names ([`NameSeed`]), the rest of an array or an object read past.
//!
//! Must not: take what the schema's walk refuses: a part that is not of its form is `None`.

use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use std::fmt;
use std::marker::PhantomData;

/// A part of a typed field: what it takes of an array and of an object (`None` where the walk
/// would refuse, the rest only read past); any other JSON it does not take.
pub(super) trait Part {
    /// What it takes.
    type Out;

    /// Of an array.
    fn of_seq<'de, A: SeqAccess<'de>>(seq: A) -> Result<Option<Self::Out>, A::Error> {
        drain_seq(seq)?;
        Ok(None)
    }

    /// Of an object.
    fn of_map<'de, A: MapAccess<'de>>(map: A) -> Result<Option<Self::Out>, A::Error> {
        drain_map(map)?;
        Ok(None)
    }
}

/// Reads a [`Part`] (from text or a `Value`, one visitor for both).
pub(super) struct Seed<P>(PhantomData<P>);

impl<P> Seed<P> {
    pub(super) fn new() -> Self {
        Seed(PhantomData)
    }
}

impl<'de, P: Part> DeserializeSeed<'de> for Seed<P> {
    type Value = Option<P::Out>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de, P: Part> Visitor<'de> for Seed<P> {
    type Value = Option<P::Out>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a typed field")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
        P::of_seq(seq)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        P::of_map(map)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok(None)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
        Ok(None)
    }
}

/// An array of `P`s: each taken, or none where one is not.
pub(super) fn array_of<'de, P: Part, A: SeqAccess<'de>>(mut seq: A) -> Result<Option<Vec<P::Out>>, A::Error> {
    let mut items = Vec::with_capacity(seq.size_hint().unwrap_or(0));
    while let Some(item) = seq.next_element_seed(Seed::<P>::new())? {
        let Some(item) = item else {
            drain_seq(seq)?;
            return Ok(None);
        };
        items.push(item);
    }
    Ok(Some(items))
}

/// A field's member names.
pub(super) trait Names: Sized {
    /// The member `name` names, if any.
    fn named(name: &str) -> Option<Self>;
}

/// A member's name: one of `N`, `None` for another name.
pub(super) struct NameSeed<N>(PhantomData<N>);

impl<N> NameSeed<N> {
    pub(super) fn new() -> Self {
        NameSeed(PhantomData)
    }
}

impl<'de, N: Names> DeserializeSeed<'de> for NameSeed<N> {
    type Value = Option<N>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_str(self)
    }
}

impl<N: Names> Visitor<'_> for NameSeed<N> {
    type Value = Option<N>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a name")
    }

    fn visit_str<E: serde::de::Error>(self, name: &str) -> Result<Self::Value, E> {
        Ok(N::named(name))
    }
}

/// The rest of a sequence read past (still read: a fault later in the text is no JSON).
pub(super) fn drain_seq<'de, A: SeqAccess<'de>>(mut seq: A) -> Result<(), A::Error> {
    while seq.next_element::<IgnoredAny>()?.is_some() {}
    Ok(())
}

/// The rest of a map read past.
pub(super) fn drain_map<'de, A: MapAccess<'de>>(mut map: A) -> Result<(), A::Error> {
    while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
    Ok(())
}
