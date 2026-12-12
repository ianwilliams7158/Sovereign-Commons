# Sovereign Commons

A decentralised, community-governed, free-forever, peer-to-peer and
cryptographically verifiable repository for all human knowledge: art, science,
culture, language, expression, practical and mechanical skill, and everything in
between.

The Commons is governed by its Constitution and built to its Technical
Specification. Both are preserved in [`specs/`](specs/), and no software stands
above the Constitution.

## Status

Stage 1 of the Implementation Blueprint: the build and preservation foundation.
The node, `sc-node`, has no network, storage or governance functions yet. What is
here is the groundwork every later stage relies on:

- a pinned compiler and locked dependencies, so any build can be repeated exactly;
- reproducible release builds, checked by building twice in different folders;
- release signing and independent rebuild attestations (TS-SEC-01, TS-SEC-02),
  with every signature checked by two independent implementations (TS-SEC-05);
- the governing documents preserved byte for byte, with checksums;
- a dependency inventory with licence checks;
- tests and continuous integration on Linux, Windows and macOS, on both x86-64
  and ARM64.

## Try it

Install [Git](https://git-scm.com) and [rustup](https://rustup.rs), then:

```
git clone https://github.com/ianwilliams7158/Sovereign-Commons.git
cd Sovereign-Commons
cargo run -p sc-node
```

The first build fetches the pinned Rust toolchain (1.100.1). Step-by-step
instructions for Windows, Linux, macOS, the BSDs and single-board computers are
in [docs/BUILDING.md](docs/BUILDING.md).

## Commands

| Command | What it does |
| --- | --- |
| `cargo run -p sc-node` | Runs the node |
| `cargo test --workspace` | Runs every test |
| `cargo xtask check` | Checks the preserved specifications and the dependency inventory |
| `cargo xtask release-build` | Builds the release binary for this computer |
| `cargo xtask repro-check` | Builds the release twice, in different folders, and compares the results |
| `cargo xtask help` | Lists every build-tool command |

## Layout

| Path | Contents |
| --- | --- |
| `crates/sc-node` | The reference node |
| `xtask` | Build, release and verification tooling |
| `specs` | The governing documents, preserved byte for byte |
| `release` | Release keys, and each release's record, signatures and attestations |
| `docs` | Building, reproducible builds and release signing |
| `DEPENDENCIES.csv` | Every third-party package, with its version, licence and checksum |
| `LICENSES` | Full licence texts |

## Platforms

The Commons is meant to run on any computer, single-board computer or operating
system. Every change is built and tested on Linux, Windows and macOS, on both
x86-64 and ARM64, and compile-checked for 32-bit ARM and x86, RISC-V, POWER,
IBM Z (a big-endian machine), FreeBSD, NetBSD, illumos, Android and 32-bit
Windows.

## Licensing

Reference node: AGPL-3.0-or-later. Reusable libraries and the build tooling:
Apache-2.0. Specifications, schemas and test vectors: CC0-1.0 (decision OD-01).
Details are in [LICENSING.md](LICENSING.md).

## Contributing and security

See [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md).
