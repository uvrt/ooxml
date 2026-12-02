//! The frozen xlsx-agent streams' `open_document` calls (`crates/ooxml-oracle/frozen`): each
//! with the blob it opened (its bytes and name), the toolbox's xlsx configuration and 0.1's
//! reply.

use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The frozen streams' root.
pub fn streams() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../ooxml-oracle/frozen/xlsx-agent/streams")
}

/// One `open_document` call of a frozen stream.
pub struct Opened {
    /// The case it is in.
    pub case: String,
    /// The blob's bytes.
    pub bytes: Vec<u8>,
    /// The blob's name.
    pub name: String,
    /// The toolbox's xlsx configuration (`format(...)`'s settings).
    pub config: Value,
    /// 0.1's reply.
    pub result: Value,
}

/// Every `open_document` call of every frozen stream, in order.
pub fn opened() -> Vec<Opened> {
    let root = streams();
    let mut files: Vec<PathBuf> = std::fs::read_dir(root.join("tests"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    files.sort();
    let mut out = Vec::new();
    for file in files {
        let mut config = Value::Null;
        let mut blobs: HashMap<String, (PathBuf, String)> = HashMap::new();
        for line in std::fs::read_to_string(&file).unwrap().lines() {
            let event: Value = serde_json::from_str(line).unwrap();
            match event["event"].as_str() {
                Some("case") => {
                    config = event["toolbox"]["formats"]["xlsx"].clone();
                    blobs.clear();
                }
                Some("blob") => {
                    let path = event["input"]["path"]
                        .as_str()
                        .unwrap()
                        .replace("$HOST", root.to_str().unwrap());
                    let name = event["name"].as_str().unwrap().to_owned();
                    blobs.insert(
                        event["returned"].as_str().unwrap().to_owned(),
                        (PathBuf::from(path), name),
                    );
                }
                Some("call") if event["tool"] == "open_document" => {
                    let Some((path, name)) = event["arguments"]["blob"].as_str().and_then(|b| blobs.get(b)) else {
                        continue;
                    };
                    out.push(Opened {
                        case: event["case"].as_str().unwrap().to_owned(),
                        bytes: std::fs::read(path).unwrap(),
                        name: name.clone(),
                        config: config.clone(),
                        result: event["result"].clone(),
                    });
                }
                _ => {}
            }
        }
    }
    out
}
