//! Owns: the problems a package has as a package, whatever its format ([`package_problems`]:
//! parts without a content type, overrides without a part, dangling relationships, parts no
//! relationship reaches), and a part's `mc:Ignorable` prefixes it does not declare
//! ([`ignorable_problems`]), each a [`PackageProblem`] in the words docx-agent and pptx-agent
//! 0.1 report them (both read one OPC package, ooxml-edit's).
//!
//! Must not: know a format's parts or rules (a format's validation adds its own), or word a
//! problem in another form than `[code] part: detail`.

use crate::name::normalize;
use crate::{Package, CONTENT_TYPES_PART};
use ooxml_xml::Element;
use std::collections::{BTreeSet, HashSet};
use std::fmt;

/// The markup-compatibility namespace (`mc:Ignorable`).
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

/// One problem a package has: its code, the part it is in and what it concerns.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackageProblem {
    /// What is wrong (`orphaned-part`...).
    pub code: &'static str,
    /// The part it is in (`/` for the package's own relationships).
    pub part: String,
    /// The value or place it concerns (empty where none).
    pub detail: String,
}

impl fmt::Display for PackageProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}: {}", self.code, self.part, self.detail)
    }
}

fn problem(code: &'static str, part: &str, detail: impl Into<String>) -> PackageProblem {
    PackageProblem {
        code,
        part: part.to_owned(),
        detail: detail.into(),
    }
}

/// The package's own problems: parts without a content type, overrides without a part,
/// dangling relationships, parts nothing reaches.
#[must_use]
pub fn package_problems(package: &Package) -> Vec<PackageProblem> {
    let mut out = Vec::new();
    let names = package.part_names();
    let parts: BTreeSet<&str> = names.iter().map(String::as_str).collect();
    let types = package.content_types().unwrap_or_default();
    for name in &parts {
        if *name != CONTENT_TYPES_PART && types.of(name).is_none() {
            out.push(problem("no-content-type", name, ""));
        }
    }
    for (target, _) in &types.overrides {
        if !target.is_empty() && !parts.contains(target.as_str()) {
            out.push(problem("override-without-part", CONTENT_TYPES_PART, target.clone()));
        }
    }
    let owners = std::iter::once("").chain(parts.iter().copied().filter(|p| !p.ends_with(".rels")));
    for owner in owners {
        let Ok(rels) = package.relationships(owner) else {
            continue;
        };
        for rel in rels.iter() {
            let dangling = !rel.external && rel.target_part.as_deref().is_none_or(|t| !parts.contains(t));
            if dangling {
                let kind = rel.rel_type.rsplit('/').next().unwrap_or("");
                let target = rel.target_part.clone().unwrap_or_else(|| "None".to_owned());
                out.push(problem(
                    "dangling-relationship",
                    if owner.is_empty() { "/" } else { owner },
                    format!("{kind} -> {target}"),
                ));
            }
        }
    }
    for orphan in unreachable(package, &parts) {
        out.push(problem("orphaned-part", &orphan, ""));
    }
    out
}

/// `ignorable-prefix-undeclared` for each prefix `root`'s `mc:Ignorable` lists that `root`
/// does not declare, in part `name`.
#[must_use]
pub fn ignorable_problems(name: &str, root: &Element) -> Vec<PackageProblem> {
    root.attribute(Some(MC), "Ignorable")
        .unwrap_or("")
        .split_whitespace()
        .filter(|p| !root.namespaces().iter().any(|d| d.prefix.as_deref() == Some(*p)))
        .map(|p| problem("ignorable-prefix-undeclared", name, p))
        .collect()
}

/// Parts no chain of relationships from the package root reaches (a relationships part
/// counts as reached with its owner; the content types part always is).
fn unreachable(package: &Package, parts: &BTreeSet<&str>) -> Vec<String> {
    let mut reached: HashSet<String> = HashSet::from([String::new()]);
    let mut pending = vec![String::new()];
    while let Some(source) = pending.pop() {
        let Ok(rels) = package.relationships(&source) else {
            continue;
        };
        for rel in rels.iter() {
            if let Some(target) = &rel.target_part {
                if !reached.contains(target) && parts.contains(target.as_str()) {
                    reached.insert(target.clone());
                    pending.push(target.clone());
                }
            }
        }
    }
    parts
        .iter()
        .filter(|p| **p != CONTENT_TYPES_PART && !reached.contains(**p))
        .filter(|p| owner_of_rels(p).is_none_or(|owner| !reached.contains(&owner)))
        .map(|p| (*p).to_owned())
        .collect()
}

/// The part a relationships part belongs to (`None` for another part).
fn owner_of_rels(path: &str) -> Option<String> {
    let (directory, name) = path.rsplit_once('/').unwrap_or(("", path));
    let file = name.strip_suffix(".rels")?;
    let parent = directory.strip_suffix("_rels")?;
    let parent = parent.strip_suffix('/').unwrap_or(parent);
    Some(normalize(&if parent.is_empty() {
        file.to_owned()
    } else {
        format!("{parent}/{file}")
    }))
}
