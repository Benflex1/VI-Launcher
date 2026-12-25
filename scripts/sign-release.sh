#!/usr/bin/env bash
# Signs the SHA256SUMS of a release, so that the launcher and install.sh accept
# its files. Run it on the verified artifacts, just before publishing.
#
# Usage: scripts/sign-release.sh <folder with SHA256SUMS> <private key>
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
SUMS="${1:?folder with SHA256SUMS}/SHA256SUMS"
KEY="${2:?private key}"
(cd "$(dirname "$SUMS")" && sha256sum --check --strict SHA256SUMS)
openssl pkeyutl -sign -inkey "$KEY" -rawin -in "$SUMS" -out "$SUMS.sig"
openssl pkeyutl -verify -pubin -inkey "$ROOT/packaging/release-key.pem" -rawin \
  -in "$SUMS" -sigfile "$SUMS.sig"
