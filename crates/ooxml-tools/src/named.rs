//! Owns: the two argument types of values a call names once and uses often (`ppt_set_text`'s
//! `styles`, decision named-formats-2026-12-29): [`Named`], an object of free names whose
//! values are all of one type; and [`NameOr`], one of those names, or in its place the value
//! itself.
//!
//! Must not: look a name up (the tool does), or validate ([`crate::validate`] does).

use crate::arg_path::ArgPath;
use crate::schema::{Kind, Schema, StringNode};
use crate::types::{ArgError, ArgType};
use serde_json::Value;

/// Values by name, in the order given. The definition sent shows a free-form object, so only a
/// tool never sent strict takes one; each value is validated as a `T` all the same.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Named<T>(pub Vec<(String, T)>);

impl<T: ArgType> ArgType for Named<T> {
    fn schema() -> Schema {
        Schema::new(Kind::Named(Box::new(T::schema())))
    }

    fn definition_problems() -> Vec<String> {
        T::definition_problems()
    }

    fn from_arg_at(value: &Value, at: ArgPath<'_>) -> Result<Self, ArgError> {
        let map = value.as_object().ok_or_else(|| ArgError::new(at, "an object"))?;
        map.iter()
            .map(|(name, value)| Ok((name.clone(), T::from_arg_at(value, at.name(name))?)))
            .collect::<Result<_, _>>()
            .map(Named)
    }
}

/// A name, or in its place the value it would name. The definition sent shows a string.
#[derive(Debug, Clone, PartialEq)]
pub enum NameOr<T> {
    /// A name.
    Name(String),
    /// The value itself.
    Given(Box<T>),
}

impl<T: ArgType> ArgType for NameOr<T> {
    fn schema() -> Schema {
        Schema::new(Kind::String(StringNode {
            or_object: Some(Box::new(T::schema())),
            ..StringNode::default()
        }))
    }

    fn definition_problems() -> Vec<String> {
        T::definition_problems()
    }

    fn from_arg_at(value: &Value, at: ArgPath<'_>) -> Result<Self, ArgError> {
        match value {
            Value::String(name) => Ok(Self::Name(name.clone())),
            other => T::from_arg_at(other, at).map(|given| Self::Given(Box::new(given))),
        }
    }
}
