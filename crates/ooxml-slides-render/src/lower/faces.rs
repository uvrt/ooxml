//! Owns: the face each run's East Asian text is drawn in, named in the run so the painter's
//! font stack leads with it: the run's East Asian face where it has the characters, else the
//! face PowerPoint falls back to (`ooxml_fonts::fallback::POWERPOINT`: Yu Gothic where the run
//! names none, as Windows PowerPoint draws it -- fallback-follows-windows-2026-12-03; pptx2svg
//! 0.3.10 named the Mac's MS Gothic or MS Mincho by the Latin face's PANOSE). The measurer
//! measures the same characters in the same face, so what is drawn is what was laid out.
//!
//! Must not: decide a face for any other script (their fallback is the measurer's alone), or
//! change a run without Han, kana or Hangul.

use ooxml_drawingml::drawable::TextBody;
use ooxml_fonts::fallback::{fallback_script, FallbackScript, POWERPOINT};

/// `body`'s runs with East Asian text, each naming the face that draws it.
pub fn name_east_asian_faces(body: &mut TextBody) {
    for run in body.paragraphs.iter_mut().flat_map(|p| p.runs.iter_mut()) {
        let Some(ch) = run
            .text
            .chars()
            .find(|c| matches!(fallback_script(*c), Some(FallbackScript::Han | FallbackScript::Hangul)))
        else {
            continue;
        };
        let named = run.properties.font_family_ea.as_deref();
        if let Some(face) = POWERPOINT.drawn_face(ch, named).filter(|f| Some(*f) != named) {
            run.properties.font_family_ea = Some(face.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::name_east_asian_faces;
    use ooxml_drawingml::drawable::{Paragraph, RunProperties, TextBody, TextRun};

    fn body(text: &str, ea: Option<&str>) -> TextBody {
        let run = TextRun {
            text: text.to_owned(),
            properties: RunProperties {
                font_family: Some("Calibri".into()),
                font_family_ea: ea.map(str::to_owned),
                ..RunProperties::default()
            },
        };
        TextBody {
            paragraphs: vec![Paragraph {
                runs: vec![run],
                ..Paragraph::default()
            }],
            ..TextBody::default()
        }
    }

    fn face(body: &TextBody) -> Option<&str> {
        body.paragraphs[0].runs[0].properties.font_family_ea.as_deref()
    }

    /// Japanese no named face draws falls to Yu Gothic (Windows), under a named face that
    /// lacks it to MS Gothic; a face that has it keeps it; Latin text is left alone.
    #[test]
    fn east_asian_text_names_the_face_that_draws_it() {
        let mut unnamed = body("たいとる", None);
        name_east_asian_faces(&mut unnamed);
        assert_eq!(face(&unnamed), Some("Yu Gothic"));
        let mut latin = body("たいとる", Some("Calibri"));
        name_east_asian_faces(&mut latin);
        assert_eq!(face(&latin), Some("MS Gothic"));
        let mut own = body("たいとる", Some("MS Mincho"));
        name_east_asian_faces(&mut own);
        assert_eq!(face(&own), Some("MS Mincho"));
        let mut plain = body("title", None);
        name_east_asian_faces(&mut plain);
        assert_eq!(face(&plain), None);
    }
}
