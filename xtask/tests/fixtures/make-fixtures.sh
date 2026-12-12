#!/bin/sh
# SPDX-License-Identifier: CC0-1.0
# Regenerates the signature fixtures used by the xtask tests.
#
# Needs OpenSSH 8.1 or later, so that the tests check real `ssh-keygen -Y sign`
# output. The private keys are made in a temporary folder and deleted at the
# end: only public keys, messages and signatures are kept. None of these keys
# belongs to anyone.
set -eu
cd "$(dirname "$0")"

keys=$(mktemp -d)
trap 'rm -rf "$keys"' EXIT

if command -v sha256sum >/dev/null 2>&1; then
  sha() { sha256sum "$1" | cut -d' ' -f1; }
else
  sha() { shasum -a 256 "$1" | cut -d' ' -f1; }
fi

for who in maintainer-one maintainer-two maintainer-three rebuilder-one rebuilder-two outsider; do
  ssh-keygen -q -t ed25519 -N '' -C "$who@example.org" -f "$keys/$who"
done
pub() { cut -d' ' -f1,2 "$keys/$1.pub"; }

{
  echo "# Test maintainers for the xtask tests. These are not anyone's real keys."
  for who in maintainer-one maintainer-two maintainer-three; do
    echo "$who@example.org namespaces=\"sovereign-commons-release\" $(pub "$who")"
  done
} > maintainers

{
  echo "# Test rebuilders for the xtask tests. These are not anyone's real keys."
  for who in rebuilder-one rebuilder-two; do
    echo "$who@example.org namespaces=\"sovereign-commons-rebuild\" $(pub "$who")"
  done
} > rebuilders

sign() { # key namespace file output
  rm -f "$3.sig"
  ssh-keygen -q -Y sign -f "$keys/$1" -n "$2" "$3"
  if [ "$3.sig" != "$4" ]; then mv "$3.sig" "$4"; fi
}

printf 'Sovereign Commons signature test message.\n' > message.txt
sign maintainer-one sovereign-commons-release message.txt message.txt.maintainer-one.sig
sign maintainer-two sovereign-commons-release message.txt message.txt.maintainer-two.sig
sign maintainer-one file message.txt message.txt.wrong-namespace.sig

WINDOWS=4b2e0d1f6a6c7b8e9d0c1b2a39485766758493a2b1c0d9e8f7a6b5c4d3e2f101
LINUX=9a8b7c6d5e4f30211203f4e5d6c7b8a99a8b7c6d5e4f30211203f4e5d6c7b8a9
REBUILT_OTHER=0000000000000000000000000000000000000000000000000000000000000001
ZERO=0000000000000000000000000000000000000000000000000000000000000000
COMMIT=0000000000000000000000000000000000000000

cat > release-record.json <<EOF
{
  "artefacts": [
    {
      "file": "sc-node.exe",
      "sha256": "$WINDOWS",
      "size": 7,
      "target": "x86_64-pc-windows-msvc"
    },
    {
      "file": "sc-node",
      "sha256": "$LINUX",
      "size": 5,
      "target": "x86_64-unknown-linux-musl"
    }
  ],
  "build_instructions": "docs/REPRODUCIBLE-BUILDS.md",
  "format": "sovereign-commons/release-record/1",
  "inputs": {
    "Cargo.lock": "$ZERO",
    "DEPENDENCIES.csv": "$ZERO",
    "release/maintainers": "$ZERO",
    "release/rebuilders": "$ZERO",
    "rust-toolchain.toml": "$ZERO",
    "specs/MANIFEST.sha256": "$ZERO"
  },
  "source": {
    "commit": "$COMMIT",
    "repository": "https://github.com/ianwilliams7158/Sovereign-Commons",
    "tree": "$COMMIT"
  },
  "toolchain": "1.100.1",
  "version": "0.0.0"
}
EOF
RECORD=$(sha release-record.json)

for who in maintainer-one maintainer-two maintainer-three outsider; do
  sign "$who" sovereign-commons-release release-record.json "release-record.json.$who.sig"
done

W=x86_64-pc-windows-msvc
L=x86_64-unknown-linux-musl

result() { # target expected rebuilt
  if [ "$2" = "$3" ]; then m=true; else m=false; fi
  printf '    {\n      "expected": "%s",\n      "match": %s,\n      "rebuilt": "%s",\n      "target": "%s"\n    }' "$2" "$m" "$3" "$1"
}

attestation() { # rebuilder all-match output result...
  who=$1 all=$2 out=$3
  shift 3
  {
    echo '{'
    echo "  \"all_match\": $all,"
    echo '  "format": "sovereign-commons/rebuild-attestation/1",'
    echo '  "host": "x86_64-unknown-linux-gnu",'
    echo "  \"rebuilder\": \"$who\","
    echo "  \"record_sha256\": \"$RECORD\","
    echo '  "results": ['
    left=$#
    for r in "$@"; do
      left=$((left - 1))
      if [ "$left" -gt 0 ]; then printf '%s,\n' "$r"; else printf '%s\n' "$r"; fi
    done
    echo '  ],'
    echo '  "toolchain": "rustc 1.100.1 (20ddd0171 2026-11-25)"'
    echo '}'
  } > "$out"
  sign "$who" sovereign-commons-rebuild "$out" "$out.sig"
}

attestation rebuilder-one true attestation-rebuilder-one.json \
  "$(result $W $WINDOWS $WINDOWS)" "$(result $L $LINUX $LINUX)"
attestation rebuilder-two true attestation-rebuilder-two.json \
  "$(result $W $WINDOWS $WINDOWS)" "$(result $L $LINUX $LINUX)"
attestation rebuilder-two false attestation-rebuilder-mismatch.json \
  "$(result $W $WINDOWS $WINDOWS)" "$(result $L $LINUX $REBUILT_OTHER)"
attestation rebuilder-one true attestation-rebuilder-one-linux.json "$(result $L $LINUX $LINUX)"
attestation rebuilder-two true attestation-rebuilder-two-linux.json "$(result $L $LINUX $LINUX)"
attestation rebuilder-one true attestation-rebuilder-one-windows.json "$(result $W $WINDOWS $WINDOWS)"
attestation rebuilder-two true attestation-rebuilder-two-windows.json "$(result $W $WINDOWS $WINDOWS)"

echo "fixtures regenerated"
