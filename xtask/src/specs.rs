// SPDX-License-Identifier: Apache-2.0
//! The preserved specifications and their SHA-256 manifest.
//!
//! The manifest uses the same layout as `sha256sum`, so it can also be checked
//! with `sha256sum -c MANIFEST.sha256` from inside the `specs` folder.

use crate::util::{Result, is_sha256_hex, sha256_file, slash_path};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub const SPECS_DIR: &str = "specs";
pub const MANIFEST: &str = "MANIFEST.sha256";
/// Files in the top of `specs` that describe the set rather than belong to it.
const NOT_LISTED: &[&str] = &["README.md", MANIFEST];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub hash: String,
    pub path: String,
}

pub fn parse(text: &str) -> Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for (number, line) in text.lines().enumerate() {
        if line.is_empty() {
            continue;
        }
        let (hash, path) = line
            .split_once("  ")
            .ok_or_else(|| format!("line {}: expected '<sha256>  <path>'", number + 1))?;
        if !is_sha256_hex(hash) {
            return Err(format!(
                "line {}: '{hash}' is not a lower-case SHA-256",
                number + 1
            ));
        }
        if path.is_empty()
            || path.starts_with('/')
            || path.contains('\\')
            || path.split('/').any(|part| part == ".." || part.is_empty())
        {
            return Err(format!("line {}: unsafe path '{path}'", number + 1));
        }
        entries.push(Entry {
            hash: hash.to_string(),
            path: path.to_string(),
        });
    }
    Ok(entries)
}

pub fn render(entries: &[Entry]) -> String {
    let mut sorted = entries.to_vec();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    sorted
        .iter()
        .map(|e| format!("{}  {}\n", e.hash, e.path))
        .collect()
}

/// Every file under `specs`, except the README and the manifest itself.
pub fn collect(specs_dir: &Path) -> Result<Vec<Entry>> {
    let mut files = Vec::new();
    gather(specs_dir, specs_dir, &mut files)?;
    let mut entries = Vec::new();
    for relative in files {
        let path = slash_path(&relative);
        if NOT_LISTED.contains(&path.as_str()) {
            continue;
        }
        entries.push(Entry {
            hash: sha256_file(&specs_dir.join(&relative))?,
            path,
        });
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

fn gather(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("cannot list {}: {e}", dir.display()))?
        .collect::<std::result::Result<_, _>>()
        .map_err(|e| format!("cannot list {}: {e}", dir.display()))?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if path.is_dir() {
            gather(base, &path, out)?;
        } else {
            out.push(path.strip_prefix(base).expect("inside base").to_path_buf());
        }
    }
    Ok(())
}

#[derive(Debug, Default)]
pub struct Report {
    pub checked: usize,
    pub missing: Vec<String>,
    pub changed: Vec<String>,
    pub unlisted: Vec<String>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.missing.is_empty() && self.changed.is_empty() && self.unlisted.is_empty()
    }
}

pub fn verify(specs_dir: &Path) -> Result<Report> {
    let manifest_path = specs_dir.join(MANIFEST);
    let listed = parse(
        &fs::read_to_string(&manifest_path)
            .map_err(|e| format!("cannot read {}: {e}", manifest_path.display()))?,
    )?;
    let actual: BTreeMap<String, String> = collect(specs_dir)?
        .into_iter()
        .map(|e| (e.path, e.hash))
        .collect();
    let mut report = Report::default();
    for entry in &listed {
        match actual.get(&entry.path) {
            None => report.missing.push(entry.path.clone()),
            Some(hash) if *hash != entry.hash => report.changed.push(entry.path.clone()),
            Some(_) => report.checked += 1,
        }
    }
    for path in actual.keys() {
        if !listed.iter().any(|e| &e.path == path) {
            report.unlisted.push(path.clone());
        }
    }
    Ok(report)
}

pub fn update(specs_dir: &Path) -> Result<usize> {
    let entries = collect(specs_dir)?;
    fs::write(specs_dir.join(MANIFEST), render(&entries))
        .map_err(|e| format!("cannot write the manifest: {e}"))?;
    Ok(entries.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::sha256_hex;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("sc-xtask-specs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("a.txt"), b"alpha").unwrap();
        fs::write(dir.join("sub").join("b.csv"), b"x,y\r\n").unwrap();
        fs::write(dir.join("README.md"), b"not listed").unwrap();
        dir
    }

    #[test]
    fn render_and_parse_round_trip() {
        let entries = vec![
            Entry {
                hash: sha256_hex(b"2"),
                path: "z/two".into(),
            },
            Entry {
                hash: sha256_hex(b"1"),
                path: "a/one".into(),
            },
        ];
        let text = render(&entries);
        assert!(text.starts_with(&sha256_hex(b"1")));
        let parsed = parse(&text).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].path, "a/one");
    }

    #[test]
    fn unsafe_paths_are_refused() {
        let hash = sha256_hex(b"x");
        for bad in ["../x", "/etc/passwd", "a\\b", "a//b"] {
            assert!(
                parse(&format!("{hash}  {bad}\n")).is_err(),
                "{bad} accepted"
            );
        }
        assert!(parse("abc  file\n").is_err());
    }

    #[test]
    fn verify_detects_changes_missing_and_unlisted_files() {
        let dir = scratch("verify");
        assert_eq!(update(&dir).unwrap(), 2);
        let report = verify(&dir).unwrap();
        assert!(report.ok(), "{report:?}");
        assert_eq!(report.checked, 2);

        // Line endings count: a CRLF to LF conversion must be caught.
        fs::write(dir.join("sub").join("b.csv"), b"x,y\n").unwrap();
        fs::write(dir.join("new.txt"), b"new").unwrap();
        fs::remove_file(dir.join("a.txt")).unwrap();
        let report = verify(&dir).unwrap();
        assert_eq!(report.changed, vec!["sub/b.csv".to_string()]);
        assert_eq!(report.missing, vec!["a.txt".to_string()]);
        assert_eq!(report.unlisted, vec!["new.txt".to_string()]);
        assert!(!report.ok());
        let _ = fs::remove_dir_all(&dir);
    }
}
