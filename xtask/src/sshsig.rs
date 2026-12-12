// SPDX-License-Identifier: Apache-2.0
//! OpenSSH signatures (the SSHSIG format) over release records and rebuild
//! attestations, checked by two independent Ed25519 implementations.
//!
//! Maintainers and rebuilders sign with their own Ed25519 SSH keys using the
//! standard `ssh-keygen -Y sign` command, the same keys that sign their commits.
//! Ed25519 is the signature algorithm of the mandatory suite sc-suite-1
//! (Technical Specification §4.1). Every signature is checked twice: once by the
//! RustCrypto implementation through the `ssh-key` crate, and once by this
//! module's own SSHSIG parser and the separate `ed25519-compact` implementation
//! (TS-SEC-05). A signature is accepted only if both agree.

use crate::util::Result;
use base64ct::{Base64, Encoding};
use sha2::{Digest, Sha256, Sha512};

pub const RELEASE_NAMESPACE: &str = "sovereign-commons-release";
pub const REBUILD_NAMESPACE: &str = "sovereign-commons-rebuild";

const MAGIC: &[u8] = b"SSHSIG";
const BEGIN: &str = "-----BEGIN SSH SIGNATURE-----";
const END: &str = "-----END SSH SIGNATURE-----";
const ED25519: &str = "ssh-ed25519";

/// One line of an OpenSSH allowed-signers file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signer {
    pub principal: String,
    pub namespaces: Option<Vec<String>>,
    pub key: [u8; 32],
}

impl Signer {
    pub fn allows(&self, namespace: &str) -> bool {
        match &self.namespaces {
            None => true,
            Some(list) => list.iter().any(|n| n == namespace),
        }
    }
}

/// Splits on whitespace (or on `separator`) outside double quotes.
fn split_outside_quotes(text: &str, separator: Option<char>) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in text.chars() {
        let splits = match separator {
            Some(s) => c == s,
            None => c.is_whitespace(),
        };
        if c == '"' {
            quoted = !quoted;
            current.push(c);
        } else if splits && !quoted {
            if !current.is_empty() {
                parts.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

fn read_u32(buf: &[u8], at: &mut usize) -> Result<u32> {
    let bytes = buf
        .get(*at..*at + 4)
        .ok_or("signature data ends too early")?;
    *at += 4;
    Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_string<'a>(buf: &'a [u8], at: &mut usize) -> Result<&'a [u8]> {
    let length = read_u32(buf, at)? as usize;
    let bytes = buf
        .get(*at..*at + length)
        .ok_or("signature data ends too early")?;
    *at += length;
    Ok(bytes)
}

fn put_string(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}

/// Reads an `ssh-ed25519` public key blob.
fn ed25519_key_from_blob(blob: &[u8]) -> Result<[u8; 32]> {
    let mut at = 0;
    let kind = read_string(blob, &mut at)?;
    if kind != ED25519.as_bytes() {
        return Err(format!(
            "only {ED25519} keys are accepted, not {}",
            String::from_utf8_lossy(kind)
        ));
    }
    let key = read_string(blob, &mut at)?;
    if at != blob.len() {
        return Err("unexpected data after the public key".into());
    }
    key.try_into()
        .map_err(|_| "an Ed25519 public key must be 32 bytes".to_string())
}

pub fn parse_signers(text: &str) -> Result<Vec<Signer>> {
    let mut signers = Vec::new();
    for (number, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at_line = |message: String| format!("line {}: {message}", number + 1);
        let fields = split_outside_quotes(line, None);
        if fields.len() < 3 {
            return Err(at_line(
                "expected 'principal [options] ssh-ed25519 KEY'".into(),
            ));
        }
        let principal = fields[0].clone();
        if principal.contains([',', '*', '?', '!']) {
            return Err(at_line(format!(
                "'{principal}': use one plain principal per line, without patterns"
            )));
        }
        let (options, kind_at) = if fields[1] == ED25519 {
            (None, 1)
        } else {
            (Some(fields[1].clone()), 2)
        };
        let kind = fields
            .get(kind_at)
            .ok_or_else(|| at_line("missing key type".into()))?;
        if kind != ED25519 {
            return Err(at_line(format!(
                "only {ED25519} keys are accepted, not {kind}"
            )));
        }
        let encoded = fields
            .get(kind_at + 1)
            .ok_or_else(|| at_line("missing key".into()))?;
        let blob = Base64::decode_vec(encoded)
            .map_err(|_| at_line("the key is not valid base64".into()))?;
        let key = ed25519_key_from_blob(&blob).map_err(at_line)?;

        let mut namespaces = None;
        if let Some(options) = options {
            for option in split_outside_quotes(&options, Some(',')) {
                match option.split_once('=') {
                    Some(("namespaces", value)) => {
                        let list = value
                            .trim_matches('"')
                            .split(',')
                            .map(|n| n.trim().to_string())
                            .filter(|n| !n.is_empty())
                            .collect();
                        namespaces = Some(list);
                    }
                    _ => {
                        return Err(at_line(format!(
                            "option '{option}' is not supported; only namespaces=\"...\" is"
                        )));
                    }
                }
            }
        }
        signers.push(Signer {
            principal,
            namespaces,
            key,
        });
    }
    Ok(signers)
}

/// The signer whose key made the signature, if it is allowed in the namespace.
pub fn identify<'a>(signers: &'a [Signer], key: &[u8; 32], namespace: &str) -> Option<&'a Signer> {
    signers
        .iter()
        .find(|s| &s.key == key && s.allows(namespace))
}

