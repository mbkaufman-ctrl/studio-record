#!/bin/sh
# Prints Sparkle's EdDSA public key for a private key.
#
#   printf '%s' "$SPARKLE_ED_PRIVATE_KEY" | scripts/sparkle-public-key.sh
#
# The private key is what `generate_keys -x` exports: base64 of the 32-byte
# Ed25519 seed. The output is the base64 public key Sparkle expects in
# SUPublicEDKey. Needs OpenSSL 3 (macOS's LibreSSL has no Ed25519); set
# OPENSSL to override the one from Homebrew.
set -eu
openssl="${OPENSSL:-$(brew --prefix openssl@3 2>/dev/null)/bin/openssl}"
[ -x "$openssl" ] || { echo "OpenSSL 3 not found (brew install openssl@3)" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# PKCS#8 header for an Ed25519 private key (RFC 8410), then the seed.
printf '\060\056\002\001\000\060\005\006\003\053\145\160\004\042\004\040' > "$work/key.der"
base64 -d >> "$work/key.der"
size=$(wc -c < "$work/key.der" | tr -d ' ')
[ "$size" -eq 48 ] || { echo "expected a 32-byte base64 seed" >&2; exit 1; }
"$openssl" pkey -inform DER -in "$work/key.der" -pubout -outform DER | tail -c 32 | base64
