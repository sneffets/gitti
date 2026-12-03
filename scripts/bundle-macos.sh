#!/usr/bin/env bash
# Builds gitti in release mode and wraps it into target/release/gitti.app (icon, bundle id,
# licences; scripts/package-lib.sh, the same bundle as the release archives),
# so it can be started from Finder / Dock / Spotlight. Copy the .app to /Applications.
#   scripts/bundle-macos.sh
# GITTI_BUILD_PROFILE=release-lowmem builds without LTO: much faster, a bit slower binary
# (the bundle then lands in target/release-lowmem/gitti.app).
set -euo pipefail
cd "$(dirname "$0")/.."
. scripts/steps.sh
. scripts/build-profile.sh
. scripts/package-lib.sh
step "icons: checking assets/icon/*.svg against sources.hash (renders only if they changed)"
cargo run -p xtask -- icons
step "building gitti (cargo profile $PROFILE)"
build_note
cargo build --profile "$PROFILE" -p gitti-app
step "bundling target/$PROFILE/gitti.app"
VERSION=$(crate_version gitti-app)
APP=target/$PROFILE/gitti.app
make_app_bundle "target/$PROFILE/gitti" "$APP" "$VERSION"
step "signing ad hoc (so Gatekeeper accepts the locally built bundle)"
codesign --force --sign - "$APP" >/dev/null 2>&1
done_steps "$APP"
