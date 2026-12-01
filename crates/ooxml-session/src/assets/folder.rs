//! Owns: [`FolderCatalogue`], a catalogue over a folder and an index of its files (ooxml-edit's
//! `FolderCatalogue`, ported exactly: the Python one reads the same folders for pptx-agent
//! until Phase 4, and a differential test holds the two to the same answers) -- its index
//! read once (JSON: a list of entries or `{"assets": [...]}`; CSV: a header naming `file`
//! and optionally `id`, `name`, `keywords`), its search by words, and an asset's bytes read
//! from the folder when it is fetched, never from outside it.
//!
//! Search: each word of the query is compared with each asset's keywords and the words of
//! its name and id; a whole word scores 3, the start of one 2, a part of one 1 (no part
//! under three letters). An asset must match every word of the query; the highest scores
//! come first, then the names (case folded) and the ids in order.
//!
//! Must not: be asked about an id before its index is read, or read a file outside the
//! folder.

use super::csv::dict_rows;
use super::{AssetCatalogue, CatalogueError};
use crate::blobs::sniff;
use ooxml_base::pyfmt::repr_str;
use ooxml_tools::assets::Asset;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// `text` case folded as Python's `str.casefold` folds the letters where it differs from
/// lower case (`ß` and `ẞ` to `ss`, a final sigma to `σ`).
#[must_use]
pub fn casefold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'ß' | 'ẞ' => out.push_str("ss"),
            'ς' => out.push('σ'),
            c => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// `text`'s words, case folded: runs of letters and digits, any script (Python's
/// `[^\W_]+`); what queries and keywords are compared as.
#[must_use]
pub fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(casefold)
        .collect()
}

/// A catalogue over a folder and an index of its files.
#[derive(Debug, Clone)]
pub struct FolderCatalogue {
    folder: PathBuf,
    /// Each asset and its file, in the index's order.
    assets: Vec<(Asset, String)>,
    by_id: HashMap<String, usize>,
    /// Each asset's keywords' words and its name's and id's words.
    words: Vec<(BTreeSet<String>, BTreeSet<String>)>,
}

impl FolderCatalogue {
    /// The catalogue of `folder`, its index `index` (relative to the folder or absolute;
    /// `None`: `index.json`, else `index.csv`, in the folder).
    ///
    /// # Errors
    /// What is wrong: no such folder, no index, an index that cannot be read, an entry
    /// without a file or with a file outside the folder, an id used twice.
    pub fn open(folder: &Path, index: Option<&Path>) -> Result<FolderCatalogue, String> {
        let shown = folder.display();
        let resolved = folder
            .canonicalize()
            .ok()
            .filter(|f| f.is_dir())
            .ok_or_else(|| format!("{shown}: not a folder"))?;
        let path = match index {
            Some(index) if index.is_absolute() => index.to_path_buf(),
            Some(index) => resolved.join(index),
            None => ["index.json", "index.csv"]
                .iter()
                .map(|name| resolved.join(name))
                .find(|p| p.is_file())
                .ok_or_else(|| format!("{shown}: no index.json or index.csv; pass index="))?,
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let text = String::from_utf8(bytes).map_err(|_| format!("{name}: not UTF-8 text"))?;
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
        let json = path
            .extension()
            .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case("json"));
        let rows = if json {
            json_rows(text, &name)?
        } else {
            csv_rows(text, &name)?
        };
        let mut catalogue = FolderCatalogue {
            folder: resolved,
            assets: Vec::new(),
            by_id: HashMap::new(),
            words: Vec::new(),
        };
        for (number, row) in rows.iter().enumerate() {
            let where_ = format!("{name} entry {}", number + 1);
            let (asset, file) = entry(row, &where_)?;
            if catalogue.by_id.contains_key(&asset.id) {
                return Err(format!("{where_}: the id {} is used twice", repr_str(&asset.id)));
            }
            let keywords = words(&asset.keywords.join(" ")).into_iter().collect();
            let named = words(&asset.name).into_iter().chain(words(&asset.id)).collect();
            catalogue.by_id.insert(asset.id.clone(), catalogue.assets.len());
            catalogue.words.push((keywords, named));
            catalogue.assets.push((asset, file));
        }
        Ok(catalogue)
    }

    /// How many assets it has.
    #[must_use]
    pub fn len(&self) -> usize {
        self.assets.len()
    }

