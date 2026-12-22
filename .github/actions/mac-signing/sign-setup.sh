#!/bin/bash
set -euo pipefail

if [ -z "${CERTIFICATE:-}" ]; then
  if [ "${REQUIRED:-false}" = "true" ]; then
    echo "::error::The APPLE_CERTIFICATE secret is missing"
    exit 1
  fi
  echo "::warning::APPLE_CERTIFICATE is not set, so the macOS app gets an ad-hoc signature"
  exit 0
fi

work=$(mktemp -d "$RUNNER_TEMP/signing.XXXXXX")
keychain="$work/signing.keychain-db"
password=$(openssl rand -hex 24)
trap 'rm -f "$work/certificate.p12"' EXIT

(umask 077 && printf '%s' "$CERTIFICATE" | base64 --decode > "$work/certificate.p12")
curl -fsSL --retry 3 https://www.apple.com/certificateauthority/AppleWWDRCAG3.cer -o "$work/apple.cer"

security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$work/apple.cer" -k "$keychain" >/dev/null
security import "$work/certificate.p12" -k "$keychain" -f pkcs12 -P "${CERTIFICATE_PASSWORD:-}" -T /usr/bin/codesign >/dev/null
security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$keychain" >/dev/null
security list-keychains -d user -s "$keychain" $(security list-keychains -d user | tr -d '"')

identity=$(security find-identity -v -p codesigning "$keychain" | awk 'NR==1 && $2 ~ /^[0-9A-F]{40}$/ {print $2}')
if [ -z "$identity" ]; then
  echo "::error::APPLE_CERTIFICATE holds no valid signing identity; export the certificate together with its private key and check its expiry date"
  exit 1
fi

cp /usr/bin/true "$work/probe"
codesign --force --sign "$identity" "$work/probe" 2>/dev/null
team=$(codesign -dv "$work/probe" 2>&1 | sed -n 's/^TeamIdentifier=//p')
if [ "$team" != "$TEAM" ]; then
  echo "::error::APPLE_CERTIFICATE belongs to team $team, expected $TEAM"
  exit 1
fi

echo "APPLE_SIGNING_IDENTITY=$identity" >> "$GITHUB_ENV"
echo "signing as team $team"
