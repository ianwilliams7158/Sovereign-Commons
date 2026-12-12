# Contributing

Thank you for helping to build the Commons.

## Ground rules

- The Constitution and the Technical Specification in `specs/` prevail over the
  code. Where they disagree, the code is wrong, or the documents must first be
  changed through their own process.
- You may contribute under a pseudonym. Never put anyone's real identity,
  personal details or private keys into code, tests, fixtures or examples.
- No `unsafe` code: the workspace forbids it.
- The node must never depend on an outside service it cannot work without
  (TS-INT-08).

## Before you open a pull request

Run these from the repository folder. All four must pass:

```
cargo fmt --all
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo xtask check
```

Please sign your commits (see "Signing source changes" in
[docs/RELEASE-SIGNING.md](docs/RELEASE-SIGNING.md)).

## Dependencies

Every new third-party package must:

- come from crates.io;
- carry a licence on the allowed list in `xtask/src/licence.rs`;
- be recorded by running `cargo xtask inventory`, which updates
  `DEPENDENCIES.csv`;
- be explained in the pull request: what it does, and why the code cannot
  reasonably do without it.

The reference node has no third-party dependencies at present.

## The specifications

The documents in `specs/` change only through their own approval process. See
[specs/README.md](specs/README.md).

## Licensing

Contributions are accepted under the licence of the part of the repository they
change. See [LICENSING.md](LICENSING.md).
