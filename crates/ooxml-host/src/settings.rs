//! Owns: a host's settings read from the application's values -- ooxml-edit's `Limits`, by
//! its field names ([`HostSettings::take_limits`]), and the roles its sessions hold
//! ([`HostSettings::take_roles`]) -- for the Python facade and the replay of recorded
//! settings alike.
//!
//! Must not: hold a default of its own (the defaults are [`HostSettings::default`]'s), or
//! take a field silently that it does not read.

use crate::session::HostSettings;
use ooxml_tools::roles::RoleSet;
use ooxml_tools::{GivenCall, Refusal, ToolError};
use serde_json::{Map, Value};
use std::time::Duration;

/// The `Limits` fields the host reads (the rest are the Python host's own: its workers,
/// caches and render deadlines).
pub const LIMIT_FIELDS: &[&str] = &[
    "max_documents",
    "max_total_document_bytes",
    "max_package_bytes",
    "max_parts",
    "max_uncompressed_bytes",
    "max_compression_ratio",
    "max_blob_bytes",
    "max_total_blob_bytes",
    "max_image_bytes",
    "max_image_pixels",
    "max_markdown_chars",
    "max_result_chars",
    "max_list_items",
    "max_images_per_call",
    "max_image_edge",
    "max_cells_per_write",
    "max_pages_per_render",
    "image_budget",
    "image_budget_per_round",
    "image_cache_bytes",
    "version_cache_bytes",
    "picture_cache_bytes",
    "max_batch_ops",
    "max_read_batch_chars",
    "max_read_cells",
    "max_datasets",
    "max_dataset_cells",
    "max_field_bytes",
    "layout_timeout",
    "batch_timeout",
];

impl HostSettings {
    /// The fields of `given` (ooxml-edit's `Limits`, by its field names) the host reads,
    /// taken; those it does not read returned, in the order given.
    ///
    /// # Errors
    /// A field the host reads given a value it cannot be: its name and the value.
    pub fn take_limits(&mut self, given: &Map<String, Value>) -> Result<Vec<String>, String> {
        let mut left = Vec::new();
        for (key, value) in given {
            if !self.take_limit(key, value)? {
                left.push(key.clone());
            }
        }
        Ok(left)
    }

    /// The roles named by `value` (a list of role names) as the sessions' default.
    ///
    /// # Errors
    /// A value that is not a list of role names.
    pub fn take_roles(&mut self, value: &Value) -> Result<(), String> {
        let names: Option<Vec<&str>> = value.as_array().map(|a| a.iter().filter_map(Value::as_str).collect());
        let names = names.ok_or_else(|| format!("roles {value}: a list of role names"))?;
        self.roles = RoleSet::parse(names)?;
        Ok(())
    }

    /// The refusal of an op of `within` (`batch`, `read_batch`) naming `tool`: one of the
    /// application's own tools ([`HostSettings::own_tools`], decision D1), with the op alone
    /// as the way out; `None` for any other tool.
    #[must_use]
    pub fn own_tool_refused(&self, tool: &str, within: &str, retry: &dyn GivenCall) -> Option<ToolError> {
        if !self.own_tools.iter().any(|t| t == tool) {
            return None;
        }
        let message =
            format!("{tool} is the application's own tool, which cannot run inside a {within}: call it alone");
        Some(ToolError::refusal(Refusal::InvalidArguments, message, retry.way_out()).at("tool"))
    }

