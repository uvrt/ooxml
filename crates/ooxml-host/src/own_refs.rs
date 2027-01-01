//! Owns: a call's references to its own document (`{{slide:$intro}}`: [`Format::own_prefixes`]): what
//! they are read with ([`OwnRefs`]), and what each writes ([`own_value`]).
//!
//! Must not: know what an address of a format names (its document does).

use crate::values::Open;
use ooxml_session::facts::{not_own, OwnValue};
use ooxml_session::{CallRefs, Format, RefTable};
use ooxml_store::OpTxn;
use ooxml_tools::{GivenCall, ToolError};
use std::sync::Arc;

/// What a call's own references (`{{slide:$intro}}`: [`Format::own_prefixes`]) are read
/// with: the call's refs, which resolve a `$ref` in a name, and, in a host's batch, the
/// transaction whose version the op reads.
#[derive(Clone, Copy)]
pub(crate) struct OwnRefs<'a> {
    /// The call's (or its batch's) refs.
    pub(crate) refs: &'a CallRefs,
    /// The batch's transaction of the call's document, where it runs in one.
    pub(crate) txn: Option<&'a dyn OpTxn>,
}

/// What the own reference `prefix` + `name` (`field`'s) writes in the call's document `doc`
/// (the dispatcher's `_own_fact`): `name`'s `$ref` resolved with the call's refs (`table`:
/// the document's), read by its format at the version the op reads; refused where its
/// format resolves no such reference, naming the kinds whose documents do.
pub(crate) fn own_value(
    formats: &[Arc<dyn Format>],
    opens: &[Open],
    (doc, own, table): (Option<&str>, Option<OwnRefs<'_>>, Option<&RefTable>),
    (prefix, name, field): (&str, &str, &str),
    retry: &dyn GivenCall,
) -> Result<OwnValue, ToolError> {
    let open = doc.and_then(|d| opens.iter().find(|o| o.handle == d));
    let refused = || {
        let mut takers: Vec<String> = formats
            .iter()
            .filter(|f| f.own_prefixes().iter().any(|p| p == prefix))
            .map(|f| f.kind().as_str().to_owned())
            .collect();
        takers.sort();
        let takers: Vec<&str> = takers.iter().map(String::as_str).collect();
        let kind = open.map(|o| o.format.kind().as_str().to_owned());
        not_own(
            &format!("{prefix}{name}"),
            prefix,
            kind.as_deref(),
            &takers,
            field,
            None,
            retry,
        )
    };
    let Some(open) = open.filter(|o| o.format.own_prefixes().iter().any(|p| p == prefix)) else {
        return Err(refused());
    };
    let name = match own.filter(|_| name.starts_with('$')) {
        Some(own) => own.refs.resolve_ref(name, &open.handle, table, Some(field), retry)?.0,
        None => name.to_owned(),
    };
    let at_field = |error: ToolError| {
        if error.field().is_none() {
            error.at(field)
        } else {
            error
        }
    };
    match open.doc.own_fact(&open.at, own.and_then(|o| o.txn), prefix, &name) {
        Some(Ok((text, fields))) => Ok(OwnValue { name, text, fields }),
        Some(Err(error)) => Err(at_field(error)),
        None => Err(refused()),
    }
}
