#!/usr/bin/env bash
# Installs the files of this archive for the current user (or under PREFIX).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
prefix="${PREFIX:-$HOME/.local}"
bin="$prefix/bin/search"

install -Dm755 "$here/bin/search" "$bin"
mkdir -p "$prefix/share/applications"
# A launcher reads Exec= with its own PATH, which often lacks ~/.local/bin: full path.
sed "s|^Exec=search|Exec=$bin|" "$here/share/applications/app.searchlinux.Search.desktop" \
  > "$prefix/share/applications/app.searchlinux.Search.desktop"
install -Dm644 "$here/share/icons/hicolor/scalable/apps/app.searchlinux.Search.svg" \
  "$prefix/share/icons/hicolor/scalable/apps/app.searchlinux.Search.svg"
install -Dm644 "$here/share/metainfo/app.searchlinux.Search.metainfo.xml" \
  "$prefix/share/metainfo/app.searchlinux.Search.metainfo.xml"
gtk4-update-icon-cache -f -t "$prefix/share/icons/hicolor" 2>/dev/null || true
update-desktop-database "$prefix/share/applications" 2>/dev/null || true
echo "Installed to $bin"
echo "Needs GTK 4.12+, libadwaita 1.5+ and WebKitGTK 6.0 on this system."
