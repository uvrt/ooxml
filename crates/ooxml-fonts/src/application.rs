//! Owns: the one decision between a face an application supplies (`font_dirs`,
//! `OOXML_FONT_DIRS`) and the same face in the font package (decision
//! application-fonts-first-2026-12-29): the application's is used, face by face, for measuring
//! and for drawing ([`merged`]). A supplied static file takes the place of its one cut, a
//! variable one of every weight on its axis; the package's other cuts of the family stay, its
//! variable faces at the weights left. Where the family is one the package draws in a face of the
//! same widths (Calibri in Carlito), that face's cuts stand in for the ones not supplied. And
//! what is told of it ([`said`]), and the files a rasteriser is handed for it ([`drawn`]).
//!
//! Must not: read a font file, or measure (the tables are [`crate::folders`]').

use crate::folders::has_own_table;
use crate::scan::{FaceSummary, FoundBy};
use crate::substitutes::{family_key, substitution_for};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

/// One face of some folders, and what of it is used.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    /// Its file.
    pub path: Arc<str>,
    /// Its number in the file.
    pub number: usize,
    /// What its names find it by.
    pub found: Arc<FoundBy>,
    /// What a rasteriser files it under.
    pub filed: Arc<FaceSummary>,
    /// Whether it is the font package's (of an application's folders merged with it).
    pub package: bool,
    /// The weights a variable face is used at, multiples of 100, where another file has the
    /// others (`None`: every one).
    pub weights: Option<Arc<[u16]>>,
    /// The family it stands in for (`None`: its own).
    pub stands_for: Option<Arc<str>>,
}

impl Entry {
    /// The nearest weight to `wanted` a variable face is used at; `None` for a static one.
    pub fn nearest(&self, wanted: u16) -> Option<u16> {
        match (&self.weights, self.found.axis) {
            (Some(weights), _) => weights.iter().copied().min_by_key(|w| w.abs_diff(wanted)),
            (None, Some((least, _, most))) => Some(wanted.clamp(least, most)),
            (None, None) => None,
        }
    }

    /// How far it is from `wanted`: a face used at some weights by the nearest of them, any other
    /// by its class.
    pub fn distance(&self, wanted: u16) -> u16 {
        let used = self.weights.as_ref().and_then(|_| self.nearest(wanted));
        used.unwrap_or(self.found.weight).abs_diff(wanted)
    }

    /// Whether it is used at `weight`.
    pub fn used_at(&self, weight: u16) -> bool {
        self.weights.as_ref().is_none_or(|w| w.contains(&hundred(weight)))
    }

    /// The families a rasteriser finds it under.
    pub fn families(&self) -> impl Iterator<Item = &str> {
        let own = if self.stands_for.is_some() {
            &[][..]
        } else {
            &self.filed.families[..]
        };
        self.stands_for
            .as_deref()
            .into_iter()
            .chain(own.iter().map(String::as_str))
    }

    fn keys(&self) -> impl Iterator<Item = String> + '_ {
        self.families().map(family_key)
    }

    /// Whether it has `weight` in the place of another file's face.
    fn covers(&self, weight: u16) -> bool {
        match self.found.axis {
            Some((least, _, most)) => (least..=most).contains(&weight),
            None => hundred(self.found.weight) == hundred(weight),
        }
    }
}

/// `weight` as the nearest multiple of 100 a drawing can ask for.
fn hundred(weight: u16) -> u16 {
    ((weight.min(950) + 50) / 100 * 100).clamp(100, 900)
}

/// The weights a drawing can ask a variable face with this axis for.
fn steps((least, _, most): (u16, u16, u16)) -> impl Iterator<Item = u16> {
    (1..10).map(|k| k * 100).filter(move |w| (least..=most).contains(w))
}

/// The family of the font package that stands in for the one with `key` at the same widths.
fn stand_in(key: &str) -> Option<String> {
    let row = substitution_for(key)?;
    let own = family_key(&row.office) == key && row.same_metrics && !row.caveat && !row.east_asian;
    let substitute = family_key(&row.substitute);
    (own && substitute != key).then_some(substitute)
}

/// Whether a static `supplied` face is the cut `face`, the package's, is at `weight`: they have a
/// name of their own in common, spaces and hyphens aside. A Display cut is of its regular's
/// typographic family, weight and style, and is another face.
fn same_cut(supplied: &Entry, face: &Entry, weight: u16) -> bool {
    let plain = |name: &String| name.replace([' ', '-'], "");
    let theirs: HashSet<String> = supplied.found.full.iter().map(plain).collect();
    let instances = face
        .found
        .instances
        .iter()
        .filter(|(_, w)| hundred(*w) == hundred(weight));
    let own = face.found.full.iter().filter(|_| face.found.axis.is_none());
    own.chain(instances.map(|(name, _)| name))
        .any(|n| theirs.contains(&plain(n)))
}

