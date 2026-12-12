// SPDX-License-Identifier: Apache-2.0
//! Release records, rebuild attestations and release verification
//! (Technical Specification §11.4).
//!
//! * TS-SEC-01: a release record covers the source, build instructions,
//!   dependency list and binaries, and is signed by at least 2 of 3 release keys
//!   held by different maintainers.
//! * TS-SEC-02: at least two independent rebuilders publish signed attestations
//!   that the binaries match the source before a release counts as verified.
//! * TS-SEC-05: signatures are checked by two independent implementations.
//!
//! A release lives in `release/<version>/`:
//!
//! ```text
//! release-record.json
//! signatures/<anything>.sig          maintainer signatures of the record
//! attestations/<rebuilder>.json      rebuild attestations
//! attestations/<rebuilder>.json.sig  their signatures
//! ```

use crate::release_build::exe_name;
use crate::sshsig::{self, REBUILD_NAMESPACE, RELEASE_NAMESPACE, Signer};
use crate::util::{
    Result, capture, host_triple, read_text, rustc_version, sha256_file, sha256_hex, write_text,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const RECORD_FORMAT: &str = "sovereign-commons/release-record/1";
pub const ATTESTATION_FORMAT: &str = "sovereign-commons/rebuild-attestation/1";
pub const RECORD_FILE: &str = "release-record.json";
pub const MAINTAINERS: &str = "release/maintainers";
pub const REBUILDERS: &str = "release/rebuilders";
pub const MAINTAINER_KEYS: usize = 3;
pub const MAINTAINER_SIGNATURES: usize = 2;
pub const REBUILDER_ATTESTATIONS: usize = 2;
pub const REPOSITORY: &str = "https://github.com/ianwilliams7158/Sovereign-Commons";

/// Files whose exact content a release depends on.
pub const PINNED_INPUTS: &[&str] = &[
    "Cargo.lock",
    "DEPENDENCIES.csv",
    "rust-toolchain.toml",
    "specs/MANIFEST.sha256",
    MAINTAINERS,
    REBUILDERS,
];

/// JSON with sorted keys, two-space indentation and a final newline, so that
/// the same record always has the same bytes.
pub fn pretty(value: &Value) -> String {
    let mut text = serde_json::to_string_pretty(value).expect("JSON values always serialise");
    text.push('\n');
    text
}

fn quoted_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let rest = line
            .trim()
            .strip_prefix(key)?
            .trim_start()
            .strip_prefix('=')?;
        Some(rest.trim().trim_matches('"').to_string())
    })
}

pub fn workspace_version(root: &Path) -> Result<String> {
    let text = read_text(&root.join("Cargo.toml"))?;
    let section = text
        .split("[workspace.package]")
        .nth(1)
        .ok_or("Cargo.toml has no [workspace.package] section")?;
    let section = section.split("\n[").next().unwrap_or(section);
    quoted_value(section, "version").ok_or_else(|| "no workspace version in Cargo.toml".into())
}

pub fn toolchain_channel(root: &Path) -> Result<String> {
    quoted_value(&read_text(&root.join("rust-toolchain.toml"))?, "channel")
        .ok_or_else(|| "rust-toolchain.toml has no channel".into())
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    Ok(capture(Command::new("git").args(args).current_dir(root))?
        .trim()
        .to_string())
}

