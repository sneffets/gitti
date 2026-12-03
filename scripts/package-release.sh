#!/usr/bin/env bash
# Packages the release archives from built binaries: one archive per app (gitti, gitty) into
# OUTDIR, named <app>-<version>-<platform>-<arch>, each crate with its own version. Used by
# .github/workflows/release.yml; runs locally the same way (see RELEASING.md).
#   scripts/package-release.sh macos   OUTDIR BINDIR [BINDIR2]  # gitti.app (zip) + gitty (zip);
#                                                               # two BINDIRs (arm64 + x86_64) → universal
#   scripts/package-release.sh windows OUTDIR BINDIR            # gitti.exe, gitty.exe → two zips
#   scripts/package-release.sh linux   OUTDIR BINDIR            # gitti (+ desktop entry, icons,
#                                                               # install.sh) and gitty → two .tar.gz
# BINDIR holds the binaries, e.g. target/release. The archive paths are printed at the end.
#
# macOS signing, from the environment (nothing set: signed ad hoc, as bundle-macos.sh does):
#   MACOS_SIGN_IDENTITY   a "Developer ID Application" identity in the keychain (name or SHA-1;
#                         scripts/macos-keychain.sh imports one): hardened runtime + timestamp.
#   Notarization (needs MACOS_SIGN_IDENTITY), either an App Store Connect API key:
#     APPLE_API_KEY (the .p8 file's text, or it base64-encoded), APPLE_API_KEY_ID, APPLE_API_ISSUER_ID
#   or an Apple ID with an app-specific password:
#     APPLE_ID, APPLE_ID_PASSWORD, APPLE_TEAM_ID
#   The app is then stapled; gitty, a bare binary, can't be (Gatekeeper looks its ticket up online).
set -euo pipefail

usage() {
  sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//' >&2
  exit 2
}
[ $# -ge 3 ] || usage
platform=$1
mkdir -p "$2"
out=$(cd "$2" && pwd)
shift 2
bindirs=()
for d in "$@"; do
  [ -d "$d" ] || { echo "not a folder: $d" >&2; exit 2; }
  bindirs+=("$(cd "$d" && pwd)")
done

cd "$(dirname "$0")/.."
. scripts/steps.sh
. scripts/package-lib.sh

GITTI_VERSION=$(crate_version gitti-app)
GITTY_VERSION=$(crate_version gitty)
work=$(mktemp -d "$out/.work.XXXXXX")
trap 'rm -rf "$work"' EXIT
archives=()

need() {
  local f
  for f in "$@"; do
    [ -f "$f" ] || { echo "missing: $f (build it first)" >&2; exit 1; }
  done
}

# `make_zip PARENT NAME ZIP`: NAME (a folder or file in PARENT) into ZIP.
make_zip() {
  rm -f "$3"
  (cd "$1" && zip -q -r -X "$3" "$2")
}

# `make_tar PARENT NAME TARGZ`: owner and group of the entries are root, not the builder.
make_tar() {
  if tar --version 2>/dev/null | grep -q 'GNU tar'; then
    tar -C "$1" --owner=0 --group=0 --numeric-owner -czf "$3" "$2"
  else
    tar -C "$1" --uid 0 --gid 0 -czf "$3" "$2"
  fi
}

# `readme APP PLATFORM VERSION`: the install note shipped as README.txt.
readme() {
  local app=$1 platform=$2 version=$3
  local repo=https://github.com/sneffets/gitti
  case "$app" in
    gitti) echo "gitti $version: a git GUI with hunk and line staging." ;;
    gitty) echo "gitty $version: the terminal UI of gitti, a git client with hunk and line staging." ;;
  esac
  echo "$repo"
  echo
  echo "Needs git 2.36 or newer on PATH."
  [ "$app" = gitty ] && echo "Needs a terminal with 24-bit colour (e.g. Windows Terminal, iTerm2, kitty, WezTerm, GNOME Terminal)."
  echo
  case "$platform-$app" in
    windows-gitti)
      cat <<'EOF'
