# Reproducible builds

Anyone must be able to rebuild a release from its source and get exactly the same
bytes. That is what lets people trust a binary without having to trust whoever
built it. Technical Specification TS-SEC-02 requires each release to be rebuilt
and attested by two independent rebuilders, and the Implementation Blueprint's
Foundation gate requires an independent reproducible build to be demonstrated.

## What is pinned

| What | Where |
| --- | --- |
| Rust compiler and standard library | `rust-toolchain.toml` (1.100.1) |
| Every third-party package, with its checksum | `Cargo.lock`, summarised in `DEPENDENCIES.csv` |
| The specifications built against | `specs/MANIFEST.sha256` |
| Compiler settings | `[profile.release]` in `Cargo.toml` |
| Linker and path settings | `xtask/src/release_build.rs` |

`cargo xtask release-build` builds with `--locked`, so nothing can be upgraded
silently. It turns off incremental compilation, ignores any `RUSTFLAGS` or
compiler wrapper set on the computer, and maps the build folder and Cargo's
download folder to fixed names (`/sovereign-commons` and `/cargo`), so where you
build cannot leak into the binary.

`DEPENDENCIES.csv` lists every package pinned in `Cargo.lock`, which is
everything `cargo fetch` downloads: more than any one platform compiles. The
reference node itself has no third-party dependencies; they all belong to the
build tooling.

## By platform

- **Linux.** Binaries are static (musl) and linked by Rust's own `rust-lld` with
  the toolchain's own C runtime objects, so nothing from the computer's C
  toolchain goes into them. Any Linux computer with the pinned toolchain produces
  identical bytes for the same target, and one Linux computer can build the
  binaries for every Linux architecture.
- **Windows.** Linked by Microsoft's `link.exe` with `/Brepro`, which removes the
  time stamp. Two computers match when they have the same Visual Studio linker
  and Windows SDK versions.
- **macOS.** Linked by Apple's linker without a debug map (`-S`): the linker
  derives each binary's UUID from its output, and the debug map would put the
  build folder into it. Two computers match when they have the same Xcode or
  Command Line Tools version.

## Checking it yourself

```
cargo xtask repro-check
```

This copies the source into two differently named folders, builds the release in
each, and compares the two binaries. It ends with `REPRODUCIBLE` and the
binary's SHA-256 hash, or stops with both hashes and keeps the two folders so the
difference can be examined. CI runs it on every change, on Linux, Windows and
macOS, on both x86-64 and ARM64, and keeps each binary and its hash for 90 days.

## Rebuilding a release

This is the procedure for registered rebuilders (keys in `release/rebuilders`;
see [RELEASE-SIGNING.md](RELEASE-SIGNING.md)). A rebuilder attests only the
targets they could build. Each target in a release needs matching rebuilds from
at least two different rebuilders, so several people can cover a release between
them: for example, two on Linux and two on Windows.

1. Get the repository and look up the release's source commit. It is the
   `"commit"` value in `release/<version>/release-record.json`.

   ```
   git clone https://github.com/ianwilliams7158/Sovereign-Commons.git
   cd Sovereign-Commons
   cargo xtask verify-release --release release/0.1.0
   ```

   At this stage `verify-release` should list at least two maintainers under
   `signed by:`; it will also report the rebuilds that are still missing.

2. Build that commit in a separate folder:

   ```
   git worktree add ../sc-rebuild <commit>
   cd ../sc-rebuild
   rustup toolchain install
   cargo xtask release-build
   ```

   On Linux, add `--target` builds for any other Linux architectures in the
   release (see [BUILDING.md](BUILDING.md)).

3. Compare your binaries with the record and write your attestation:

   ```
   cd ../Sovereign-Commons
   cargo xtask attest --release release/0.1.0 --artefacts ../sc-rebuild/target/sc-release --rebuilder your-name
   ```

   It prints `MATCHES`, `DIFFERS` or `NOT BUILT` for each target, writes
   `release/0.1.0/attestations/your-name.<your computer's target>.json`, and
   prints the command that signs it.

4. Sign the attestation with your rebuilder key:

   ```
   ssh-keygen -Y sign -f ~/.ssh/sovereign-commons-rebuild -n sovereign-commons-rebuild release/0.1.0/attestations/<file>.json
   ```

   In Windows PowerShell, write the key path as
   `$HOME\.ssh\sovereign-commons-rebuild`. This writes `<file>.json.sig` beside the
   attestation. Submit both files in a pull request.

**If your rebuild differs**, sign and submit the attestation all the same. A
signed difference stops the release from verifying until the cause is found. If
the cause turns out to be your own setup (a different Visual Studio version, for
example), withdraw the attestation by removing it in a pull request.
