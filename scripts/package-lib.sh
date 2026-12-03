# Sourced by bundle-macos.sh and package-release.sh (from the repository root): what a gitti /
# gitty package holds, so a local bundle and a release archive come out the same.

APP_ID=io.github.sneffets.gitti

# Licence files shipped with the binaries: our own and every third-party component's
# (`cargo xtask licenses` keeps that list current). gitty has no icon font, so no LUCIDE.txt.
licence_files() {
  case "$1" in
    gitti) echo COPYING LICENSE-MIT LICENSE-APACHE licenses/THIRD-PARTY-LICENSES.txt licenses/LUCIDE.txt ;;
    gitty) echo COPYING LICENSE-MIT LICENSE-APACHE licenses/THIRD-PARTY-LICENSES.txt ;;
    *) echo "licence_files: unknown app '$1'" >&2; return 2 ;;
  esac
}

# `copy_licences APP DIR`: the licence files of APP into DIR.
copy_licences() {
  mkdir -p "$2"
  # shellcheck disable=SC2046 # word splitting of the file list is intended
  cp $(licence_files "$1") "$2/"
}

# `crate_version CRATE`: the version in crates/CRATE/Cargo.toml (each crate has its own,
# shown in About / --version). Read from the file, so no cargo is needed.
crate_version() {
  local v
  v=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' "crates/$1/Cargo.toml" | head -n 1)
  [ -n "$v" ] || { echo "no version in crates/$1/Cargo.toml" >&2; return 1; }
  echo "$v"
}

# `make_app_bundle BINARY APP VERSION`: wraps the gitti binary into the macOS bundle APP
# (gitti.app: icon, bundle id, licences). Not signed yet.
make_app_bundle() {
  local bin=$1 app=$2 version=$3
  rm -rf "$app"
  mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
  cp "$bin" "$app/Contents/MacOS/gitti"
  chmod 755 "$app/Contents/MacOS/gitti"
  cp assets/icon/gitti.icns "$app/Contents/Resources/gitti.icns"
  copy_licences gitti "$app/Contents/Resources/licenses"
  cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>gitti</string>
  <key>CFBundleDisplayName</key><string>gitti</string>
  <key>CFBundleIdentifier</key><string>$APP_ID</string>
  <key>CFBundleExecutable</key><string>gitti</string>
  <key>CFBundleIconFile</key><string>gitti</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <!-- Folders and files dropped onto the Dock icon / "Open With" open their repository;
       rank None: gitti is never made the default app for anything. -->
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key><string>Folder or file in a repository</string>
      <key>CFBundleTypeRole</key><string>Viewer</string>
      <key>LSHandlerRank</key><string>None</string>
      <key>LSItemContentTypes</key>
      <array><string>public.folder</string><string>public.item</string></array>
    </dict>
  </array>
</dict>
</plist>
PLIST
}
