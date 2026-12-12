# Release signing

How releases are signed, rebuilt and verified (Technical Specification TS-SEC-01
to TS-SEC-05), and how the source itself is protected.

The commands below are written for Linux, macOS and the BSDs. In Windows
PowerShell they work as written, except that key paths written `~/.ssh/<name>`
must be written `$HOME\.ssh\<name>`.

## The rules

- **Three release keys**, held by three different maintainers, are listed in
  `release/maintainers` (TS-SEC-01).
- **Two signatures**: a release counts only when at least two of those
  maintainers have signed its release record.
- **Two independent rebuilds**: every binary in a release must be rebuilt, and
  found identical, by at least two rebuilders listed in `release/rebuilders`. A
  rebuilder key can never also be a maintainer key (TS-SEC-02).
- **No automatic updates**: Sovereign Commons software never updates itself.
  People choose when to install a release (TS-SEC-03).
- **Preserved releases**: each release, with its source, record, signatures and
  attestations, is preserved as a Commons contribution once the Commons can hold
  it (TS-SEC-04).
- **Two verifiers**: every signature is checked by two independent
  implementations, which must both accept it and agree on the key (TS-SEC-05).
  One uses the RustCrypto `ssh-key` and `ed25519-dalek` crates; the other is a
  separate signature parser using `ed25519-compact`.

## Keys

Signatures are OpenSSH signatures made with Ed25519 keys. The only tool a
maintainer or rebuilder needs is `ssh-keygen`, which is part of Windows 10 and
11, macOS, Linux and the BSDs. Only plain `ssh-ed25519` keys are accepted, not
FIDO security-key (`sk-`) keys, because both verifiers must be able to check
every signature.

Make your key on your own computer, give it a passphrase when asked, and never
copy the private key anywhere else. The name after `-C` can be any name you
choose; it does not have to be your real name or a real email address.

| Role | Command |
| --- | --- |
| Maintainer | `ssh-keygen -t ed25519 -C "your-name" -f ~/.ssh/sovereign-commons-release` |
| Rebuilder | `ssh-keygen -t ed25519 -C "your-name" -f ~/.ssh/sovereign-commons-rebuild` |

If ssh-keygen reports that the `.ssh` folder does not exist, create it first with
`mkdir ~/.ssh` (in PowerShell: `mkdir $HOME\.ssh`).

To register, add one line to `release/maintainers` or `release/rebuilders`: your
name, the namespace, then the first two fields of your `.pub` file:

```
your-name namespaces="sovereign-commons-release" ssh-ed25519 AAAA...
your-name namespaces="sovereign-commons-rebuild" ssh-ed25519 AAAA...
```

The first form goes in `release/maintainers`, the second in `release/rebuilders`.
Changes to either file go through a pull request.

## Making a release

1. **Set the version.** Change `version` under `[workspace.package]` in
   `Cargo.toml`, run `cargo update --workspace` to record it in `Cargo.lock`, and
   merge the change. Tag the merged commit for convenience
   (`git tag -s v0.1.0 -m "Sovereign Commons 0.1.0"`); the signed release record
   is what counts.

2. **Build.** On each platform, from a clean checkout of that commit, run
   `cargo xtask release-build` (plus `--target` builds for other Linux
   architectures). Gather every `target/sc-release/<target>/` folder into one
   folder beside the repository folder, for example `../artefacts/`. (Inside the
   repository it would count as an uncommitted change, and the next step would
   refuse to run.)

3. **Write the record.** From a clean checkout of the release commit:

   ```
   cargo xtask release-record --version 0.1.0 --artefacts ../artefacts
   ```

   This writes `release/0.1.0/release-record.json`, naming the commit, the
   toolchain, the hashes of every pinned input and the hash of every binary.

4. **Sign.** At least two maintainers each sign the record:

   ```
   ssh-keygen -Y sign -f ~/.ssh/sovereign-commons-release -n sovereign-commons-release release/0.1.0/release-record.json
   mkdir -p release/0.1.0/signatures
   mv release/0.1.0/release-record.json.sig release/0.1.0/signatures/your-name.sig
   ```

   In PowerShell, the last two lines are:

   ```powershell
   New-Item -ItemType Directory -Force release\0.1.0\signatures
   Move-Item release\0.1.0\release-record.json.sig release\0.1.0\signatures\your-name.sig
   ```

5. **Rebuild.** Rebuilders follow [REPRODUCIBLE-BUILDS.md](REPRODUCIBLE-BUILDS.md)
   and add their signed attestations.

6. **Verify.**

   ```
   cargo xtask verify-release --release release/0.1.0
   ```

   This must end with `VERIFIED`. It lists who signed, who rebuilt each target,
   and any problem found.

7. **Publish** the binaries with the record, signatures and attestations.

## Checking a single signature

```
cargo xtask verify-signature --signers release/maintainers --namespace sovereign-commons-release --signature release/0.1.0/signatures/your-name.sig --file release/0.1.0/release-record.json
```

On Linux, macOS and the BSDs, OpenSSH can check it on its own:

```
ssh-keygen -Y verify -f release/maintainers -I your-name -n sovereign-commons-release -s release/0.1.0/signatures/your-name.sig < release/0.1.0/release-record.json
```

## Signing source changes

Every maintainer should sign their commits with an everyday SSH key (not the
release key). On Linux, macOS and the BSDs:

```
git config --global gpg.format ssh
git config --global user.signingkey "$HOME/.ssh/id_ed25519.pub"
git config --global commit.gpgsign true
git config --global tag.gpgsign true
```

In PowerShell, the second line is:

```powershell
git config --global user.signingkey "$HOME\.ssh\id_ed25519.pub"
```

Then add the same public key to GitHub as a signing key: **Settings → SSH and
GPG keys → New SSH key**, with **Key type** set to **Signing Key**.

## Protecting the repository

In the repository on GitHub: **Settings → Rules → Rulesets → New ruleset → New
branch ruleset**. Name it `main`, set **Enforcement status** to **Active**, and
under **Target branches** choose **Add target → Include default branch**. Then
tick:

- **Restrict deletions**
- **Block force pushes**
- **Require a pull request before merging**
- **Require status checks to pass**, adding the CI checks once they have run at
  least once
- **Require signed commits**, once everyone who contributes regularly signs their
  commits

and press **Create**.
