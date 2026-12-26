//! The agent view (`ooxml_slides_render::agent`, what `ppt_read_slides` `svg` gives) against
//! pptx2svg 0.3.10's of every slide of the pptx VRT and corpus decks
//! (`frozen/pptx2svg/agent/`), byte for byte; or where it differs as `agent-known.json`
//! admits: a registered decision, its observation, and the exact text 0.3.10 wrote and the
//! text written in its place (once in the view). Every entry must be used.
//!
//! `AGENT_VIEW_DECKS` and `AGENT_VIEW_SVGS` (folders: decks, and 0.3.10's views of them as
//! `frozen_renders.py agents` writes them) compare any other decks the same way, as counts
//! only; `AGENT_VIEW_OUT` writes each view that differs there.

#![allow(clippy::unwrap_used, clippy::panic)]

use ooxml_fonts::testing::repo_office;
use ooxml_opc::{Limits, Package};
use ooxml_oracle::host_replay::{decisions, DECISIONS_FILE};
use ooxml_oracle::slides_text::CLOCK;
use ooxml_slides::Deck;
use ooxml_slides_layout::{resolve_slide, Fitting};
use ooxml_slides_render::{agent_slide, pptx2svg_address, AgentView, SlideFonts};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Each slide's agent view of the deck at `path`, 0.3.10's addresses.
fn views(path: &Path) -> Result<Vec<String>, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let package = Package::open(Arc::from(bytes), &Limits::default()).map_err(|e| e.to_string())?;
    let deck = Deck::read(package).map_err(|e| e.to_string())?;
    let fonts = SlideFonts::of_deck(&deck, repo_office());
    deck.slides()
        .iter()
        .map(|entry| {
            let Some(slide) = resolve_slide(&deck, repo_office(), entry).map_err(|e| e.to_string())? else {
                return Ok(String::new());
            };
            let fitting = Fitting::new(&deck, entry, CLOCK, &fonts.measure, repo_office());
            let address = pptx2svg_address(entry.id);
            let view = AgentView {
                attribute: "data-pptx-id",
                address: &address,
            };
            agent_slide(&deck, entry, &slide, &fitting, &view).map_err(|e| e.to_string())
        })
        .collect()
}

/// How the views of a tree of decks compare.
#[derive(Debug, Default)]
struct Compared {
    decks: usize,
    slides: usize,
    equal: usize,
    /// The slides that differ, as `<deck folder>/slide-NN.svg`.
    different: Vec<String>,
    /// The known entries whose slides differ just as they admit, by index.
    admitted: Vec<usize>,
    /// Decks not compared, and why.
    skipped: Vec<(String, String)>,
}

/// The deck folders below `svgs` (each holding `slide-NN.svg` or `error.txt`).
fn folders(svgs: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = std::fs::read_dir(svgs) else {
        return;
    };
    let mut entries: Vec<PathBuf> = read.map(|e| e.unwrap().path()).filter(|p| p.is_dir()).collect();
    entries.sort();
    for folder in entries {
        let holds = folder.join("slide-01.svg").is_file() || folder.join("error.txt").is_file();
        if holds {
            out.push(folder);
        } else {
            folders(&folder, out);
        }
    }
}

/// A difference `agent-known.json` admits.
struct Known {
    view: String,
    /// 0.3.10's text, as often in the view as the entry's `times` says (1 where it says none).
    python: String,
    rust: String,
}

/// The entries of `agent-known.json`, each checked: its decision registered, its observation
/// there, its text found as often as it says in its frozen view.
fn known(frozen: &Path) -> Vec<Known> {
    let registered = decisions(DECISIONS_FILE).unwrap();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let entries: Vec<Value> =
        serde_json::from_str(&std::fs::read_to_string(frozen.join("agent-known.json")).unwrap()).unwrap();
    entries
        .iter()
        .map(|e| {
            let field = |name: &str| e[name].as_str().unwrap_or_else(|| panic!("{e}: no {name}")).to_owned();
            let decision = field("decision");
            assert!(
                registered.iter().any(|d| d.id == decision),
                "{decision} is not in decisions.toml"
            );
            assert!(root.join(field("observation")).is_file(), "{e}: no observation file");
            assert!(!field("cause").is_empty());
            let known = Known {
                view: field("view"),
                python: field("python"),
                rust: field("rust"),
            };
            let view = std::fs::read_to_string(frozen.join("agent").join(&known.view)).unwrap();
            assert_eq!(
                view.matches(&known.python).count(),
                e["times"].as_u64().map_or(1, |n| usize::try_from(n).unwrap()),
                "{e}: its text is not as often in its view"
            );
            known
        })
        .collect()
}

