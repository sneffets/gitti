#!/usr/bin/env bash
# Imports the Developer ID Application certificate for signing into a temporary keychain,
# and deletes that keychain again. For the release workflow (a CI runner); locally the
# login keychain already holds the identity and package-release.sh just needs its name.
#   scripts/macos-keychain.sh import   # prints the identity's SHA-1 (MACOS_SIGN_IDENTITY)
#   scripts/macos-keychain.sh delete
# import reads MACOS_CERTIFICATE_P12 (the .p12 export, base64-encoded) and
# MACOS_CERTIFICATE_PASSWORD (its export password). The keychain lives in
# $RUNNER_TEMP (or $TMPDIR) with a random password and is added to the user's search list.
set -euo pipefail
dir=${RUNNER_TEMP:-${TMPDIR:-/tmp}}
keychain=$dir/gitti-signing.keychain-db

case "${1:-}" in
  import)
    : "${MACOS_CERTIFICATE_P12:?MACOS_CERTIFICATE_P12 (base64 of the .p12) is not set}"
    : "${MACOS_CERTIFICATE_PASSWORD:?MACOS_CERTIFICATE_PASSWORD is not set}"
    p12=$(mktemp "$dir/cert.XXXXXX")
    trap 'rm -f "$p12"' EXIT
    printf '%s' "$MACOS_CERTIFICATE_P12" | base64 --decode > "$p12"
    password=$(openssl rand -hex 24)
    security create-keychain -p "$password" "$keychain"
    # Locks again after 6 h, not after the default 5 min of a long notarization wait.
    security set-keychain-settings -lut 21600 "$keychain"
    security unlock-keychain -p "$password" "$keychain"
    security import "$p12" -k "$keychain" -f pkcs12 -P "$MACOS_CERTIFICATE_PASSWORD" \
      -T /usr/bin/codesign >/dev/null
    # Lets codesign use the key without a UI prompt.
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" \
      "$keychain" >/dev/null
    # Search list: the new keychain first, then the existing ones (unquoted: one per line).
    # shellcheck disable=SC2046
    security list-keychains -d user -s "$keychain" \
      $(security list-keychains -d user | tr -d '"')
    identity=$(security find-identity -v -p codesigning "$keychain" \
      | awk '/"Developer ID Application: / { print $2; exit }')
    if [ -z "$identity" ]; then
      echo "the certificate holds no valid \"Developer ID Application\" identity:" >&2
      security find-identity -v -p codesigning "$keychain" >&2
      exit 1
    fi
    echo "$identity"
    ;;
  delete)
    if [ -f "$keychain" ]; then
      security delete-keychain "$keychain"
      echo "deleted $keychain"
    fi
    ;;
  *)
    sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//' >&2
    exit 2
    ;;
esac