/// The binaries in `dir/<target>/`, as produced by `release-build`.
pub fn collect_artefacts(dir: &Path) -> Result<Vec<Value>> {
    let mut targets: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("cannot list {}: {e}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| path.is_dir())
        .collect();
    targets.sort();
    let mut artefacts = Vec::new();
    for path in targets {
        let target = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let file = path.join(exe_name(&target));
        if !file.is_file() {
            continue;
        }
        let size = fs::metadata(&file)
            .map_err(|e| format!("cannot read {}: {e}", file.display()))?
            .len();
        artefacts.push(json!({
            "target": target,
            "file": exe_name(&target),
            "size": size,
            "sha256": sha256_file(&file)?,
        }));
    }
    if artefacts.is_empty() {
        return Err(format!(
            "no release binaries found in {} (expected <target>/sc-node)",
            dir.display()
        ));
    }
    Ok(artefacts)
}

pub fn make_record(root: &Path, version: &str, artefacts_dir: &Path) -> Result<PathBuf> {
    let expected = workspace_version(root)?;
    if version != expected {
        return Err(format!(
            "the workspace version is {expected}, not {version}; change Cargo.toml first"
        ));
    }
    if !git(root, &["status", "--porcelain"])?.is_empty() {
        return Err(
            "the working tree has uncommitted changes; a release must come from a commit".into(),
        );
    }
    let mut inputs = BTreeMap::new();
    for path in PINNED_INPUTS {
        inputs.insert(path.to_string(), json!(sha256_file(&root.join(path))?));
    }
    let record = json!({
        "format": RECORD_FORMAT,
        "version": version,
        "source": {
            "repository": REPOSITORY,
            "commit": git(root, &["rev-parse", "HEAD"])?,
            "tree": git(root, &["rev-parse", "HEAD^{tree}"])?,
        },
        "toolchain": toolchain_channel(root)?,
        "build_instructions": "docs/REPRODUCIBLE-BUILDS.md",
        "inputs": inputs,
        "artefacts": collect_artefacts(artefacts_dir)?,
    });
    let out = root.join("release").join(version).join(RECORD_FILE);
    if out.exists() {
        return Err(format!("{} already exists", out.display()));
    }
    write_text(&out, &pretty(&record))?;
    Ok(out)
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@'))
        && !name.starts_with('.')
}

fn load_record(release_dir: &Path) -> Result<(Vec<u8>, Value)> {
    let path = release_dir.join(RECORD_FILE);
    let bytes = fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let record: Value = serde_json::from_slice(&bytes)
        .map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?;
    if record["format"] != RECORD_FORMAT {
        return Err(format!(
            "{} is not a {RECORD_FORMAT} record",
            path.display()
        ));
    }
    Ok((bytes, record))
}

fn record_artefacts(record: &Value) -> Result<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for artefact in record["artefacts"]
        .as_array()
        .ok_or("the record lists no artefacts")?
    {
        let target = artefact["target"]
            .as_str()
            .ok_or("an artefact has no target")?;
        let hash = artefact["sha256"]
            .as_str()
            .ok_or("an artefact has no sha256")?;
        map.insert(target.to_string(), hash.to_string());
    }
    if map.is_empty() {
        return Err("the record lists no artefacts".into());
    }
    Ok(map)
}

/// What a rebuilder's attestation found, for the command line to report.
#[derive(Debug)]
pub struct Attestation {
    pub path: PathBuf,
    pub matched: Vec<String>,
    pub mismatched: Vec<String>,
    pub not_rebuilt: Vec<String>,
}

/// Compares a rebuilder's own binaries with the record and writes the result.
///
/// A rebuilder attests only the targets they rebuilt: one machine seldom builds
/// for every platform, so each target is counted separately when a release is
/// verified, and several rebuilders can cover a release between them.
pub fn make_attestation(
    release_dir: &Path,
    artefacts_dir: &Path,
    rebuilder: &str,
) -> Result<Attestation> {
    if !safe_name(rebuilder) {
        return Err(
            "the rebuilder name may use letters, digits, '-', '_', '.' and '@' only".into(),
        );
    }
    let (bytes, record) = load_record(release_dir)?;
    let expected = record_artefacts(&record)?;
    let rebuilt: BTreeMap<String, String> = collect_artefacts(artefacts_dir)?
        .iter()
        .filter_map(|a| {
            Some((
                a["target"].as_str()?.to_string(),
                a["sha256"].as_str()?.to_string(),
            ))
        })
        .collect();
    let mut results = Vec::new();
    let mut matched = Vec::new();
    let mut mismatched = Vec::new();
    let mut not_rebuilt = Vec::new();
    for (target, hash) in &expected {
        let Some(theirs) = rebuilt.get(target) else {
            not_rebuilt.push(target.clone());
            continue;
        };
        let matches = theirs == hash;
        if matches {
            matched.push(target.clone());
        } else {
            mismatched.push(target.clone());
        }
        results.push(json!({
            "target": target,
            "expected": hash,
            "rebuilt": theirs,
            "match": matches,
        }));
    }
    if results.is_empty() {
        return Err(format!(
            "none of the binaries in {} is for a target in the release record",
            artefacts_dir.display()
        ));
    }
    let host = host_triple()?;
    let attestation = json!({
        "format": ATTESTATION_FORMAT,
        "rebuilder": rebuilder,
        "record_sha256": sha256_hex(&bytes),
        "toolchain": rustc_version()?,
        "host": host,
        "results": results,
        "all_match": mismatched.is_empty(),
    });
    let path = release_dir
        .join("attestations")
        .join(format!("{rebuilder}.{host}.json"));
    if path.exists() {
        return Err(format!(
            "{} already exists; remove it first if you mean to replace it",
            path.display()
        ));
    }
    write_text(&path, &pretty(&attestation))?;
    Ok(Attestation {
        path,
        matched,
        mismatched,
        not_rebuilt,
    })
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub maintainers: BTreeSet<String>,
    /// Each target in the record, with the rebuilders whose rebuild matched it.
    pub targets: BTreeMap<String, BTreeSet<String>>,
    pub problems: Vec<String>,
    pub notes: Vec<String>,
}