Install: unpack this folder anywhere, e.g. into %LOCALAPPDATA%\Programs\gitti, and start
gitti.exe. To find it in the Start menu, right-click gitti.exe > Pin to Start. To start it
from a terminal as `gitti`, add the folder to your user PATH.
Git for Windows: https://git-scm.com/download/win

Uninstall: delete the folder (and the Start menu pin). Settings and the git command log are
in %APPDATA%\gitti; delete that folder too to remove everything.
EOF
      ;;
    windows-gitty)
      cat <<'EOF'
Install: unpack this folder anywhere and add it to your user PATH, or copy gitty.exe into a
folder that is on PATH. Start it in a repository: `gitty` (? lists the keys).
Git for Windows: https://git-scm.com/download/win

Uninstall: delete gitty.exe. Settings and the git command log are in %APPDATA%\gitti
(shared with gitti).
EOF
      ;;
    linux-gitti)
      cat <<'EOF'
Install for the current user: ./install.sh
  gitti into ~/.local/bin (make sure it is on PATH), the desktop entry, icons and licences
  into ~/.local/share.
System-wide: sudo ./install.sh /usr/local
Uninstall: ./install.sh --uninstall   (or: sudo ./install.sh --uninstall /usr/local)
Settings and the git command log are in ~/.config/gitti.

Built on Ubuntu 22.04: needs glibc 2.35 or newer and these libraries, present on most
desktops (Debian / Ubuntu package names):
  libfontconfig1 libfreetype6 libxcb1 libxkbcommon0 libxkbcommon-x11-0
  libwayland-client0 libvulkan1 and a Vulkan driver (mesa-vulkan-drivers)
EOF
      ;;
    linux-gitty)
      cat <<'EOF'
Install: copy gitty into a folder on PATH, e.g.
  install -Dm755 gitty ~/.local/bin/gitty
Uninstall: delete it again. Settings and the git command log are in ~/.config/gitti
(shared with gitti).

Built on Ubuntu 22.04: needs glibc 2.35 or newer.
EOF
      ;;
    macos-gitty)
      cat <<'EOF'
Install: copy gitty into a folder on PATH, e.g.
  sudo install -m755 gitty /usr/local/bin/gitty
Uninstall: delete it again. Settings and the git command log are in
~/Library/Application Support/gitti (shared with gitti).

If this download is not notarized (see the release notes), macOS refuses to start it the
first time; allow it with
  xattr -d com.apple.quarantine gitty
EOF
      ;;
  esac
  echo
  echo "Licences: gitti and gitty are GPL-3.0-or-later (COPYING); the third-party components"
  echo "and their licences are listed in THIRD-PARTY-LICENSES.txt."
  echo "Verify this download (checksums, build provenance): $repo/blob/main/RELEASING.md#verifying-a-download"
}

# ---- Windows ------------------------------------------------------------------------------

package_windows() {
  local bin=${bindirs[0]} app version name
  need "$bin/gitti.exe" "$bin/gitty.exe"
  for app in gitti gitty; do
    version=$GITTI_VERSION
    [ "$app" = gitty ] && version=$GITTY_VERSION
    name=$app-$version-windows-x86_64
    step "packaging $name.zip"
    mkdir -p "$work/$name"
    cp "$bin/$app.exe" "$work/$name/"
    copy_licences "$app" "$work/$name/licenses"
    readme "$app" windows "$version" | awk '{ printf "%s\r\n", $0 }' > "$work/$name/README.txt"
    make_zip "$work" "$name" "$out/$name.zip"
    archives+=("$out/$name.zip")
  done
}

# ---- Linux --------------------------------------------------------------------------------

