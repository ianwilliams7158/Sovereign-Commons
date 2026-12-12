// SPDX-License-Identifier: Apache-2.0
//! Reproducible release builds and the two-folder reproducibility check.
//!
//! A release build must come out byte for byte the same wherever it is made
//! (Implementation Blueprint, Stage 1; Technical Specification TS-SEC-02). The
//! compiler is pinned in rust-toolchain.toml and the dependencies in Cargo.lock;
//! this module removes the remaining differences: the folder the source sits in,
//! the user's home folder, the host's linker on Linux and the time stamp in
//! Windows executables.

use crate::util::{Result, capture, cargo, plain, sha256_file, source_files, status, write_text};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const PACKAGE: &str = "sc-node";
/// Where finished release binaries are copied, relative to the source root.
pub const OUTPUT_DIR: &str = "target/sc-release";

/// The release target for a host. On Linux the binary is linked statically
/// against musl, so the same file runs on any distribution and any board.
pub fn release_target_for(host: &str) -> String {
    if host.contains("-linux-gnu") {
        host.replacen("-linux-gnu", "-linux-musl", 1)
    } else {
        host.to_string()
    }
}

pub fn exe_name(target: &str) -> String {
    if target.contains("windows") {
        format!("{PACKAGE}.exe")
    } else {
        PACKAGE.to_string()
    }
}

fn cargo_home() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("CARGO_HOME") {
        return Some(plain(Path::new(&home)));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".cargo"))
}

/// Compiler flags that make the binary independent of where it was built.
pub fn rustflags(source_root: &Path, target: &str) -> Vec<String> {
    let mut flags = vec![
        "--remap-path-prefix".to_string(),
        format!("{}=/sovereign-commons", plain(source_root).display()),
    ];
    if let Some(home) = cargo_home() {
        flags.push("--remap-path-prefix".to_string());
        flags.push(format!("{}=/cargo", home.display()));
    }
    if target.contains("-linux-musl") {
        // Link statically, with the toolchain's own LLD and C runtime objects,
        // so the host's C compiler and linker play no part in the result. Some
        // musl targets (RISC-V, for one) link dynamically unless told otherwise.
        flags.push("-Ctarget-feature=+crt-static".to_string());
        flags.push("-Clinker=rust-lld".to_string());
        flags.push("-Clinker-flavor=ld.lld".to_string());
    }
    if target.ends_with("-windows-msvc") {
        // No time stamp in the executable header.
        flags.push("-Clink-arg=/Brepro".to_string());
    }
    if target.contains("-apple-") {
        // Apple's linker derives the binary's UUID from its whole output, before
        // rustc strips it, and that output includes a debug map naming every
        // object file by its full path. Without the debug map (-S), the UUID no
        // longer depends on the build folder.
        flags.push("-Clink-arg=-Wl,-S".to_string());
    }
    flags
}

#[derive(Debug, Clone)]
pub struct Built {
    pub target: String,
    pub file: PathBuf,
    pub sha256: String,
    pub size: u64,
}

/// Builds the release binary for `target` from the source in `source_root`.
/// Stops before building, with the command that fixes it, when the standard
/// library for `target` has not been installed.
pub fn check_target_installed(target: &str) -> Result<()> {
    let rustc = std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into());
    let libdir =
        capture(Command::new(rustc).args(["--print", "target-libdir", "--target", target]))?;
    if Path::new(libdir.trim()).is_dir() {
        Ok(())
    } else {
        Err(format!(
            "the Rust standard library for {target} is not installed; add it with:\n  rustup target add {target}"
        ))
    }
}