    /// Whether it has none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.assets.is_empty()
    }
}

/// A word's best score against `candidates`.
fn score(word: &str, candidates: &BTreeSet<String>) -> u32 {
    if candidates.contains(word) {
        3
    } else if candidates.iter().any(|c| c.starts_with(word)) {
        2
    } else if word.chars().count() >= 3 && candidates.iter().any(|c| c.contains(word)) {
        1
    } else {
        0
    }
}

impl AssetCatalogue for FolderCatalogue {
    fn search(&self, query: &str, limit: usize) -> Vec<Asset> {
        let wanted = words(query);
        if wanted.is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<(u32, String, &Asset)> = Vec::new();
        for ((asset, _), (keywords, named)) in self.assets.iter().zip(&self.words) {
            let mut total = 0;
            let all = wanted.iter().all(|word| {
                let best = score(word, keywords).max(score(word, named));
                total += best;
                best > 0
            });
            if all {
                scored.push((total, casefold(&asset.name), asset));
            }
        }
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.cmp(&b.1))
                .then_with(|| a.2.id.cmp(&b.2.id))
        });
        scored.into_iter().take(limit).map(|(_, _, a)| a.clone()).collect()
    }

    fn get(&self, id: &str) -> Result<(Vec<u8>, String), CatalogueError> {
        let at = *self.by_id.get(id).ok_or(CatalogueError::Missing)?;
        let file = self.assets.get(at).map_or("", |(_, f)| f.as_str());
        let joined = self.folder.join(file);
        let path = match joined.canonicalize() {
            Ok(path) => path,
            Err(_) => {
                let shown = joined.display().to_string();
                return Err(CatalogueError::Failed(format!(
                    "[Errno 2] No such file or directory: {}",
                    repr_str(&shown)
                )));
            }
        };
        if !path.starts_with(&self.folder) {
            return Err(CatalogueError::Failed(format!(
                "asset {}: {file} is outside the catalogue's folder",
                repr_str(id)
            )));
        }
        let data = std::fs::read(&path).map_err(|e| CatalogueError::Failed(e.to_string()))?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mime = sniff(&data, &name).to_owned();
        Ok((data, mime))
    }
}

/// The index's entries as JSON: a list, or `{"assets": [...]}`.
fn json_rows(text: &str, name: &str) -> Result<Vec<Value>, String> {
    let data: Value = serde_json::from_str(text).map_err(|e| format!("{name}: not JSON ({e})"))?;
    let data = match data {
        Value::Object(mut map) => map.remove("assets").unwrap_or(Value::Null),
        other => other,
    };
    match data {
        Value::Array(rows) => Ok(rows),
        _ => Err(format!("{name}: a list of entries, or {{\"assets\": [...]}}, expected")),
    }
}

/// The index's entries as CSV, each an object of its columns.
fn csv_rows(text: &str, name: &str) -> Result<Vec<Value>, String> {
    let (header, rows) = dict_rows(text);
    if !header.iter().any(|h| h == "file") {
        return Err(format!("{name}: the header row names no 'file' column"));
    }
    Ok(rows
        .into_iter()
        .map(|row| Value::Object(row.into_iter().map(|(k, v)| (k, Value::from(v))).collect()))
        .collect())
}

/// A value as Python's truth reads it: a string's or list's emptiness, `null` and `false`.
fn given(value: Option<&Value>) -> Option<&Value> {
    value.filter(|v| match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.0),
    })
}

