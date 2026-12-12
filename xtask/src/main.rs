// SPDX-License-Identifier: Apache-2.0
//! Sovereign Commons project tooling. Run `cargo xtask help`.

mod inventory;
mod licence;
mod release;
mod release_build;
mod specs;
mod sshsig;
mod util;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use util::Result;

const HELP: &str = "\
Sovereign Commons project tooling

Usage: cargo xtask <COMMAND> [OPTIONS]

Everyday checks
  check                     Run verify-specs and inventory --check (what CI runs first)
  verify-specs              Check every preserved specification against specs/MANIFEST.sha256
  inventory [--check]       Write DEPENDENCIES.csv and apply the licence policy;
                            with --check, fail if the file is out of date instead

Reproducible builds
  release-build [--target TRIPLE]
                            Build the release binary of sc-node; it is copied to
                            target/sc-release/<TRIPLE>/ with its SHA-256
  repro-check [--target TRIPLE]
                            Build twice from copies of the source in two different
                            folders and fail unless the binaries are identical

Releases (Technical Specification §11.4)
  release-record --version VERSION --artefacts DIR
                            Write release/<VERSION>/release-record.json from a clean
                            commit and the binaries in DIR/<TRIPLE>/
  attest --release DIR --artefacts DIR --rebuilder NAME
                            Compare your own rebuild with a release record and write
                            DIR/attestations/NAME.json for you to sign
  verify-release --release DIR
                            Check 2-of-3 maintainer signatures and two matching,
                            signed rebuild attestations
  verify-signature --signers FILE --namespace NAME --signature FILE --file FILE
                            Check one SSH signature with both implementations

Maintenance
  update-spec-manifest      Rewrite specs/MANIFEST.sha256 after adding a specification

Without --target, release builds use the host: Linux hosts build static musl
binaries (for example x86_64-unknown-linux-musl); Windows and macOS build for
themselves.
";

struct Options {
    values: BTreeMap<String, String>,
    flags: Vec<String>,
}

impl Options {
    fn parse(args: &[String], valued: &[&str], flags: &[&str]) -> Result<Options> {
        let mut options = Options {
            values: BTreeMap::new(),
            flags: Vec::new(),
        };
        let mut i = 0;
        while i < args.len() {
            let arg = args[i].as_str();
            if valued.contains(&arg) {
                let value = args
                    .get(i + 1)
                    .ok_or_else(|| format!("{arg} needs a value"))?;
                options.values.insert(arg.to_string(), value.clone());
                i += 2;
            } else if flags.contains(&arg) {
                options.flags.push(arg.to_string());
                i += 1;
            } else {
                return Err(format!("unexpected argument '{arg}'"));
            }
        }
        Ok(options)
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    fn required(&self, name: &str) -> Result<&str> {
        self.get(name).ok_or_else(|| format!("{name} is required"))
    }

    fn flag(&self, name: &str) -> bool {
        self.flags.iter().any(|f| f == name)
    }
}

fn verify_specs(root: &Path) -> Result<()> {
    let report = specs::verify(&root.join(specs::SPECS_DIR))?;
    for path in &report.missing {
        println!("MISSING    specs/{path}");
    }
    for path in &report.changed {
        println!("CHANGED    specs/{path}");
    }
    for path in &report.unlisted {
        println!("UNLISTED   specs/{path}");
    }
    if report.ok() {
        println!(
            "specs: {} documents match specs/MANIFEST.sha256",
            report.checked
        );
        Ok(())
    } else {
        Err("the preserved specifications do not match their manifest".into())
    }
}

fn inventory(root: &Path, check: bool) -> Result<()> {
    let built = inventory::build(root)?;
    for problem in &built.problems {
        println!("POLICY     {problem}");
    }
    let text = built.render();
    let path = root.join(inventory::FILE);
    if check {
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        if current != text {
            return Err(format!(
                "{} is out of date; run `cargo xtask inventory` and commit the result",
                inventory::FILE
            ));
        }
        println!(
            "inventory: {} dependencies listed and up to date",
            built.dependencies.len()
        );
    } else {
        util::write_text(&path, &text)?;
        println!(
            "inventory: wrote {} dependencies to {}",
            built.dependencies.len(),
            inventory::FILE
        );
    }
    if built.problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} dependency problem(s) need attention",
            built.problems.len()
        ))
    }
}

fn target_or_default(options: &Options) -> Result<String> {
    match options.get("--target") {
        Some(target) => Ok(target.to_string()),
        None => Ok(release_build::release_target_for(&util::host_triple()?)),
    }
}