    /// One `Limits` field: whether the host reads it.
    fn take_limit(&mut self, key: &str, value: &Value) -> Result<bool, String> {
        let bad = || format!("limits.{key} {value}: not a value it takes");
        let count = || value.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(bad);
        let bytes = || value.as_u64().ok_or_else(bad);
        let optional = || if value.is_null() { Ok(None) } else { count().map(Some) };
        let seconds = || {
            value
                .as_f64()
                .filter(|s| *s >= 0.0 && s.is_finite())
                .map(Duration::from_secs_f64)
                .ok_or_else(bad)
        };
        match key {
            "max_documents" => self.documents.max_documents = count()?,
            "max_total_document_bytes" => self.documents.max_total_document_bytes = bytes()?,
            "max_package_bytes" => self.blobs.max_package_bytes = bytes()?,
            "max_parts" => self.blobs.max_parts = count()?,
            "max_uncompressed_bytes" => self.blobs.max_uncompressed_bytes = bytes()?,
            "max_compression_ratio" => self.blobs.max_compression_ratio = bytes()?,
            "max_blob_bytes" => self.blobs.max_blob_bytes = bytes()?,
            "max_total_blob_bytes" => self.blobs.max_total_blob_bytes = bytes()?,
            "max_image_bytes" => self.blobs.max_image_bytes = bytes()?,
            "max_image_pixels" => self.blobs.max_image_pixels = bytes()?,
            "max_markdown_chars" => self.blobs.max_markdown_chars = count()?,
            "max_result_chars" => self.limits.result_chars = count()?,
            "max_list_items" => self.limits.list_items = count()?,
            "max_images_per_call" => self.limits.images_per_call = count()?,
            "max_image_edge" => self.limits.image_edge = value.as_i64().ok_or_else(bad)?,
            "max_cells_per_write" => self.limits.cells_per_write = count()?,
            "max_pages_per_render" => self.limits.pages_per_render = count()?,
            "image_budget" => self.image_budget = optional()?,
            "image_budget_per_round" => self.image_budget_per_round = optional()?,
            "image_cache_bytes" => self.image_cache_bytes = Some(bytes()?),
            "version_cache_bytes" => self.version_cache_bytes = Some(bytes()?),
            "picture_cache_bytes" => self.picture_cache_bytes = count()?,
            "max_batch_ops" => self.max_batch_ops = count()?,
            "max_read_batch_chars" => self.read_batch_chars = count()?,
            "max_read_cells" => self.read_cells = optional()?,
            "max_datasets" => self.datasets.max_datasets = count()?,
            "max_dataset_cells" => self.datasets.max_cells = count()?,
            "max_field_bytes" => self.max_field_bytes = value.as_u64().filter(|&n| n > 0).ok_or_else(bad)?,
            "layout_timeout" => self.layout_timeout = Some(seconds()?),
            "batch_timeout" => self.batch_timeout = seconds()?,
            _ => return Ok(false),
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn takes_the_fields_it_reads_and_names_the_rest() {
        let mut settings = HostSettings::default();
        let given = json!({"max_result_chars": 3000, "image_budget": null, "render_timeout": 20.0,
                           "batch_timeout": 0.5, "max_documents": 2});
        let left = settings.take_limits(given.as_object().unwrap()).unwrap();
        assert_eq!(left, ["render_timeout"]);
        assert_eq!(settings.limits.result_chars, 3000);
        assert_eq!(settings.image_budget, None);
        assert_eq!(settings.batch_timeout, Duration::from_millis(500));
        assert_eq!(settings.documents.max_documents, 2);
        let raised = json!({"max_cells_per_write": 250_000, "max_pages_per_render": 12});
        assert!(settings.take_limits(raised.as_object().unwrap()).unwrap().is_empty());
        assert_eq!(
            (settings.limits.cells_per_write, settings.limits.pages_per_render),
            (250_000, 12)
        );
        let decks = json!({"version_cache_bytes": 1024});
        assert!(settings.take_limits(decks.as_object().unwrap()).unwrap().is_empty());
        assert_eq!(settings.version_cache_bytes, Some(1024));
        let pictures = json!({"picture_cache_bytes": 16 << 20});
        assert!(settings.take_limits(pictures.as_object().unwrap()).unwrap().is_empty());
        assert_eq!(settings.picture_cache_bytes, 16 << 20);
        assert!(settings
            .take_limits(json!({"picture_cache_bytes": -1}).as_object().unwrap())
            .unwrap_err()
            .contains("picture_cache_bytes"));
        let fields = json!({"max_field_bytes": 8 << 20});
        assert!(settings.take_limits(fields.as_object().unwrap()).unwrap().is_empty());
        assert_eq!(settings.max_field_bytes, 8 << 20);
        for key in LIMIT_FIELDS {
            let mut settings = HostSettings::default();
            let one = Map::from_iter([((*key).to_owned(), json!(1))]);
            assert!(settings.take_limits(&one).unwrap().is_empty(), "{key}");
        }
    }

    #[test]
    fn refuses_a_value_a_field_cannot_be() {
        let mut settings = HostSettings::default();
        let given = json!({"max_result_chars": "many"});
        let error = settings.take_limits(given.as_object().unwrap()).unwrap_err();
        assert!(error.contains("max_result_chars"), "{error}");
        let error = settings
            .take_limits(json!({"max_field_bytes": 0}).as_object().unwrap())
            .unwrap_err();
        assert!(error.contains("max_field_bytes"), "{error}");
        assert!(settings.take_roles(&json!(["review"])).is_ok());
        assert!(settings.take_roles(&json!(["nobody"])).is_err());
    }
}
