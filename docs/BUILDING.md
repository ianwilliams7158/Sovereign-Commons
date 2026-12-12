# Building Sovereign Commons

The steps are the same everywhere: install Git and rustup, clone the repository,
and use `cargo`. The exact Rust version is pinned in `rust-toolchain.toml`, and
`rustup toolchain install` fetches it.

- [Windows 11](#windows-11)
- [Linux](#linux)
- [macOS](#macos)
- [FreeBSD, NetBSD and illumos](#freebsd-netbsd-and-illumos)
- [Single-board computers](#single-board-computers)
- [Without rustup](#without-rustup)
- [What to expect](#what-to-expect)

## Windows 11

Works on x86-64 and ARM64 laptops alike.

1. Open **PowerShell** and install Git:

   ```powershell
   winget install --id Git.Git -e
   ```

2. Download **rustup-init.exe** from <https://rustup.rs> and run it. If it reports
   that the Visual C++ prerequisites are missing, choose
   **1) Quick install via the Visual Studio Community installer** and let the
   Visual Studio Installer finish. Back in the rustup window, press **Enter** to
   accept the default installation.

3. Close PowerShell and open a new window, so it finds the new commands. Then:

   ```powershell
   git clone https://github.com/ianwilliams7158/Sovereign-Commons.git
   cd Sovereign-Commons
   rustup toolchain install
   cargo run -p sc-node
   cargo test --workspace
   cargo xtask check
   ```

4. To build the release binary and check it is reproducible:

   ```powershell
   cargo xtask release-build
   cargo xtask repro-check
   ```

   The binary is written to `target\sc-release\x86_64-pc-windows-msvc\sc-node.exe`
   (`aarch64-pc-windows-msvc` on an ARM laptop), with its SHA-256 hash in
   `SHA256SUMS` beside it.

## Linux

1. Install Git, a C compiler and curl. For example:

   | Distribution | Command |
   | --- | --- |
   | Debian, Ubuntu and derivatives | `sudo apt install git build-essential curl` |
   | Fedora | `sudo dnf install git gcc curl` |
   | Arch | `sudo pacman -S --needed git base-devel curl` |
   | openSUSE | `sudo zypper install git gcc curl` |
   | Alpine | `sudo apk add git build-base curl` |

2. Install rustup, accepting the defaults, then open a new terminal:

   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   ```

3. Clone, build and test:

   ```sh
   git clone https://github.com/ianwilliams7158/Sovereign-Commons.git
   cd Sovereign-Commons
   rustup toolchain install
   cargo run -p sc-node
   cargo test --workspace
   cargo xtask check
   ```

4. Linux release binaries are static (musl) and linked by Rust's own linker, so
   one file runs on any Linux distribution of the same architecture. Add the musl
   standard library once, then build and check:

   ```sh
   rustup target add "$(rustc -vV | sed -n 's/^host: //p' | sed 's/-linux-gnu/-linux-musl/')"
   cargo xtask release-build
   cargo xtask repro-check
   ```

   The binary is written to `target/sc-release/<target>/sc-node`, for example
   `target/sc-release/x86_64-unknown-linux-musl/sc-node`.

   Because no C toolchain is involved, one Linux computer can build release
   binaries for every Linux architecture. For example, for 64-bit ARM:

   ```sh
   rustup target add aarch64-unknown-linux-musl
   cargo xtask release-build --target aarch64-unknown-linux-musl
   ```

   The same works for `armv7-unknown-linux-musleabihf` (32-bit ARM),
   `riscv64gc-unknown-linux-musl` and `i686-unknown-linux-musl`.

## macOS

```sh
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Open a new terminal, then follow step 3 of the Linux instructions. Release builds
need nothing extra: `cargo xtask release-build` and `cargo xtask repro-check`.

## FreeBSD, NetBSD and illumos

Install Git and curl with the system's package manager (for example
`sudo pkg install git curl` on FreeBSD), install rustup with the same `curl`
command as Linux, then follow step 3 of the Linux instructions.

## Single-board computers

A board running Linux follows the Linux instructions. Building on a small board
is slower but needs nothing extra. Alternatively, build the release binary for
the board's architecture on another Linux computer, as in step 4 of the Linux
instructions, and copy the single file across.

## Without rustup

On systems that rustup does not support (OpenBSD, for example), use the system's
own Rust package. Any compiler from 1.100 onwards builds the code and runs the
tests. Only binaries built with the pinned toolchain are expected to match
published release hashes.

## What to expect

`cargo run -p sc-node` prints the node's version, its stage, and the
specifications it was built against. `cargo test --workspace` should report
every test passing, and `cargo xtask check` should end with:

```
specs: 19 documents match specs/MANIFEST.sha256
inventory: 65 dependencies listed and up to date
```

`cargo xtask repro-check` ends with `REPRODUCIBLE`, the target and the binary's
SHA-256 hash.
