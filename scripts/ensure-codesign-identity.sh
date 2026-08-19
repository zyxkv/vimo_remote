#!/bin/zsh
set -euo pipefail
IDENTITY="xiaomi-vibe-local"
DIR="${HOME}/Library/Application Support/xiaomi-vibe"
P12="$DIR/codesign.p12"
PASS="vibe-local"

if security find-identity -v -p codesigning 2>/dev/null | grep -q "\"$IDENTITY\""; then
  echo "$IDENTITY"
  exit 0
fi

mkdir -p "$DIR"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

cat > "$TMP/cert.cnf" <<'EOF'
[req]
distinguished_name = dn
x509_extensions = v3
prompt = no
[dn]
CN = xiaomi-vibe-local
O = XiaomiRemote
[v3]
basicConstraints = CA:FALSE
keyUsage = digitalSignature
extendedKeyUsage = codeSigning
EOF

openssl req -x509 -newkey rsa:2048 -sha256 -days 3650 -nodes \
  -keyout "$TMP/key.pem" -out "$TMP/cert.pem" -config "$TMP/cert.cnf"

export_p12() {
  openssl pkcs12 -export -out "$P12" -inkey "$TMP/key.pem" -in "$TMP/cert.pem" \
    -name "$IDENTITY" -passout "pass:$PASS" "$@"
}

if ! export_p12 -legacy 2>/dev/null; then
  export_p12 -macalg sha1 -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES
fi

security import "$P12" -k ~/Library/Keychains/login.keychain-db -P "$PASS" -A \
  -T /usr/bin/codesign -T /usr/bin/security >/dev/null

security set-key-partition-list -S apple-tool:,apple:,codesign: -s -D "$IDENTITY" \
  ~/Library/Keychains/login.keychain-db >/dev/null 2>&1 || true

if ! security find-identity -v -p codesigning 2>/dev/null | grep -q "\"$IDENTITY\""; then
  echo "failed to install $IDENTITY" >&2
  exit 1
fi
echo "$IDENTITY"
