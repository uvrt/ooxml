//! Owns: the parts an edit relates to and did not make: its commit depends on their being there. An image
//! is shown from a file the deck has with the same bytes ([`Working::show_image`]), a new slide is on a
//! layout it has; whatever the edit, one that such a part goes away beside is prepared again
//! ([`Working::rely_on_related`]), or it would leave a relationship to a part that is gone.
//!
//! Must not: decide what a part relates to.

use super::{Content, Working, WHERE};
use ooxml_opc::name::{normalize, rels_for, rels_owner};
use ooxml_opc::OpcError;
use ooxml_slides::pictures::{with_image_relationship, with_media, with_svg_media};
use ooxml_tools::ToolError;
use std::sync::Arc;

#[allow(clippy::needless_pass_by_value, reason = "map_err hands it over")]
fn internal(error: OpcError) -> ToolError {
    ToolError::internal(error.to_string(), WHERE)
}

impl Working {
    /// The image `data` related from `part`: its file found among the deck's or stored, its
    /// relationship too, both read where they are found. `bitmap`: its extension and type
    /// (`ooxml_slides::pictures::media_kind`); an SVG without. The relationship's id.
    ///
    /// # Errors
    /// An internal error when a part cannot be read, or the content types or relationships are not XML.
    pub fn show_image(
        &mut self,
        part: &str,
        data: &Arc<[u8]>,
        bitmap: Option<(&str, &str)>,
    ) -> Result<String, ToolError> {
        let package = self.package_now()?;
        let stored = match bitmap {
            Some(kind) => with_media(&package, data, kind),
            None => with_svg_media(&package, data),
        };
        let (stored, media) = stored.map_err(internal)?;
        let (related, id) = with_image_relationship(&stored, part, &media).map_err(internal)?;
        for found in [normalize(&media), normalize(&rels_for(part))] {
            self.rely_on(&found);
        }
        self.adopt(&related)?;
        Ok(id)
    }

    /// The commit depends on `part` not being taken away or written whole, where the deck has it.
    fn rely_on(&mut self, part: &str) {
        if self.deck.package().has_part(part) {
            self.reads.there.insert(part.to_owned());
        }
    }

    /// The parts the deck has that a relationships part the edit wrote relates to, and did not before,
    /// relied on.
    ///
    /// # Errors
    /// An internal error when the relationships are not XML.
    pub(super) fn rely_on_related(&mut self) -> Result<(), ToolError> {
        let written = self.written.iter();
        let written = written.filter(|(_, content)| !matches!(content, Content::Removed));
        let sources: Vec<String> = written.filter_map(|(part, _)| rels_owner(part)).collect();
        if sources.is_empty() {
            return Ok(());
        }
        let (was, now) = (self.deck.package().clone(), self.package_now()?);
        for source in sources {
            let had = was.relationships(&source).map_err(internal)?;
            let had: Vec<&str> = had.iter().filter_map(|r| r.target_part.as_deref()).collect();
            let has = now.relationships(&source).map_err(internal)?;
            for target in has.iter().filter_map(|r| r.target_part.as_deref()) {
                if !had.contains(&target) {
                    self.rely_on(&normalize(target));
                }
            }
        }
        Ok(())
    }
}