/// The parts of an SSHSIG signature, read without any SSH library.
#[derive(Debug)]
struct Envelope {
    public_key: [u8; 32],
    namespace: String,
    reserved: Vec<u8>,
    hash_algorithm: String,
    signature: [u8; 64],
}

fn decode_armor(text: &str) -> Result<Vec<u8>> {
    let mut inside = false;
    let mut body = String::new();
    let mut ended = false;
    for line in text.lines().map(str::trim) {
        if line == BEGIN {
            inside = true;
        } else if line == END {
            ended = inside;
            break;
        } else if inside {
            body.push_str(line);
        }
    }
    if !ended {
        return Err("not an SSH signature (missing BEGIN or END line)".into());
    }
    Base64::decode_vec(&body).map_err(|_| "the signature is not valid base64".to_string())
}

fn parse_envelope(blob: &[u8]) -> Result<Envelope> {
    if !blob.starts_with(MAGIC) {
        return Err("not an SSHSIG signature".into());
    }
    let mut at = MAGIC.len();
    if read_u32(blob, &mut at)? != 1 {
        return Err("unsupported SSHSIG version".into());
    }
    let public_key = ed25519_key_from_blob(read_string(blob, &mut at)?)?;
    let namespace = String::from_utf8(read_string(blob, &mut at)?.to_vec())
        .map_err(|_| "the namespace is not UTF-8")?;
    let reserved = read_string(blob, &mut at)?.to_vec();
    let hash_algorithm = String::from_utf8(read_string(blob, &mut at)?.to_vec())
        .map_err(|_| "the hash algorithm name is not UTF-8")?;
    let signature_blob = read_string(blob, &mut at)?;
    if at != blob.len() {
        return Err("unexpected data after the signature".into());
    }
    let mut inner = 0;
    if read_string(signature_blob, &mut inner)? != ED25519.as_bytes() {
        return Err("only Ed25519 signatures are accepted".into());
    }
    let signature: [u8; 64] = read_string(signature_blob, &mut inner)?
        .try_into()
        .map_err(|_| "an Ed25519 signature must be 64 bytes")?;
    if inner != signature_blob.len() {
        return Err("unexpected data after the signature value".into());
    }
    Ok(Envelope {
        public_key,
        namespace,
        reserved,
        hash_algorithm,
        signature,
    })
}

/// The bytes an SSHSIG signature actually covers.
fn signed_data(envelope: &Envelope, message: &[u8]) -> Result<Vec<u8>> {
    let digest = match envelope.hash_algorithm.as_str() {
        "sha512" => Sha512::digest(message).to_vec(),
        "sha256" => Sha256::digest(message).to_vec(),
        other => return Err(format!("unsupported hash algorithm '{other}'")),
    };
    let mut data = MAGIC.to_vec();
    put_string(&mut data, envelope.namespace.as_bytes());
    put_string(&mut data, &envelope.reserved);
    put_string(&mut data, envelope.hash_algorithm.as_bytes());
    put_string(&mut data, &digest);
    Ok(data)
}

/// First implementation: this module's parser with ed25519-compact.
pub fn verify_independent(armored: &str, message: &[u8], namespace: &str) -> Result<[u8; 32]> {
    let envelope = parse_envelope(&decode_armor(armored)?)?;
    if envelope.namespace != namespace {
        return Err(format!(
            "the signature is for '{}', not '{namespace}'",
            envelope.namespace
        ));
    }
    let data = signed_data(&envelope, message)?;
    let key = ed25519_compact::PublicKey::from_slice(&envelope.public_key)
        .map_err(|e| format!("invalid public key: {e}"))?;
    let signature = ed25519_compact::Signature::from_slice(&envelope.signature)
        .map_err(|e| format!("invalid signature value: {e}"))?;
    key.verify(&data, &signature)
        .map_err(|_| "the signature does not match the file".to_string())?;
    Ok(envelope.public_key)
}

