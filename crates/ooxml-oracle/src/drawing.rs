//! Owns: the golden harness' SVG document (ooxml-common's `tests/goldens.py`,
//! `svg_document` and `stable`): drawable elements painted by `ooxml-render` under an
//! application's rules, one element a line, the notes as comments, the resources in a
//! `defs` element a line each, and every embedded PNG written as its pixels' fingerprint.
//!
//! Must not: be used by any library; it is a test instrument.

use crate::pixels::stable;
use ooxml_base::pyfmt::general;
use ooxml_drawingml::drawable::Element;
use ooxml_fonts::testing::repo_office_tables;
use ooxml_render::{render_element, table_measurer, Painter, POWERPOINT, WORD};

/// `elements` painted into one document of `width_emu` by `height_emu`.
pub fn document(elements: &[Element], width_emu: f64, height_emu: f64, rules: &str, notes: &[String]) -> String {
    let rules = if rules == "word" { WORD } else { POWERPOINT };
    let measurer = table_measurer(&rules, repo_office_tables());
    let mut painter = Painter::new(rules, &measurer, repo_office_tables());
    let body: Vec<String> = elements
        .iter()
        .map(|e| letters_joined(&render_element(e, &mut painter).to_svg()))
        .collect();
    let (width, height) = (width_emu / 914_400.0 * 96.0, height_emu / 914_400.0 * 96.0);
    let (w, h) = (general(width, 6), general(height, 6));
    let mut lines = vec![format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" viewBox=\"0 0 {w} {h}\" width=\"{w}\" height=\"{h}\">"
    )];
    lines.extend(notes.iter().map(|n| format!("<!-- {n} -->")));
    if !painter.defs.is_empty() {
        lines.push("<defs>".into());
        lines.extend(painter.defs.iter().map(ooxml_scene::markup::Element::to_svg));
        lines.push("</defs>".into());
    }
    lines.extend(body.into_iter().filter(|b| !b.is_empty()));
    lines.push("</svg>".into());
    stable(&(lines.join("\n") + "\n"))
}

/// `svg` without what each text of a slide says of ligatures, as 0.3.10 wrote it (decision
/// text-letters-apart-2026-12-24; `tests/integration/anchor_insets.rs` holds what is said).
#[must_use]
pub fn letters_joined(svg: &str) -> String {
    svg.replace(" style=\"font-variant-ligatures:none\"", "")
        .replace(" style=\"font-variant-ligatures:normal\"", "")
}