/// What of `face`, the package's, is used beside `supplied`, the application's faces of its
/// family (or, where `stands_in`, of the one it stands in for, whose cuts have other names):
/// `None` nothing, `Some(None)` all of it, else the weights left.
fn left(face: &Entry, supplied: &[&Arc<Entry>], stands_in: bool) -> Option<Option<Arc<[u16]>>> {
    let (found, css) = (&face.found, face.filed.css);
    let alike: Vec<&&Arc<Entry>> = supplied
        .iter()
        .filter(|s| s.found.italic == found.italic && s.filed.css.1 == css.1)
        .collect();
    if alike.is_empty() {
        return Some(None);
    }
    let is_cut = |s: &Entry, w: u16| stands_in || s.found.axis.is_some() || same_cut(s, face, w);
    let covered = |w: u16| alike.iter().any(|s| s.covers(w) && is_cut(s, w));
    match found.axis {
        None => {
            // the same cut, though its file says another weight
            let same = |s: &Entry| {
                s.found.axis.is_none() && s.found.bold == found.bold && !s.found.families.is_disjoint(&found.families)
            };
            (!covered(found.weight) && !alike.iter().any(|s| same(s))).then_some(None)
        }
        Some(axis) => {
            let weights: Arc<[u16]> = steps(axis).filter(|w| !covered(*w)).collect();
            (!weights.is_empty()).then_some(Some(weights))
        }
    }
}

/// An application's faces and the font package's as one: the faces used, the application's first
/// and in its order, and the families (by key) it supplies some face of that the package has or
/// stands in for.
pub(crate) fn merged(own: Vec<Arc<Entry>>, package: &[Arc<Entry>]) -> (Vec<Arc<Entry>>, HashSet<String>) {
    let held: HashSet<String> = package.iter().flat_map(|p| p.keys()).collect();
    let mut supplied: BTreeMap<String, Vec<&Arc<Entry>>> = BTreeMap::new();
    for face in &own {
        for key in face.keys() {
            if held.contains(&key) || stand_in(&key).is_some_and(|s| held.contains(&s)) {
                supplied.entry(key).or_default().push(face);
            }
        }
    }
    let used = |face: &Arc<Entry>, weights: Option<Arc<[u16]>>, stands_for: Option<Arc<str>>| {
        Arc::new(Entry {
            package: true,
            weights,
            stands_for,
            ..face.as_ref().clone()
        })
    };
    let mut rest: Vec<Arc<Entry>> = Vec::new();
    for face in package {
        let beside: Vec<&Arc<Entry>> = face
            .keys()
            .filter_map(|key| supplied.get(&key))
            .flatten()
            .copied()
            .collect();
        rest.extend(left(face, &beside, false).map(|weights| used(face, weights, None)));
    }
    for (key, faces) in supplied.iter().filter(|(key, _)| !held.contains(*key)) {
        let (Some(substitute), Some(name)) = (
            stand_in(key),
            faces.iter().find_map(|f| f.families().find(|n| family_key(n) == *key)),
        ) else {
            continue;
        };
        for face in package.iter().filter(|p| p.keys().any(|k| k == substitute)) {
            rest.extend(left(face, faces, true).map(|weights| used(face, weights, Some(Arc::from(name)))));
        }
    }
    // a variable face beside a package's of its family is asked for at each of its weights by
    // itself: a rasteriser knows it by one weight only, and would take the other face
    let beside = |face: &Entry| {
        face.keys().filter(|key| supplied.contains_key(key)).any(|key| {
            rest.iter()
                .any(|r| r.found.italic == face.found.italic && r.keys().any(|k| k == key))
        })
    };
    let refiled: Vec<Arc<Entry>> = own
        .iter()
        .map(|face| match face.found.axis {
            Some(axis) if beside(face) => {
                let weights: Arc<[u16]> = steps(axis).collect();
                Arc::new(Entry {
                    weights: (!weights.is_empty()).then_some(weights),
                    ..face.as_ref().clone()
                })
            }
            _ => Arc::clone(face),
        })
        .collect();
    let families = supplied.into_keys().collect();
    (refiled.into_iter().chain(rest).collect(), families)
}

