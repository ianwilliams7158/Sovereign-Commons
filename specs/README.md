# Preserved specifications

These are the documents this code implements. They are kept here byte for byte,
so that the software and the specifications it depends on are preserved together
and no outside source is needed to understand or rebuild it (Implementation
Blueprint, Stage 1; Technical Specification TS-INT-05 and TS-SEC-04).

They are the current versions from the Sovereign Commons document pack of
12 December 2026 (v3), unchanged.

| Folder | Contents |
| --- | --- |
| `01_Authority` | Constitution, Draft 0.7 · Technical Specification, Version 1.0 Candidate Revision 6 · Contribution Licence, Version 1.0 |
| `02_Architecture_and_Decisions` | SC-ARC-001 Repository and Knowledge Architecture v1.0 · SC-REF-001 Starter Communities and Seed Classification v1.0, with the seed as CSV · Decision and Requirements Register v1.3 (Word and CSV) · Technical Decision Log v0.7 (Word and CSV) · the decision schedules of 12 December 2026 |
| `03_Build_Documents` | Documentation Programme Index and Control Register v1.4 · Implementation Blueprint, Security and Incident Response Manual, Interoperability Guide, Testing and Acceptance Plan and Documentation Maintenance Standard v1.2 |

Where these documents and the software disagree, the documents prevail: no
software stands above the Constitution (Constitution Article 37).

## Checking them

On any platform:

```
cargo xtask verify-specs
```

Or, from inside this folder, on Linux with `sha256sum -c MANIFEST.sha256` and on
macOS with `shasum -a 256 -c MANIFEST.sha256`.

## Changing them

A document changes only through its own approval process; the protocol changes
only through Technical Specification §14.4. When a new version is approved,
replace the file, run `cargo xtask update-spec-manifest`, and commit the
document and `MANIFEST.sha256` together in one signed commit. Earlier versions
stay in the repository's history.

## Licensing

Decision OD-01 releases specifications, schemas and test vectors under CC0 1.0
(`LICENSES/CC0-1.0.txt`). Here that covers the Technical Specification and
SC-REF-001 with its CSV data. OD-01 sets no licence for the other documents in
this folder (the Constitution, the Contribution Licence, the decision records and
the build documents); they are included so that the code and the documents it
depends on are preserved together.