pub fn build(source_root: &Path, target: &str) -> Result<Built> {
    check_target_installed(target)?;
    let source_root = plain(
        &fs::canonicalize(source_root)
            .map_err(|e| format!("cannot find {}: {e}", source_root.display()))?,
    );
    let target_dir = source_root.join("target");
    let mut command = cargo();
    command
        .current_dir(&source_root)
        .args(["build", "--release", "--locked", "--package", PACKAGE])
        .args(["--target", target])
        .arg("--target-dir")
        .arg(&target_dir)
        .env(
            "CARGO_ENCODED_RUSTFLAGS",
            rustflags(&source_root, target).join("\u{1f}"),
        )
        .env("CARGO_INCREMENTAL", "0")
        .env_remove("RUSTFLAGS")
        .env_remove("CARGO_BUILD_RUSTFLAGS")
        .env_remove("RUSTC_WRAPPER")
        .env_remove("RUSTC_WORKSPACE_WRAPPER");
    status(&mut command).map_err(|e| {
        format!("{e}\nIf the target is not installed, add it with: rustup target add {target}")
    })?;

    let built = target_dir
        .join(target)
        .join("release")
        .join(exe_name(target));
    let out_dir = source_root.join(OUTPUT_DIR).join(target);
    fs::create_dir_all(&out_dir)
        .map_err(|e| format!("cannot create {}: {e}", out_dir.display()))?;
    let file = out_dir.join(exe_name(target));
    fs::copy(&built, &file).map_err(|e| format!("cannot copy {}: {e}", built.display()))?;
    let sha256 = sha256_file(&file)?;
    let size = fs::metadata(&file)
        .map_err(|e| format!("cannot read {}: {e}", file.display()))?
        .len();
    write_text(
        &out_dir.join("SHA256SUMS"),
        &format!("{sha256}  {}\n", exe_name(target)),
    )?;
    Ok(Built {
        target: target.to_string(),
        file,
        sha256,
        size,
    })
}

fn copy_tree(root: &Path, files: &[PathBuf], to: &Path) -> Result<()> {
    for relative in files {
        let from = root.join(relative);
        let dest = to.join(relative);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        fs::copy(&from, &dest).map_err(|e| format!("cannot copy {}: {e}", from.display()))?;
    }
    Ok(())
}