/// Second implementation: RustCrypto, through the ssh-key crate.
pub fn verify_rustcrypto(armored: &str, message: &[u8], namespace: &str) -> Result<[u8; 32]> {
    let signature = ssh_key::SshSig::from_pem(armored)
        .map_err(|e| format!("not a valid SSH signature: {e}"))?;
    if signature.namespace() != namespace {
        return Err(format!(
            "the signature is for '{}', not '{namespace}'",
            signature.namespace()
        ));
    }
    let key = match signature.public_key() {
        ssh_key::public::KeyData::Ed25519(key) => key.0,
        _ => return Err("only Ed25519 signatures are accepted".into()),
    };
    ssh_key::PublicKey::from(signature.public_key().clone())
        .verify(namespace, message, &signature)
        .map_err(|_| "the signature does not match the file".to_string())?;
    Ok(key)
}

/// Accepts a signature only if both implementations accept it for the same key.
pub fn verify(armored: &str, message: &[u8], namespace: &str) -> Result<[u8; 32]> {
    let first = verify_rustcrypto(armored, message, namespace)?;
    let second = verify_independent(armored, message, namespace)?;
    if first != second {
        return Err("the two signature checkers disagree about the signing key".into());
    }
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{FIXTURES}/{name}")).unwrap()
    }

    fn fixture_bytes(name: &str) -> Vec<u8> {
        std::fs::read(format!("{FIXTURES}/{name}")).unwrap()
    }

    #[test]
    fn openssh_signatures_verify_with_both_implementations() {
        let message = fixture_bytes("message.txt");
        let signers = parse_signers(&fixture("maintainers")).unwrap();
        for (file, principal) in [
            (
                "message.txt.maintainer-one.sig",
                "maintainer-one@example.org",
            ),
            (
                "message.txt.maintainer-two.sig",
                "maintainer-two@example.org",
            ),
        ] {
            let armored = fixture(file);
            let a = verify_rustcrypto(&armored, &message, RELEASE_NAMESPACE).unwrap();
            let b = verify_independent(&armored, &message, RELEASE_NAMESPACE).unwrap();
            assert_eq!(a, b);
            let key = verify(&armored, &message, RELEASE_NAMESPACE).unwrap();
            assert_eq!(
                identify(&signers, &key, RELEASE_NAMESPACE)
                    .unwrap()
                    .principal,
                principal
            );
        }
    }

    #[test]
    fn a_changed_file_fails_in_both_implementations() {
        let mut message = fixture_bytes("message.txt");
        message.push(b'!');
        let armored = fixture("message.txt.maintainer-one.sig");
        assert!(verify_rustcrypto(&armored, &message, RELEASE_NAMESPACE).is_err());
        assert!(verify_independent(&armored, &message, RELEASE_NAMESPACE).is_err());
    }

    #[test]
    fn the_namespace_must_match() {
        let message = fixture_bytes("message.txt");
        let armored = fixture("message.txt.maintainer-one.sig");
        assert!(verify(&armored, &message, REBUILD_NAMESPACE).is_err());
        let wrong = fixture("message.txt.wrong-namespace.sig");
        assert!(verify(&wrong, &message, RELEASE_NAMESPACE).is_err());
    }

    #[test]
    fn a_damaged_signature_is_refused() {
        let message = fixture_bytes("message.txt");
        let armored = fixture("message.txt.maintainer-one.sig");
        // Change one base64 character inside the signature body.
        let mut lines: Vec<String> = armored.lines().map(str::to_string).collect();
        let middle = lines.len() / 2;
        let replacement = if lines[middle].starts_with('A') {
            "B"
        } else {
            "A"
        };
        lines[middle].replace_range(0..1, replacement);
        let damaged = lines.join("\n");
        assert!(verify(&damaged, &message, RELEASE_NAMESPACE).is_err());
        assert!(verify("not a signature", &message, RELEASE_NAMESPACE).is_err());
    }

    #[test]
    fn signer_files_are_parsed_and_namespaces_respected() {
        let signers = parse_signers(&fixture("maintainers")).unwrap();
        assert_eq!(signers.len(), 3);
        assert!(signers.iter().all(|s| s.allows(RELEASE_NAMESPACE)));
        assert!(signers.iter().all(|s| !s.allows(REBUILD_NAMESPACE)));
        assert!(parse_signers("# only a comment\n\n").unwrap().is_empty());
        let key = &fixture("maintainers")
            .lines()
            .find(|l| l.contains("ssh-ed25519"))
            .unwrap()
            .to_string();
        let encoded = key
            .split_whitespace()
            .rev()
            .find(|t| t.starts_with("AAAA"))
            .unwrap();
        assert!(parse_signers(&format!("a*b ssh-ed25519 {encoded}")).is_err());
        assert!(parse_signers(&format!("a cert-authority ssh-ed25519 {encoded}")).is_err());
        assert!(parse_signers("a ssh-rsa AAAAB3NzaC1yc2E").is_err());
    }
}