/// One name and weight a rasteriser files a face under in place of the file's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Filing {
    /// The face's number in the file.
    pub number: usize,
    /// The family (`None`: the file's own).
    pub family: Option<String>,
    /// The weights, one entry each (empty: the file's own).
    pub weights: Vec<u16>,
}

/// A font file a rasteriser is handed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawnFile {
    /// Its path.
    pub path: String,
    /// How its faces are filed; empty: every face as the file says.
    pub filed: Vec<Filing>,
}

/// The files `faces` are in, in order, each once with how its faces are filed: of two that answer
/// to one name and weight the first draws, as it measures.
pub(crate) fn drawn(faces: &[Arc<Entry>]) -> Vec<DrawnFile> {
    let mut out: Vec<(DrawnFile, bool)> = Vec::new();
    let mut at: BTreeMap<&str, usize> = BTreeMap::new();
    for face in faces {
        let index = *at.entry(&face.path).or_insert_with(|| {
            out.push((
                DrawnFile {
                    path: face.path.to_string(),
                    filed: Vec::new(),
                },
                true,
            ));
            out.len() - 1
        });
        if let Some((file, plain)) = out.get_mut(index) {
            *plain = *plain && face.weights.is_none() && face.stands_for.is_none();
            file.filed.push(Filing {
                number: face.number,
                family: face.stands_for.as_deref().map(str::to_owned),
                weights: face.weights.as_deref().map(<[u16]>::to_vec).unwrap_or_default(),
            });
        }
    }
    out.into_iter()
        .map(|(file, plain)| DrawnFile {
            filed: if plain { Vec::new() } else { file.filed },
            path: file.path,
        })
        .collect()
}

/// A cut as a person names it: "bold italic", "weight 300", "weights 100 to 900".
fn cut_name(face: &Entry) -> String {
    let weight = match (&face.weights, face.found.axis, face.found.weight) {
        (Some(weights), ..) => {
            let all: Vec<String> = weights.iter().map(u16::to_string).collect();
            format!("weights {}", all.join(", "))
        }
        (None, Some((least, _, most)), _) => format!("weights {least} to {most}"),
        (None, None, 400) if face.found.italic => return "italic".to_owned(),
        (None, None, 400) => return "regular".to_owned(),
        (None, None, 700) => "bold".to_owned(),
        (None, None, weight) => format!("weight {weight}"),
    };
    if face.found.italic {
        format!("{weight} italic")
    } else {
        weight
    }
}

fn version(face: &Entry) -> String {
    let said = face.found.version.as_deref().unwrap_or("no version");
    // "Version 2.015; 2015-08-06; http://..." says the version first
    said.split(';').next().unwrap_or(said).trim().to_owned()
}

/// A family told of: its name, and the application's faces of it.
type Told<'a> = (&'a str, Vec<&'a Arc<Entry>>);

/// A line for each family some of whose faces are the application's instead of the font package's
/// (`families`) or of a table measured from Office, naming every face's file and version, and the
/// cuts the package adds: what a developer has to see to know which version a text is laid out in.
pub(crate) fn said(faces: &[Arc<Entry>], families: &HashSet<String>) -> Vec<String> {
    let mut told: BTreeMap<String, Told<'_>> = BTreeMap::new();
    for face in faces.iter().filter(|f| !f.package) {
        for name in face.families() {
            let key = family_key(name);
            if families.contains(&key) || has_own_table(name) {
                told.entry(key).or_insert_with(|| (name, Vec::new())).1.push(face);
            }
        }
    }
    let line = |(key, (name, own)): (String, Told<'_>)| {
        let mut cuts = BTreeSet::new();
        let own: Vec<String> = own
            .iter()
            .filter(|f| cuts.insert(cut_name(f)))
            .map(|f| format!("{} from {} ({})", cut_name(f), f.path, version(f)))
            .collect();
        let rest: Vec<&Arc<Entry>> = faces
            .iter()
            .filter(|f| f.package && f.keys().any(|k| k == key))
            .collect();
        let added = match rest.first() {
            None => String::new(),
            Some(first) => {
                let names: Vec<String> = rest.iter().map(|f| cut_name(f)).collect();
                let of = first.filed.families.first().filter(|_| first.stands_for.is_some());
                let of = of.map(|f| format!("{f}, ")).unwrap_or_default();
                format!("; from the font package: {} ({of}{})", names.join(", "), version(first))
            }
        };
        format!("the application's fonts are used for {name}: {}{added}", own.join(", "))
    };
    told.into_iter().map(line).collect()
}