/// Copies the source into two folders with different names and depths, builds
/// each one and checks that the two binaries are identical.
pub fn repro_check(root: &Path, target: &str) -> Result<(Built, Built)> {
    let files = source_files(root)?;
    // Fetch every dependency once, so that both builds use the same sources.
    status(cargo().current_dir(root).args(["fetch", "--locked"]))?;

    // The real path, not a link to it (macOS reaches its temporary folder through
    // /var, a link to /private/var), so that the folder mapping matches.
    let temp = fs::canonicalize(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir());
    let base = plain(&temp).join(format!("sc-repro-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let first = base.join("one").join("sovereign-commons");
    let second = base
        .join("second-build")
        .join("elsewhere")
        .join("sovereign-commons");
    copy_tree(root, &files, &first)?;
    copy_tree(root, &files, &second)?;

    println!("Building in {}", first.display());
    let a = build(&first, target)?;
    println!("Building in {}", second.display());
    let b = build(&second, target)?;
    println!();
    println!("{}  first build", a.sha256);
    println!("{}  second build", b.sha256);

    if a.sha256 == b.sha256 {
        let _ = fs::remove_dir_all(&base);
        Ok((a, b))
    } else {
        Err(format!(
            "the two builds differ for {target}; both copies are kept in {} for inspection\n{}",
            base.display(),
            describe_difference(&a.file, &b.file)
        ))
    }
}

/// Describes how two binaries differ: where their bytes diverge, and any text
/// found in one but not the other, which usually names the cause (a folder
/// name, a time stamp, a random file name).
pub fn describe_difference(first: &Path, second: &Path) -> String {
    let (Ok(x), Ok(y)) = (fs::read(first), fs::read(second)) else {
        return "the two binaries could not be read for comparison".into();
    };
    let mut lines = vec![format!("sizes: {} and {} bytes", x.len(), y.len())];

    let mut regions: Vec<(usize, usize)> = Vec::new();
    for (offset, _) in x.iter().zip(&y).enumerate().filter(|(_, (p, q))| p != q) {
        match regions.last_mut() {
            Some((_, end)) if offset <= *end + 16 => *end = offset,
            _ => regions.push((offset, offset)),
        }
    }
    lines.push(format!(
        "{} differing region(s) within the common length",
        regions.len()
    ));
    let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
    for &(start, end) in regions.iter().take(6) {
        let stop = (end + 1).min(start + 32);
        lines.push(format!(
            "  {start:#x}..={end:#x}: {} / {}",
            hex(&x[start..stop]),
            hex(&y[start..stop])
        ));
    }

    let text = |data: &[u8]| -> std::collections::BTreeSet<String> {
        data.split(|byte| !(0x20..0x7f).contains(byte))
            .filter(|run| run.len() >= 6)
            .map(|run| String::from_utf8_lossy(run).into_owned())
            .collect()
    };
    let (tx, ty) = (text(&x), text(&y));
    for (label, only) in [
        ("only in the first: ", tx.difference(&ty)),
        ("only in the second:", ty.difference(&tx)),
    ] {
        for found in only.take(12) {
            lines.push(format!("{label} {found}"));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn differences_are_described() {
        let dir = std::env::temp_dir().join(format!("sc-xtask-diff-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a"), dir.join("b"));
        fs::write(&a, b"\x00\x01/Users/one/target/x.o\x00stamp=1111").unwrap();
        fs::write(&b, b"\x00\x01/Users/two/target/x.o\x00stamp=2222").unwrap();
        let report = describe_difference(&a, &b);
        assert!(report.contains("sizes: 34 and 34 bytes"), "{report}");
        assert!(
            report.contains("only in the first:  /Users/one/target/x.o"),
            "{report}"
        );
        assert!(
            report.contains("only in the second: /Users/two/target/x.o"),
            "{report}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_host_standard_library_is_found() {
        check_target_installed(&crate::util::host_triple().unwrap()).unwrap();
    }

    #[test]
    fn linux_hosts_release_static_musl_binaries() {
        assert_eq!(
            release_target_for("x86_64-unknown-linux-gnu"),
            "x86_64-unknown-linux-musl"
        );
        assert_eq!(
            release_target_for("armv7-unknown-linux-gnueabihf"),
            "armv7-unknown-linux-musleabihf"
        );
        assert_eq!(
            release_target_for("x86_64-pc-windows-msvc"),
            "x86_64-pc-windows-msvc"
        );
        assert_eq!(
            release_target_for("aarch64-apple-darwin"),
            "aarch64-apple-darwin"
        );
    }

    #[test]
    fn windows_binaries_have_the_exe_suffix() {
        assert_eq!(exe_name("x86_64-pc-windows-msvc"), "sc-node.exe");
        assert_eq!(exe_name("aarch64-unknown-linux-musl"), "sc-node");
    }

    #[test]
    fn flags_remap_the_source_folder_and_pick_platform_settings() {
        let root = Path::new("/work/sovereign-commons");
        let musl = rustflags(root, "x86_64-unknown-linux-musl");
        assert_eq!(musl[0], "--remap-path-prefix");
        assert_eq!(musl[1], "/work/sovereign-commons=/sovereign-commons");
        assert!(musl.contains(&"-Clinker=rust-lld".to_string()));
        assert!(musl.contains(&"-Ctarget-feature=+crt-static".to_string()));
        let windows = rustflags(root, "x86_64-pc-windows-msvc");
        assert!(windows.contains(&"-Clink-arg=/Brepro".to_string()));
        assert!(!windows.iter().any(|f| f.contains("rust-lld")));
        let mac = rustflags(root, "aarch64-apple-darwin");
        assert!(mac.contains(&"-Clink-arg=-Wl,-S".to_string()));
        assert!(
            !mac.iter()
                .any(|f| f.contains("rust-lld") || f.contains("Brepro"))
        );
    }
}