impl Outcome {
    pub fn verified(&self) -> bool {
        self.problems.is_empty()
            && self.maintainers.len() >= MAINTAINER_SIGNATURES
            && !self.targets.is_empty()
            && self
                .targets
                .values()
                .all(|rebuilders| rebuilders.len() >= REBUILDER_ATTESTATIONS)
    }
}

fn distinct(signers: &[Signer], what: &str, problems: &mut Vec<String>) {
    let principals: BTreeSet<_> = signers.iter().map(|s| &s.principal).collect();
    let keys: BTreeSet<_> = signers.iter().map(|s| s.key).collect();
    if principals.len() != signers.len() {
        problems.push(format!("{what}: a principal is listed more than once"));
    }
    if keys.len() != signers.len() {
        problems.push(format!("{what}: a key is listed more than once"));
    }
}

fn sig_files(dir: &Path, suffix: &str) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && p.to_string_lossy().ends_with(suffix))
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

/// Checks a release against the maintainer and rebuilder keys in `keys_root`.
pub fn verify_release(keys_root: &Path, release_dir: &Path) -> Result<Outcome> {
    let mut outcome = Outcome::default();
    let maintainers = sshsig::parse_signers(&read_text(&keys_root.join(MAINTAINERS))?)
        .map_err(|e| format!("{MAINTAINERS}: {e}"))?;
    let rebuilders = sshsig::parse_signers(&read_text(&keys_root.join(REBUILDERS))?)
        .map_err(|e| format!("{REBUILDERS}: {e}"))?;
    if maintainers.len() != MAINTAINER_KEYS {
        outcome.problems.push(format!(
            "{MAINTAINERS} lists {} keys; TS-SEC-01 needs exactly {MAINTAINER_KEYS}, held by different maintainers",
            maintainers.len()
        ));
    }
    distinct(&maintainers, MAINTAINERS, &mut outcome.problems);
    distinct(&rebuilders, REBUILDERS, &mut outcome.problems);
    if rebuilders
        .iter()
        .any(|r| maintainers.iter().any(|m| m.key == r.key))
    {
        outcome.problems.push(
            "a rebuilder key is also a maintainer key; rebuilders must be independent".into(),
        );
    }

    let (record_bytes, record) = load_record(release_dir)?;
    let expected = record_artefacts(&record)?;
    for path in [MAINTAINERS, REBUILDERS] {
        let current = sha256_file(&keys_root.join(path))?;
        if record["inputs"][path].as_str() != Some(current.as_str()) {
            outcome.notes.push(format!(
                "{path} has changed since the record was made; keys are checked against the current file"
            ));
        }
    }

    for file in sig_files(&release_dir.join("signatures"), ".sig") {
        let name = file.display().to_string();
        let armored = read_text(&file)?;
        match sshsig::verify(&armored, &record_bytes, RELEASE_NAMESPACE) {
            Ok(key) => match sshsig::identify(&maintainers, &key, RELEASE_NAMESPACE) {
                Some(signer) => {
                    if !outcome.maintainers.insert(signer.principal.clone()) {
                        outcome.notes.push(format!(
                            "{name}: a second signature by {}; it counts once",
                            signer.principal
                        ));
                    }
                }
                None => outcome.problems.push(format!(
                    "{name}: signed by a key that is not a maintainer key"
                )),
            },
            Err(e) => outcome.problems.push(format!("{name}: {e}")),
        }
    }
    if outcome.maintainers.len() < MAINTAINER_SIGNATURES {
        outcome.problems.push(format!(
            "{} maintainer signature(s); at least {MAINTAINER_SIGNATURES} from different maintainers are needed",
            outcome.maintainers.len()
        ));
    }

    outcome.targets = expected
        .keys()
        .map(|target| (target.clone(), BTreeSet::new()))
        .collect();
    let record_hash = sha256_hex(&record_bytes);
    for file in sig_files(&release_dir.join("attestations"), ".json") {
        let name = file.display().to_string();
        let bytes = fs::read(&file).map_err(|e| format!("cannot read {name}: {e}"))?;
        let signature_path = PathBuf::from(format!("{name}.sig"));
        let armored = match fs::read_to_string(&signature_path) {
            Ok(text) => text,
            Err(_) => {
                outcome
                    .problems
                    .push(format!("{name}: no signature ({name}.sig)"));
                continue;
            }
        };
        let signer = match sshsig::verify(&armored, &bytes, REBUILD_NAMESPACE) {
            Ok(key) => match sshsig::identify(&rebuilders, &key, REBUILD_NAMESPACE) {
                Some(signer) => signer.principal.clone(),
                None => {
                    outcome.problems.push(format!(
                        "{name}: signed by a key that is not a rebuilder key"
                    ));
                    continue;
                }
            },
            Err(e) => {
                outcome.problems.push(format!("{name}.sig: {e}"));
                continue;
            }
        };
        let attestation: Value = match serde_json::from_slice(&bytes) {
            Ok(value) => value,
            Err(e) => {
                outcome
                    .problems
                    .push(format!("{name}: not valid JSON: {e}"));
                continue;
            }
        };
        if attestation["format"] != ATTESTATION_FORMAT {
            outcome
                .problems
                .push(format!("{name}: not a {ATTESTATION_FORMAT} attestation"));
            continue;
        }
        if attestation["record_sha256"].as_str() != Some(record_hash.as_str()) {
            outcome
                .problems
                .push(format!("{name}: it attests a different release record"));
            continue;
        }
        let results = attestation["results"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if results.is_empty() {
            outcome
                .problems
                .push(format!("{name}: it attests no binaries"));
        }
        for result in &results {
            let target = result["target"].as_str().unwrap_or_default();
            let Some(hash) = expected.get(target) else {
                outcome
                    .notes
                    .push(format!("{name}: {target:?} is not in the record; ignored"));
                continue;
            };
            if result["rebuilt"].as_str() == Some(hash.as_str()) && result["match"] == json!(true) {
                outcome
                    .targets
                    .entry(target.to_string())
                    .or_default()
                    .insert(signer.clone());
            } else {
                outcome.problems.push(format!(
                    "{name}: {signer}'s rebuild of {target} does not match the record"
                ));
            }
        }
    }
    for (target, rebuilders) in &outcome.targets {
        if rebuilders.len() < REBUILDER_ATTESTATIONS {
            outcome.problems.push(format!(
                "{target}: {} matching rebuild(s); at least {REBUILDER_ATTESTATIONS} from different rebuilders are needed",
                rebuilders.len()
            ));
        }
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    /// A scratch release folder built from the signed fixtures.
    fn scratch(name: &str, maintainer_sigs: &[&str], attestations: &[&str]) -> (PathBuf, PathBuf) {
        let base =
            std::env::temp_dir().join(format!("sc-xtask-release-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let keys = base.join("keys");
        let release = base.join("release-0.0.0");
        fs::create_dir_all(keys.join("release")).unwrap();
        fs::create_dir_all(release.join("signatures")).unwrap();
        fs::create_dir_all(release.join("attestations")).unwrap();
        let fixture = |n: &str| PathBuf::from(FIXTURES).join(n);
        fs::copy(fixture("maintainers"), keys.join(MAINTAINERS)).unwrap();
        fs::copy(fixture("rebuilders"), keys.join(REBUILDERS)).unwrap();
        fs::copy(fixture("release-record.json"), release.join(RECORD_FILE)).unwrap();
        for sig in maintainer_sigs {
            fs::copy(
                fixture(&format!("release-record.json.{sig}.sig")),
                release.join("signatures").join(format!("{sig}.sig")),
            )
            .unwrap();
        }
        for who in attestations {
            fs::copy(
                fixture(&format!("attestation-{who}.json")),
                release.join("attestations").join(format!("{who}.json")),
            )
            .unwrap();
            fs::copy(
                fixture(&format!("attestation-{who}.json.sig")),
                release.join("attestations").join(format!("{who}.json.sig")),
            )
            .unwrap();
        }
        (keys, release)
    }

    const LINUX: &str = "x86_64-unknown-linux-musl";
    const WINDOWS: &str = "x86_64-pc-windows-msvc";

    fn rebuilds(outcome: &Outcome, target: &str) -> usize {
        outcome.targets.get(target).map_or(0, BTreeSet::len)
    }

    #[test]
    fn two_maintainers_and_two_rebuilders_verify() {
        let (keys, release) = scratch(
            "ok",
            &["maintainer-one", "maintainer-three"],
            &["rebuilder-one", "rebuilder-two"],
        );
        let outcome = verify_release(&keys, &release).unwrap();
        assert!(outcome.verified(), "{outcome:?}");
        assert_eq!(outcome.maintainers.len(), 2);
        assert_eq!(rebuilds(&outcome, LINUX), 2);
        assert_eq!(rebuilds(&outcome, WINDOWS), 2);
    }

    #[test]
    fn rebuilds_made_on_different_platforms_combine() {
        let (keys, release) = scratch(
            "platforms",
            &["maintainer-two", "maintainer-three"],
            &[
                "rebuilder-one-linux",
                "rebuilder-two-linux",
                "rebuilder-one-windows",
                "rebuilder-two-windows",
            ],
        );
        let outcome = verify_release(&keys, &release).unwrap();
        assert!(outcome.verified(), "{outcome:?}");
    }

    #[test]
    fn every_target_needs_two_rebuilds() {
        let (keys, release) = scratch(
            "one-windows",
            &["maintainer-one", "maintainer-two"],
            &[
                "rebuilder-one-linux",
                "rebuilder-two-linux",
                "rebuilder-one-windows",
            ],
        );
        let outcome = verify_release(&keys, &release).unwrap();
        assert!(!outcome.verified());
        assert_eq!(rebuilds(&outcome, LINUX), 2);
        assert_eq!(rebuilds(&outcome, WINDOWS), 1);
        assert!(
            outcome
                .problems
                .iter()
                .any(|p| p.starts_with(&format!("{WINDOWS}: 1 matching")))
        );
    }

    #[test]
    fn a_rebuilder_counts_once_per_target() {
        let (keys, release) = scratch(
            "twice",
            &["maintainer-one", "maintainer-two"],
            &["rebuilder-one", "rebuilder-one-linux"],
        );
        let outcome = verify_release(&keys, &release).unwrap();
        assert!(!outcome.verified());
        assert_eq!(rebuilds(&outcome, LINUX), 1);
    }

    #[test]
    fn an_attestation_covers_only_what_was_rebuilt() {
        let base = std::env::temp_dir().join(format!("sc-xtask-attest-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let release = base.join("release");
        fs::create_dir_all(&release).unwrap();
        fs::copy(
            PathBuf::from(FIXTURES).join("release-record.json"),
            release.join(RECORD_FILE),
        )
        .unwrap();
        let ours = base.join("ours");
        fs::create_dir_all(ours.join(LINUX)).unwrap();
        fs::write(ours.join(LINUX).join("sc-node"), b"not the released binary").unwrap();

        let attestation = make_attestation(&release, &ours, "rebuilder-one").unwrap();
        assert_eq!(attestation.matched, Vec::<String>::new());
        assert_eq!(attestation.mismatched, vec![LINUX.to_string()]);
        assert_eq!(attestation.not_rebuilt, vec![WINDOWS.to_string()]);
        let written: Value = serde_json::from_slice(&fs::read(&attestation.path).unwrap()).unwrap();
        assert_eq!(written["all_match"], json!(false));
        assert_eq!(written["results"].as_array().unwrap().len(), 1);
        assert!(
            make_attestation(&release, &ours, "rebuilder-one").is_err(),
            "an existing attestation must not be overwritten"
        );

        let elsewhere = base.join("elsewhere");
        fs::create_dir_all(elsewhere.join("riscv64gc-unknown-linux-musl")).unwrap();
        fs::write(
            elsewhere
                .join("riscv64gc-unknown-linux-musl")
                .join("sc-node"),
            b"x",
        )
        .unwrap();
        assert!(make_attestation(&release, &elsewhere, "rebuilder-two").is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn one_maintainer_is_not_enough_even_twice() {
        let (keys, release) = scratch(
            "one",
            &["maintainer-one"],
            &["rebuilder-one", "rebuilder-two"],
        );
        fs::copy(
            release.join("signatures").join("maintainer-one.sig"),
            release.join("signatures").join("maintainer-one-again.sig"),
        )
        .unwrap();
        let outcome = verify_release(&keys, &release).unwrap();
        assert!(!outcome.verified());
        assert_eq!(outcome.maintainers.len(), 1);
    }

    #[test]
    fn one_rebuilder_is_not_enough() {
        let (keys, release) = scratch(
            "rebuild",
            &["maintainer-one", "maintainer-two"],
            &["rebuilder-one"],
        );
        let outcome = verify_release(&keys, &release).unwrap();
        assert!(!outcome.verified());
        assert_eq!(rebuilds(&outcome, LINUX), 1);
        assert_eq!(rebuilds(&outcome, WINDOWS), 1);
    }

    #[test]
    fn an_outsider_signature_is_reported() {
        let (keys, release) = scratch(
            "outsider",
            &["maintainer-one", "maintainer-two", "outsider"],
            &["rebuilder-one", "rebuilder-two"],
        );
        let outcome = verify_release(&keys, &release).unwrap();
        assert!(!outcome.verified());
        assert!(
            outcome
                .problems
                .iter()
                .any(|p| p.contains("not a maintainer key"))
        );
    }

    #[test]
    fn a_changed_record_fails_every_signature() {
        let (keys, release) = scratch(
            "changed",
            &["maintainer-one", "maintainer-two"],
            &["rebuilder-one", "rebuilder-two"],
        );
        let path = release.join(RECORD_FILE);
        let text = fs::read_to_string(&path).unwrap().replace("0.0.0", "0.0.1");
        fs::write(&path, text).unwrap();
        let outcome = verify_release(&keys, &release).unwrap();
        assert!(!outcome.verified());
        assert!(outcome.maintainers.is_empty());
        assert!(outcome.targets.values().all(BTreeSet::is_empty));
    }

    #[test]
    fn a_mismatching_rebuild_does_not_count() {
        let (keys, release) = scratch(
            "mismatch",
            &["maintainer-one", "maintainer-two"],
            &["rebuilder-one", "rebuilder-mismatch"],
        );
        let outcome = verify_release(&keys, &release).unwrap();
        assert!(!outcome.verified());
        assert_eq!(rebuilds(&outcome, LINUX), 1);
        assert!(
            outcome
                .problems
                .iter()
                .any(|p| p.contains(&format!("rebuild of {LINUX} does not match")))
        );
    }

    #[test]
    fn versions_and_names() {
        assert!(safe_name("rebuilder-one@example.org"));
        assert!(!safe_name("../escape"));
        assert!(!safe_name(""));
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf();
        assert_eq!(workspace_version(&root).unwrap(), env!("CARGO_PKG_VERSION"));
        assert_eq!(toolchain_channel(&root).unwrap(), "1.100.1");
    }
}
