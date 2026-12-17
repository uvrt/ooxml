//! Owns: the mark a redline copy carries, a slide tag of its own ([`REDLINE_TAG`], kept as
//! [`crate::provenance::tags`] keeps a slide's tags): `{"v":1,"kind":...,"of":...,"save":...,
//! "base":...}` -- what the copy shows ([`Kind`]), the `p:sldId` of the slide it is a copy of
//! (in the deck saved for `changed` and `new`, in the base for `removed`), the save that wrote
//! it and the base it was compared with; read ([`read`]) and written ([`stored`]).
//!
//! Must not: decide which slides are copies (`super`), or read a mark of another version as
//! this one's: a record of another `v`, or one that does not parse, is no mark.

use crate::provenance::tags::{slide_stored, slide_value};
use crate::SlidesError;
use ooxml_opc::Package;
use serde_json::Value;

/// The slide tag a redline copy carries. Upper case: PowerPoint upper-cases tag names.
pub const REDLINE_TAG: &str = "UVRT_REDLINE";
/// The mark's record version.
pub const VERSION: u64 = 1;

/// What a redline copy shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// A slide both versions have, marked against the base.
    Changed,
    /// A slide only the saved version has, all of it inserted.
    New,
    /// A slide only the base has, all of it struck.
    Removed,
}

impl Kind {
    /// Its name in the record.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Changed => "changed",
            Self::New => "new",
            Self::Removed => "removed",
        }
    }

    /// The kind named `name`.
    #[must_use]
    pub fn named(name: &str) -> Option<Kind> {
        [Self::Changed, Self::New, Self::Removed]
            .into_iter()
            .find(|k| k.name() == name)
    }
}

/// A redline copy's mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// What the copy shows.
    pub kind: Kind,
    /// The `p:sldId` of the slide it is a copy of.
    pub of: u32,
    /// The save that wrote it: `<nonce>-<seq>`.
    pub save: String,
    /// The base it was compared with: a prefix of the base's SHA-256.
    pub base: String,
}

impl Marker {
    /// The tag's value: the record, its keys in this order.
    #[must_use]
    pub fn record(&self) -> String {
        let text = |value: &str| Value::from(value).to_string();
        format!(
            r#"{{"v":{VERSION},"kind":{},"of":{},"save":{},"base":{}}}"#,
            text(self.kind.name()),
            self.of,
            text(&self.save),
            text(&self.base)
        )
    }

    /// The mark `record` keeps; `None` where it is not a version-1 record.
    #[must_use]
    pub fn parse(record: &str) -> Option<Marker> {
        let value: Value = serde_json::from_str(record).ok()?;
        if value.get("v")?.as_u64()? != VERSION {
            return None;
        }
        Some(Marker {
            kind: Kind::named(value.get("kind")?.as_str()?)?,
            of: u32::try_from(value.get("of")?.as_u64()?).ok()?,
            save: value.get("save")?.as_str()?.to_owned(),
            base: value.get("base")?.as_str()?.to_owned(),
        })
    }
}

/// The mark of the slide `part`; `None` where it carries none.
///
/// # Errors
/// Where a part is not XML.
pub fn read(package: &Package, part: &str) -> Result<Option<Marker>, SlidesError> {
    Ok(slide_value(package, part, REDLINE_TAG)?.and_then(|record| Marker::parse(&record)))
}

/// `package` with the slide `part` carrying `marker` (`None`: none).
///
/// # Errors
/// Where a part is not XML, or the slide has no `p:cSld`.
pub fn stored(package: &Package, part: &str, marker: Option<&Marker>) -> Result<Package, SlidesError> {
    let record = marker.map(Marker::record);
    let stored = slide_stored(package, part, REDLINE_TAG, record.as_deref())?;
    Ok(stored.package.unwrap_or_else(|| package.clone()))
}