/// One entry: its asset and its file (relative to the folder, with `/`).
fn entry(row: &Value, where_: &str) -> Result<(Asset, String), String> {
    let row = row
        .as_object()
        .ok_or_else(|| format!("{where_}: an object with 'file' expected"))?;
    let file = row
        .get("file")
        .and_then(Value::as_str)
        .filter(|f| !f.trim().is_empty())
        .ok_or_else(|| format!("{where_}: no 'file'"))?;
    let file = file.trim().replace('\\', "/");
    let drive = matches!(file.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
    if file.starts_with('/') || drive || file.split('/').any(|part| part == "..") {
        return Err(format!(
            "{where_}: {} must be a path inside the folder",
            repr_str(&file)
        ));
    }
    let text = || format!("{where_}: id, name and keywords are text");
    let stem = Path::new(&file)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let id = match given(row.get("id")) {
        Some(Value::String(id)) => id.clone(),
        Some(_) => return Err(text()),
        None => stem,
    };
    let name = match given(row.get("name")) {
        Some(Value::String(name)) => name.clone(),
        Some(_) => return Err(text()),
        None => id.clone(),
    };
    let keywords: Vec<String> = match given(row.get("keywords")) {
        None => Vec::new(),
        Some(Value::String(text)) => text.split([';', ',']).map(str::to_owned).collect(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|k| k.as_str().map(str::to_owned).ok_or_else(text))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(text()),
    };
    let keywords = keywords
        .iter()
        .map(|k| k.trim())
        .filter(|k| !k.is_empty())
        .map(str::to_owned)
        .collect();
    let asset = Asset {
        id: id.trim().to_owned(),
        name: name.trim().to_owned(),
        keywords,
    };
    Ok((asset, file))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn folder(index: &str, body: &str) -> (PathBuf, FolderCatalogue) {
        let dir = std::env::temp_dir().join(format!(
            "ooxml-assets-{}-{}",
            std::process::id(),
            index.len() + body.len()
        ));
        std::fs::create_dir_all(dir.join("icons")).unwrap();
        std::fs::write(
            dir.join("icons/arrow-up.svg"),
            b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        )
        .unwrap();
        std::fs::write(dir.join(index), body).unwrap();
        let catalogue = FolderCatalogue::open(&dir, None).unwrap();
        (dir, catalogue)
    }

    #[test]
    fn whole_words_first_then_starts_then_parts_then_names() {
        let index = r#"[
          {"id": "arrow-up", "file": "icons/arrow-up.svg", "name": "Arrow up", "keywords": ["arrow", "up", "increase"]},
          {"id": "arrows", "file": "icons/arrows.svg", "name": "arrows", "keywords": "move; arrows"},
          {"file": "icons/sparrow.svg", "name": "Bird", "keywords": ["sparrow"]},
          {"file": "icons/ab.svg", "name": "ab"}
        ]"#;
        let (dir, catalogue) = folder("index.json", index);
        assert_eq!(catalogue.len(), 4);
        let ids = |q: &str| catalogue.search(q, 10).into_iter().map(|a| a.id).collect::<Vec<_>>();
        assert_eq!(ids("arrow"), ["arrow-up", "arrows", "sparrow"]);
        assert_eq!(ids("ARROW up"), ["arrow-up"]);
        assert_eq!(ids("ar"), ["arrow-up", "arrows"], "no part under three letters");
        assert_eq!(ids("  ,; "), Vec::<String>::new());
        assert_eq!(ids("arrow").len(), 3);
        assert_eq!(catalogue.search("arrow", 1).len(), 1);
        let (data, mime) = catalogue.get("arrow-up").unwrap();
        assert!(data.starts_with(b"<svg"));
        assert_eq!(mime, "image/svg+xml");
        assert_eq!(catalogue.get("nope"), Err(CatalogueError::Missing));
        let missing = catalogue.get("arrows").unwrap_err();
        assert!(
            matches!(missing, CatalogueError::Failed(m) if m.starts_with("[Errno 2] No such file or directory: '"))
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_csv_index_and_what_an_index_may_not_say() {
        let (dir, catalogue) = folder(
            "index.csv",
            "id,file,name,keywords\narrow-up,icons/arrow-up.svg,Arrow up,arrow;up\n",
        );
        assert_eq!(catalogue.search("up", 5)[0].keywords, ["arrow", "up"]);
        std::fs::remove_dir_all(dir).unwrap();
        let wrong = |row: Value| entry(&row, "e").unwrap_err();
        assert_eq!(wrong(serde_json::json!({"id": "x"})), "e: no 'file'");
        assert_eq!(
            wrong(serde_json::json!({"file": "../x.svg"})),
            "e: '../x.svg' must be a path inside the folder"
        );
        assert_eq!(
            wrong(serde_json::json!({"file": "C:/x.svg"})),
            "e: 'C:/x.svg' must be a path inside the folder"
        );
        assert_eq!(
            wrong(serde_json::json!({"file": "x.svg", "id": 5})),
            "e: id, name and keywords are text"
        );
        assert_eq!(casefold("Straße"), "strasse");
        assert_eq!(words("icon_alert-Circle2"), ["icon", "alert", "circle2"]);
    }
}