fn compare(svgs: &Path, decks: &Path, known: &[Known], out: Option<&Path>) -> Compared {
    let mut found = Vec::new();
    folders(svgs, &mut found);
    let mut compared = Compared::default();
    for folder in found {
        let name = folder.strip_prefix(svgs).unwrap().to_string_lossy().into_owned();
        if folder.join("error.txt").is_file() {
            compared.skipped.push((name, "0.3.10 could not read it".into()));
            continue;
        }
        let made = match views(&decks.join(format!("{name}.pptx"))) {
            Ok(made) => made,
            Err(e) => {
                compared.skipped.push((name, e));
                continue;
            }
        };
        compared.decks += 1;
        for (index, made) in made.iter().enumerate() {
            let file = format!("slide-{:02}.svg", index + 1);
            let Ok(frozen) = std::fs::read_to_string(folder.join(&file)) else {
                compared
                    .different
                    .push(format!("{name}/{file} (0.3.10 has no such slide)"));
                continue;
            };
            compared.slides += 1;
            if &frozen == made {
                compared.equal += 1;
                continue;
            }
            let view = format!("{name}/{file}");
            let entries = known.iter().enumerate().filter(|(_, k)| k.view == view);
            let admitted = entries
                .clone()
                .fold(frozen, |text, (_, k)| text.replace(&k.python, &k.rust));
            if admitted == *made {
                compared.admitted.extend(entries.map(|(index, _)| index));
                continue;
            }
            compared.different.push(view);
            if let Some(out) = out {
                let path = out.join(&name).join(&file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, made).unwrap();
            }
        }
    }
    compared
}

#[test]
fn every_frozen_slide_s_agent_view_is_pptx2svg_s() {
    let frozen = Path::new(env!("CARGO_MANIFEST_DIR")).join("frozen/pptx2svg");
    let out = std::env::var_os("AGENT_VIEW_OUT").map(PathBuf::from);
    let known = known(&frozen);
    let compared = compare(&frozen.join("agent"), &frozen.join("decks"), &known, out.as_deref());
    eprintln!(
        "agent views: {} decks, {} slides, {} equal, {} known, {} different",
        compared.decks,
        compared.slides,
        compared.equal,
        compared.admitted.len(),
        compared.different.len()
    );
    assert!(
        compared.decks >= 16 && compared.slides >= 73,
        "the frozen views are there"
    );
    assert!(
        compared.skipped.is_empty(),
        "decks not compared: {:?}",
        compared.skipped
    );
    assert!(
        compared.different.is_empty(),
        "views that differ from 0.3.10's: {:?}",
        compared.different
    );
    for (index, entry) in known.iter().enumerate() {
        assert!(
            compared.admitted.contains(&index),
            "agent-known.json: the entry for {} admits nothing: remove it",
            entry.view
        );
    }
}

/// Any decks' views against 0.3.10's, counts only (`AGENT_VIEW_DECKS`, `AGENT_VIEW_SVGS`).
#[test]
fn other_decks_agent_views_are_counted_where_asked() {
    let (Some(decks), Some(svgs)) = (
        std::env::var_os("AGENT_VIEW_DECKS"),
        std::env::var_os("AGENT_VIEW_SVGS"),
    ) else {
        return;
    };
    let out = std::env::var_os("AGENT_VIEW_OUT").map(PathBuf::from);
    let compared = compare(Path::new(&svgs), Path::new(&decks), &[], out.as_deref());
    eprintln!(
        "agent views: {} decks, {} slides, {} equal, {} different, {} decks skipped",
        compared.decks,
        compared.slides,
        compared.equal,
        compared.different.len(),
        compared.skipped.len()
    );
}
