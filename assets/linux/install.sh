#!/bin/sh
# Installs gitti from this unpacked release archive: bin/gitti into PREFIX/bin, the desktop
# entry, icons and licences (share/) into PREFIX/share. PREFIX defaults to ~/.local (the
# current user; ~/.local/bin has to be on PATH).
#   ./install.sh [PREFIX]              e.g. sudo ./install.sh /usr/local
#   ./install.sh --uninstall [PREFIX]  removes exactly these files again
# Settings and the git command log (~/.config/gitti) are not touched.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
uninstall=0
if [ "${1:-}" = --uninstall ]; then
  uninstall=1
  shift
fi
case "${1:-}" in
  -*) sed -n '2,7p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
esac
prefix=${1:-$HOME/.local}

cd "$here"
find bin share -type f | sort | while IFS= read -r f; do
  if [ "$uninstall" = 1 ]; then
    rm -f "$prefix/$f"
  else
    mkdir -p "$prefix/$(dirname "$f")"
    cp "$f" "$prefix/$f"
    case "$f" in
      bin/*) chmod 755 "$prefix/$f" ;;
      *) chmod 644 "$prefix/$f" ;;
    esac
  fi
done
[ "$uninstall" = 1 ] && rmdir "$prefix/share/doc/gitti" 2>/dev/null || true

if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q -t "$prefix/share/icons/hicolor" 2>/dev/null || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database -q "$prefix/share/applications" 2>/dev/null || true
fi

if [ "$uninstall" = 1 ]; then
  echo "removed gitti from $prefix"
else
  echo "installed gitti into $prefix/bin, desktop entry and icons into $prefix/share"
  case ":$PATH:" in
    *":$prefix/bin:"*) ;;
    *) echo "note: $prefix/bin is not on PATH; add it so the desktop entry (Exec=gitti) finds gitti" ;;
  esac
fi