package_linux() {
  local bin=${bindirs[0]} name png size
  need "$bin/gitti" "$bin/gitty"
  name=gitti-$GITTI_VERSION-linux-x86_64
  step "packaging $name.tar.gz"
  # A prefix tree (bin/, share/) that install.sh copies into ~/.local or another prefix.
  local root=$work/$name
  install -d "$root/bin" "$root/share/applications"
  install -m755 "$bin/gitti" "$root/bin/gitti"
  for png in assets/icon/hicolor/*/apps/"$APP_ID".png; do
    size=$(basename "$(dirname "$(dirname "$png")")")
    install -d "$root/share/icons/hicolor/$size/apps"
    install -m644 "$png" "$root/share/icons/hicolor/$size/apps/$APP_ID.png"
  done
  install -m644 "assets/linux/$APP_ID.desktop" "$root/share/applications/$APP_ID.desktop"
  copy_licences gitti "$root/share/doc/gitti"
  install -m755 assets/linux/install.sh "$root/install.sh"
  readme gitti linux "$GITTI_VERSION" > "$root/README.txt"
  make_tar "$work" "$name" "$out/$name.tar.gz"
  archives+=("$out/$name.tar.gz")

  name=gitty-$GITTY_VERSION-linux-x86_64
  step "packaging $name.tar.gz"
  install -d "$work/$name"
  install -m755 "$bin/gitty" "$work/$name/gitty"
  copy_licences gitty "$work/$name"
  readme gitty linux "$GITTY_VERSION" > "$work/$name/README.txt"
  make_tar "$work" "$name" "$out/$name.tar.gz"
  archives+=("$out/$name.tar.gz")
}

# ---- macOS --------------------------------------------------------------------------------

# Notarization credentials as notarytool arguments (into the array `notary`), or none.
notary=()
notary_setup() {
  if [ -n "${APPLE_API_KEY:-}" ] && [ -n "${APPLE_API_KEY_ID:-}" ] && [ -n "${APPLE_API_ISSUER_ID:-}" ]; then
    local key=$work/AuthKey.p8
    (
      umask 077
      case "$APPLE_API_KEY" in
        *"BEGIN PRIVATE KEY"*) printf '%s\n' "$APPLE_API_KEY" > "$key" ;;
        *) printf '%s' "$APPLE_API_KEY" | base64 --decode > "$key" ;;
      esac
    )
    notary=(--key "$key" --key-id "$APPLE_API_KEY_ID" --issuer "$APPLE_API_ISSUER_ID")
    echo "    notarizing with the App Store Connect API key $APPLE_API_KEY_ID"
  elif [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_ID_PASSWORD:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ]; then
    notary=(--apple-id "$APPLE_ID" --password "$APPLE_ID_PASSWORD" --team-id "$APPLE_TEAM_ID")
    echo "    notarizing with an Apple ID of team $APPLE_TEAM_ID"
  else
    echo "    not notarized: no APPLE_API_KEY / APPLE_API_KEY_ID / APPLE_API_ISSUER_ID nor"
    echo "    APPLE_ID / APPLE_ID_PASSWORD / APPLE_TEAM_ID set"
  fi
}

# `notarize FILE`: submits FILE (zip) and waits; fails with Apple's log unless it is accepted.
notarize() {
  local result=$work/notary.json status id
  xcrun notarytool submit "$1" "${notary[@]}" --wait --timeout 1h --output-format json > "$result" || true
  status=$(plutil -extract status raw -o - "$result" 2>/dev/null || echo "no answer")
  id=$(plutil -extract id raw -o - "$result" 2>/dev/null || true)
  echo "    notarization of $(basename "$1"): $status${id:+ (submission $id)}"
  if [ "$status" != Accepted ]; then
    cat "$result" >&2 || true
    [ -n "$id" ] && xcrun notarytool log "$id" "${notary[@]}" >&2 || true
    echo "notarization failed" >&2
    exit 1
  fi
}

# `sign_macos PATH IDENTIFIER`: Developer ID (hardened runtime, secure timestamp) or ad hoc.
sign_macos() {
  if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
    codesign --force --options runtime --timestamp --identifier "$2" \
      --sign "$MACOS_SIGN_IDENTITY" "$1"
  else
    codesign --force --identifier "$2" --sign - "$1"
  fi
  codesign --verify --strict --verbose=2 "$1"
}

package_macos() {
  local arch app bin=$work/bin
  mkdir -p "$bin"
  for app in gitti gitty; do
    need "${bindirs[0]}/$app"
    if [ ${#bindirs[@]} -ge 2 ]; then
      need "${bindirs[1]}/$app"
      lipo -create -output "$bin/$app" "${bindirs[0]}/$app" "${bindirs[1]}/$app"
    else
      cp "${bindirs[0]}/$app" "$bin/$app"
    fi
    chmod 755 "$bin/$app"
  done
  case "$(lipo -archs "$bin/gitti")" in
    "x86_64 arm64" | "arm64 x86_64") arch=universal ;;
    arm64) arch=arm64 ;;
    x86_64) arch=x86_64 ;;
    *) echo "unexpected architectures: $(lipo -archs "$bin/gitti")" >&2; exit 1 ;;
  esac
  [ "$(lipo -archs "$bin/gitty")" = "$(lipo -archs "$bin/gitti")" ] \
    || { echo "gitti and gitty are built for different architectures" >&2; exit 1; }

  step "signing: ${MACOS_SIGN_IDENTITY:+Developer ID $MACOS_SIGN_IDENTITY, hardened runtime}${MACOS_SIGN_IDENTITY:-ad hoc (no MACOS_SIGN_IDENTITY)}"
  if [ -n "${MACOS_SIGN_IDENTITY:-}" ]; then
    notary_setup
  elif [ -n "${APPLE_API_KEY_ID:-}${APPLE_ID:-}" ]; then
    echo "    notarization credentials are set, but notarizing needs a Developer ID signature: skipped"
  fi

  local name=gitti-$GITTI_VERSION-macos-$arch
  step "bundling gitti.app ($arch) into $name.zip"
  local app_dir=$work/$name
  make_app_bundle "$bin/gitti" "$app_dir/gitti.app" "$GITTI_VERSION"
  sign_macos "$app_dir/gitti.app" "$APP_ID"
  if [ ${#notary[@]} -gt 0 ]; then
    ditto -c -k --keepParent "$app_dir/gitti.app" "$work/gitti-notarize.zip"
    notarize "$work/gitti-notarize.zip"
    xcrun stapler staple "$app_dir/gitti.app"
    xcrun stapler validate "$app_dir/gitti.app"
    spctl --assess --type execute --verbose=2 "$app_dir/gitti.app"
  fi
  rm -f "$out/$name.zip"
  # ditto keeps the bundle's symlinks, permissions and extended attributes (signature).
  ditto -c -k --keepParent "$app_dir/gitti.app" "$out/$name.zip"
  archives+=("$out/$name.zip")

  name=gitty-$GITTY_VERSION-macos-$arch
  step "packaging $name.zip"
  mkdir -p "$work/$name"
  cp "$bin/gitty" "$work/$name/gitty"
  sign_macos "$work/$name/gitty" io.github.sneffets.gitty
  copy_licences gitty "$work/$name"
  readme gitty macos "$GITTY_VERSION" > "$work/$name/README.txt"
  rm -f "$out/$name.zip"
  ditto -c -k --keepParent "$work/$name" "$out/$name.zip"
  [ ${#notary[@]} -gt 0 ] && notarize "$out/$name.zip"
  archives+=("$out/$name.zip")
}

case "$platform" in
  windows) package_windows ;;
  linux) package_linux ;;
  macos)
    [ "$(uname -s)" = Darwin ] || { echo "macOS packages need macOS (codesign, lipo, ditto)" >&2; exit 1; }
    package_macos
    ;;
  *) usage ;;
esac

step "done"
for a in "${archives[@]}"; do
  printf '%s  %s\n' "$(du -h "$a" | cut -f1)" "$a"
done
