//! Owns: which characters a text's face lacks, and what PowerPoint does with them
//! ([`TableMeasurer::lacked`]), for whoever tells an agent of them.
//!
//! A face answers for itself only: by its own file, or by what the packs hold of its `cmap`
//! (`ooxml_fonts::covers`, `has_sign`). A family nothing is known of, though measured by a
//! stand-in's table, and a character neither answers for, are not said to lack anything. What
//! PowerPoint does is told only where it was measured.
//!
//! Must not: measure a text, or draw one.

use super::TableMeasurer;
use ooxml_fonts::fallback::has_sign;
use ooxml_fonts::invisible::{measured, Measured};
use ooxml_fonts::symbols::symbol_face;
use ooxml_fonts::{covers, fallback_cluster, Fallback, FallbackScript, Slot};
use ooxml_text::script::is_private_use;
use ooxml_text::Faces;

/// A character the face of its text lacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lacked<'a> {
    /// The face: the one of the character's slot, else the text's Latin face.
    pub font: &'a str,
    /// What it falls back by, where the fallback has a table for it.
    pub script: Option<FallbackScript>,
    /// The face PowerPoint draws it in.
    pub drawn_in: Option<&'static str>,
    /// What PowerPoint does with it, of a character that shows nothing and the no-break hyphen.
    pub does: Option<Measured>,
}