fn run(args: &[String]) -> Result<()> {
    let root = util::workspace_root();
    let rest = args.get(1..).unwrap_or_default();
    match args.first().map(String::as_str) {
        None | Some("help") | Some("--help") | Some("-h") => {
            print!("{HELP}");
            Ok(())
        }
        Some("check") => {
            Options::parse(rest, &[], &[])?;
            verify_specs(&root)?;
            inventory(&root, true)
        }
        Some("verify-specs") => {
            Options::parse(rest, &[], &[])?;
            verify_specs(&root)
        }
        Some("update-spec-manifest") => {
            Options::parse(rest, &[], &[])?;
            let count = specs::update(&root.join(specs::SPECS_DIR))?;
            println!("specs: wrote {count} entries to specs/MANIFEST.sha256");
            Ok(())
        }
        Some("inventory") => {
            let options = Options::parse(rest, &[], &["--check"])?;
            inventory(&root, options.flag("--check"))
        }
        Some("release-build") => {
            let options = Options::parse(rest, &["--target"], &[])?;
            let target = target_or_default(&options)?;
            let built = release_build::build(&root, &target)?;
            println!();
            println!("{}  {}", built.sha256, built.file.display());
            println!("{} bytes, target {}", built.size, built.target);
            Ok(())
        }
        Some("repro-check") => {
            let options = Options::parse(rest, &["--target"], &[])?;
            let target = target_or_default(&options)?;
            let (built, _) = release_build::repro_check(&root, &target)?;
            println!("REPRODUCIBLE  {target}  {}", built.sha256);
            Ok(())
        }
        Some("release-record") => {
            let options = Options::parse(rest, &["--version", "--artefacts"], &[])?;
            let path = release::make_record(
                &root,
                options.required("--version")?,
                Path::new(options.required("--artefacts")?),
            )?;
            println!("wrote {}", path.display());
            println!(
                "Each maintainer signs it with:\n  ssh-keygen -Y sign -f ~/.ssh/sovereign-commons-release -n {} {}",
                sshsig::RELEASE_NAMESPACE,
                path.display()
            );
            println!(
                "then moves the .sig file it writes into {}/signatures/, renamed <your-name>.sig",
                path.parent().unwrap_or(&root).display()
            );
            Ok(())
        }
        Some("attest") => {
            let options = Options::parse(rest, &["--release", "--artefacts", "--rebuilder"], &[])?;
            let attestation = release::make_attestation(
                Path::new(options.required("--release")?),
                Path::new(options.required("--artefacts")?),
                options.required("--rebuilder")?,
            )?;
            println!("wrote {}", attestation.path.display());
            for target in &attestation.matched {
                println!("MATCHES    {target}");
            }
            for target in &attestation.mismatched {
                println!("DIFFERS    {target}");
            }
            for target in &attestation.not_rebuilt {
                println!("NOT BUILT  {target} (another rebuilder can attest it)");
            }
            println!(
                "Sign the attestation with:\n  ssh-keygen -Y sign -f ~/.ssh/sovereign-commons-rebuild -n {} {}",
                sshsig::REBUILD_NAMESPACE,
                attestation.path.display()
            );
            if attestation.mismatched.is_empty() {
                Ok(())
            } else {
                Err("your rebuild differs from the release record; sign and submit the attestation anyway, so the difference is investigated (docs/REPRODUCIBLE-BUILDS.md)".into())
            }
        }
        Some("verify-release") => {
            let options = Options::parse(rest, &["--release"], &[])?;
            let outcome =
                release::verify_release(&root, Path::new(options.required("--release")?))?;
            for note in &outcome.notes {
                println!("NOTE       {note}");
            }
            for problem in &outcome.problems {
                println!("PROBLEM    {problem}");
            }
            let names = |set: &std::collections::BTreeSet<String>| {
                if set.is_empty() {
                    "nobody yet".to_string()
                } else {
                    set.iter().cloned().collect::<Vec<_>>().join(", ")
                }
            };
            println!("signed by:  {}", names(&outcome.maintainers));
            for (target, rebuilders) in &outcome.targets {
                println!("{target} rebuilt by: {}", names(rebuilders));
            }
            if outcome.verified() {
                println!("VERIFIED");
                Ok(())
            } else {
                Err("the release is not verified".into())
            }
        }
        Some("verify-signature") => {
            let options = Options::parse(
                rest,
                &["--signers", "--namespace", "--signature", "--file"],
                &[],
            )?;
            let signers = sshsig::parse_signers(&util::read_text(&PathBuf::from(
                options.required("--signers")?,
            ))?)?;
            let namespace = options.required("--namespace")?;
            let armored = util::read_text(&PathBuf::from(options.required("--signature")?))?;
            let file = options.required("--file")?;
            let message = std::fs::read(file).map_err(|e| format!("cannot read {file}: {e}"))?;
            let key = sshsig::verify(&armored, &message, namespace)?;
            match sshsig::identify(&signers, &key, namespace) {
                Some(signer) => {
                    println!("GOOD       signed by {} (both checkers agree)", signer.principal);
                    Ok(())
                }
                None => Err("the signature is valid but the key is not in the signers file for this namespace".into()),
            }
        }
        Some(other) => Err(format!("unknown command '{other}'; run `cargo xtask help`")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}
