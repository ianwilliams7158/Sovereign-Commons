# Licensing

Decision OD-01 sets three licences:

| Part | Licence | Full text |
| --- | --- | --- |
| The reference node (`crates/sc-node`) | AGPL-3.0-or-later | [LICENSES/AGPL-3.0-or-later.txt](LICENSES/AGPL-3.0-or-later.txt) |
| Reusable libraries, and the build tooling (`xtask`) | Apache-2.0 | [LICENSES/Apache-2.0.txt](LICENSES/Apache-2.0.txt) |
| Specifications, schemas and test vectors, including `xtask/tests/fixtures` | CC0-1.0 | [LICENSES/CC0-1.0.txt](LICENSES/CC0-1.0.txt) |

Each crate states its licence in its `Cargo.toml`, and each source file carries
an `SPDX-License-Identifier` line. The documents in `specs/` are covered in
[specs/README.md](specs/README.md).

Contributions are accepted under the licence of the part of the repository they
change.

Third-party packages keep their own licences. Each one is listed, with its
licence, in [DEPENDENCIES.csv](DEPENDENCIES.csv), and only licences on the allowed
list in `xtask/src/licence.rs` are accepted: permissive licences that can be
combined with both AGPL-3.0 and Apache-2.0.