impl TableMeasurer {
    /// What the face of a text set in `faces` lacks of `cluster` (`ooxml_text::script::clusters`):
    /// its first character, or nothing. A private-use character is its symbol face's
    /// affair, not told here; an ASCII one every face of letters has.
    #[must_use]
    pub fn lacked<'a>(&self, cluster: &str, faces: Faces<'a>) -> Option<Lacked<'a>> {
        let order = self.glyph_fallback?;
        let untold = |ch: &char| ch.is_ascii() || ch.is_control() || is_private_use(*ch);
        let ch = cluster.chars().next().filter(|ch| !untold(ch))?;
        let latin = faces.latin?;
        let script = fallback_cluster(cluster);
        let named = match script {
            Some(FallbackScript::Han | FallbackScript::Hangul) => faces.east_asian,
            Some(
                FallbackScript::Arabic | FallbackScript::Hebrew | FallbackScript::Thai | FallbackScript::Devanagari,
            ) => faces.complex,
            _ => Some(latin),
        };
        let font = named.unwrap_or(latin);
        if self.has(font, ch) != Some(false) {
            return None;
        }
        let slot = named.map_or(Slot::Empty, |_| Slot::Stated);
        Some(Lacked {
            font,
            script,
            drawn_in: script.and_then(|s| order.for_script(s, slot)).map(Fallback::family),
            does: measured(ch, font),
        })
    }

    /// Whether `family`'s own face has `ch`; `None` where that is not known.
    fn has(&self, family: &str, ch: char) -> Option<bool> {
        if symbol_face(family).is_some() {
            return None;
        }
        self.file_has(family, ch)
            .or_else(|| covers(family, ch))
            .or_else(|| has_sign(family, ch))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{POWERPOINT, WORD};
    use ooxml_drawingml::units::PX_PER_PT;
    use ooxml_fonts::testing::repo_office_tables;
    use ooxml_text::{DrawingMeasure, Style};

    fn latin(name: &str) -> Faces<'_> {
        Faces {
            latin: Some(name),
            ..Faces::default()
        }
    }

    fn em(measure: &TableMeasurer, text: &str, face: &str, style: Style) -> f64 {
        measure.width(text, 1.0 / PX_PER_PT, style, latin(face))
    }

    /// `powerpoint/observations/no-room.json`, `characters`: what each adds to the distance of two
    /// letters, em, read off PowerPoint's window (a pixel is an 80th of an em). A soft hyphen the
    /// face has takes no room either; a no-break hyphen is as wide as the hyphen, and kerned as it.
    #[test]
    fn what_shows_nothing_has_the_room_powerpoint_gives_it() {
        let powerpoint = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
        let hyphens = [
            ("Open Sans", 0.321, 0.571),
            ("Calibri", 0.308, 0.5),
            ("Aptos", 0.342, 0.533),
        ];
        for (face, hyphen, minus) in hyphens {
            for style in [Style::REGULAR, Style::BOLD, Style::ITALIC] {
                let room =
                    |ch: &str| em(&powerpoint, &format!("H{ch}H"), face, style) - em(&powerpoint, "HH", face, style);
                for ch in ["\u{2060}", "\u{200B}", "\u{200D}", "\u{AD}"] {
                    assert!(room(ch).abs() < 1e-9, "{face} {ch:?}");
                }
                let dot = if face == "Aptos" { 0.6 } else { 0.0 };
                assert!((room("\u{FEFF}") - dot).abs() < 1e-9, "{face}");
                assert_eq!(room("\u{2011}"), room("-"), "{face}");
            }
            let own = |ch| em(&powerpoint, ch, face, Style::REGULAR);
            assert!((own("\u{2011}") - hyphen).abs() < 0.013, "{face} {}", own("\u{2011}"));
            assert!((own("\u{2212}") - minus).abs() < 0.013, "{face} {}", own("\u{2212}"));
        }
        let kern = |left, right| powerpoint.kern_between(left, right, 20.0, Style::REGULAR, latin("Lato"));
        assert_eq!(kern("T", "\u{2011}"), kern("T", "-"));
        assert_eq!(
            powerpoint.fallback_face("\u{FEFF}", latin("Aptos")),
            Some("Courier New")
        );
        assert_eq!(powerpoint.fallback_face("\u{2060}", latin("Aptos")), None);
        // Word's drawn text is not measured: as before
        let word = TableMeasurer::for_rules(&WORD, repo_office_tables());
        assert!(em(&word, "\u{2060}", "Calibri", Style::REGULAR) > 0.4);
    }

    #[test]
    fn a_face_is_said_to_lack_what_it_lacks_and_no_more() {
        let powerpoint = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
        let drawn_in = |cluster: &str, faces| powerpoint.lacked(cluster, faces).map(|l| l.drawn_in);
        // Open Sans by its file, Calibri by the pack
        assert_eq!(drawn_in("→", latin("Open Sans")), Some(Some("Times New Roman")));
        assert_eq!(drawn_in("✓", latin("Open Sans")), Some(Some("Segoe UI Symbol")));
        assert_eq!(drawn_in("→", latin("Calibri")), None);
        assert_eq!(drawn_in("ж", latin("Calibri")), None);
        // no other face is known to draw a thin space Aptos lacks
        assert_eq!(drawn_in("\u{2009}", latin("Aptos")), Some(None));
        let does = |cluster: &str, face| powerpoint.lacked(cluster, latin(face)).and_then(|l| l.does);
        assert!(does("\u{2060}", "Open Sans").is_some_and(|d| !d.seen));
        assert!(does("\u{FEFF}", "Aptos").is_some_and(|d| d.seen));
        // Carlito, which stands in for Calibri, lacks the soft hyphen; Calibri has it
        for own in ["\u{AD}", "\u{FEFF}", "\u{200B}", "a", "é", "\u{F06E}"] {
            assert_eq!(powerpoint.lacked(own, latin("Calibri")), None, "{own:?}");
        }
        // nothing is known of these faces, and a symbol face is not asked
        for face in ["Nosuch Sans", "Wingdings"] {
            for ch in ["\u{2060}", "→", "ж", "漢"] {
                assert_eq!(powerpoint.lacked(ch, latin(face)), None, "{face} {ch:?}");
            }
        }
    }

    /// East Asian and complex scripts are asked of the face of their slot, where one is named.
    #[test]
    fn a_script_is_asked_of_its_own_slot() {
        let powerpoint = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
        let lacked = powerpoint.lacked("漢", latin("Calibri")).unwrap();
        assert_eq!((lacked.font, lacked.drawn_in), ("Calibri", Some("Yu Gothic")));
        let faces = |east_asian| Faces {
            east_asian: Some(east_asian),
            ..latin("Calibri")
        };
        assert_eq!(powerpoint.lacked("漢", faces("MS Mincho")), None);
        let lacked = powerpoint.lacked("漢", faces("Arial")).unwrap();
        assert_eq!((lacked.font, lacked.drawn_in), ("Arial", Some("MS Gothic")));
    }
}
