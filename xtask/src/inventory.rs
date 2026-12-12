// SPDX-License-Identifier: Apache-2.0
//! The dependency inventory: every third-party crate the workspace can use on any
//! platform, with its version, licence, source and checksum, kept in
//! DEPENDENCIES.csv and checked against the licence policy.

use crate::licence;
use crate::util::{Result, capture, cargo, read_text};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

pub const FILE: &str = "DEPENDENCIES.csv";
const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";
const HEADER: &str = "name,version,licence,source,checksum";

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Dependency {
    pub name: String,
    pub version: String,
    pub licence: String,
    pub source: String,
    pub checksum: String,
}

#[derive(Debug, Default)]
pub struct Inventory {
    pub dependencies: Vec<Dependency>,
    pub problems: Vec<String>,
}

impl Inventory {
    pub fn render(&self) -> String {
        let mut text = String::from(HEADER);
        text.push('\n');
        for d in &self.dependencies {
            let row = [&d.name, &d.version, &d.licence, &d.source, &d.checksum]
                .iter()
                .map(|field| csv_field(field))
                .collect::<Vec<_>>()
                .join(",");
            text.push_str(&row);
            text.push('\n');
        }
        text
    }
}

pub fn csv_field(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

/// (name, version) to checksum, from Cargo.lock.
pub fn lock_checksums(lock: &str) -> BTreeMap<(String, String), String> {
    let mut out = BTreeMap::new();
    let mut current: (Option<String>, Option<String>, Option<String>) = (None, None, None);
    let mut flush = |c: &mut (Option<String>, Option<String>, Option<String>)| {
        if let (Some(name), Some(version), Some(checksum)) = (c.0.take(), c.1.take(), c.2.take()) {
            out.insert((name, version), checksum);
        }
        *c = (None, None, None);
    };
    for line in lock.lines() {
        let line = line.trim();
        if line == "[[package]]" {
            flush(&mut current);
            continue;
        }
        let value = |key: &str| {
            line.strip_prefix(key)
                .and_then(|rest| rest.trim_start().strip_prefix('='))
                .map(|rest| rest.trim().trim_matches('"').to_string())
        };
        if let Some(v) = value("name") {
            current.0 = Some(v);
        } else if let Some(v) = value("version") {
            current.1 = Some(v);
        } else if let Some(v) = value("checksum") {
            current.2 = Some(v);
        }
    }
    flush(&mut current);
    out
}

pub fn build(root: &Path) -> Result<Inventory> {
    let metadata = capture(
        cargo()
            .args([
                "metadata",
                "--format-version",
                "1",
                "--locked",
                "--all-features",
                "--manifest-path",
            ])
            .arg(root.join("Cargo.toml")),
    )?;
    let json: Value = serde_json::from_str(&metadata)
        .map_err(|e| format!("cargo metadata printed invalid JSON: {e}"))?;
    let members: Vec<&str> = json["workspace_members"]
        .as_array()
        .ok_or("cargo metadata has no workspace_members")?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let checksums = lock_checksums(&read_text(&root.join("Cargo.lock"))?);

    let mut inventory = Inventory::default();
    for package in json["packages"]
        .as_array()
        .ok_or("cargo metadata has no packages")?
    {
        let id = package["id"].as_str().unwrap_or_default();
        if members.contains(&id) {
            continue;
        }
        let name = package["name"].as_str().unwrap_or_default().to_string();
        let version = package["version"].as_str().unwrap_or_default().to_string();
        let licence = package["license"]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_string();
        let source = match package["source"].as_str() {
            Some(CRATES_IO) => "crates.io".to_string(),
            Some(other) => other.to_string(),
            None => "local".to_string(),
        };
        let checksum = checksums
            .get(&(name.clone(), version.clone()))
            .cloned()
            .unwrap_or_default();

        if licence.is_empty() {
            inventory
                .problems
                .push(format!("{name} {version}: no SPDX licence expression"));
        } else {
            match licence::allowed(&licence) {
                Ok(true) => {}
                Ok(false) => inventory.problems.push(format!(
                    "{name} {version}: licence '{licence}' is not on the allowed list"
                )),
                Err(e) => inventory.problems.push(format!(
                    "{name} {version}: cannot read licence '{licence}': {e}"
                )),
            }
        }
        if source != "crates.io" {
            inventory.problems.push(format!(
                "{name} {version}: comes from '{source}', not crates.io; it needs review"
            ));
        } else if checksum.is_empty() {
            inventory
                .problems
                .push(format!("{name} {version}: no checksum in Cargo.lock"));
        }
        inventory.dependencies.push(Dependency {
            name,
            version,
            licence,
            source,
            checksum,
        });
    }
    inventory.dependencies.sort();
    inventory.dependencies.dedup();
    Ok(inventory)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_fields_are_quoted_when_needed() {
        assert_eq!(csv_field("MIT"), "MIT");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("say \"hi\""), "\"say \"\"hi\"\"\"");
    }

    #[test]
    fn checksums_are_read_from_the_lock_file() {
        let lock = "version = 4\n\n[[package]]\nname = \"a\"\nversion = \"1.0.0\"\nsource = \"registry+x\"\nchecksum = \"abc\"\n\n[[package]]\nname = \"local\"\nversion = \"0.1.0\"\n\n[[package]]\nname = \"b\"\nversion = \"2.0.0\"\nchecksum = \"def\"\n";
        let sums = lock_checksums(lock);
        assert_eq!(sums.len(), 2);
        assert_eq!(sums[&("a".to_string(), "1.0.0".to_string())], "abc");
        assert_eq!(sums[&("b".to_string(), "2.0.0".to_string())], "def");
    }

    #[test]
    fn rendering_is_sorted_and_stable() {
        let mut inventory = Inventory::default();
        for name in ["zeta", "alpha"] {
            inventory.dependencies.push(Dependency {
                name: name.into(),
                version: "1.0.0".into(),
                licence: "MIT OR Apache-2.0".into(),
                source: "crates.io".into(),
                checksum: "00".into(),
            });
        }
        inventory.dependencies.sort();
        let text = inventory.render();
        assert!(text.starts_with("name,version,licence,source,checksum\nalpha,"));
        assert!(text.ends_with("zeta,1.0.0,MIT OR Apache-2.0,crates.io,00\n"));
    }
}
