//! Owns: whether a part an edit adds relies on its extension's `Default` in the content
//! types staying ([`read`]): the edit then depends on no part so named being taken away
//! beside it ([`crate::Key::NamedGone`]), since another edit's release drops that `Default`
//! once no part is so named.
//!
//! Must not: write anything, or read any part but the content types and the package's
//! relationships.

use crate::Result;
use ooxml_opc::name::normalize;
use ooxml_opc::release::{extension_of, lasting_extensions};
use ooxml_opc::Package;
use std::sync::Arc;

/// The extension (lower case) whose `Default` types `part` where `base`, the version the
/// edit began on, has no such part and no `Override` for it; `None` for a part `base` has,
/// one an `Override` types, one no `Default` types, and one of
/// [`lasting_extensions`] (whose `Default` no release drops).
///
/// # Errors
/// When the content types are not XML.
pub(super) fn read(base: &Package, part: &str) -> Result<Option<Arc<str>>> {
    let part = normalize(part);
    if base.has_part(&part) {
        return Ok(None);
    }
    let Some(extension) = extension_of(&part) else {
        return Ok(None);
    };
    let declared = base.content_types()?;
    let typed_by_default = !declared.overrides.iter().any(|(name, _)| *name == part)
        && declared.defaults.iter().any(|(e, _)| e.to_lowercase() == extension);
    if !typed_by_default || lasting_extensions(base).contains(&extension) {
        return Ok(None);
    }
    Ok(Some(Arc::from(extension)))
}
