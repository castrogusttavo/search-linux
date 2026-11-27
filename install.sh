#!/usr/bin/env bash
# Builds the release binary and installs it for the current user.
set -euo pipefail
cd "$(dirname "$0")"
prefix="${PREFIX:-$HOME/.local}"
bin="$prefix/bin/search"
apps="$prefix/share/applications"
icons="$prefix/share/icons/hicolor"

cargo build --release
install -Dm755 target/release/search "$bin"

# A launcher reads Exec= with the PATH of the session that started it, which
# often lacks ~/.local/bin (a Hyprland session, for one): such a launcher hides
# an entry whose program it can't find. So the entry names the full path.
mkdir -p "$apps"
sed "s|^Exec=search|Exec=$bin|" packaging/app.searchlinux.Search.desktop > "$apps/app.searchlinux.Search.desktop"
chmod 644 "$apps/app.searchlinux.Search.desktop"

install -Dm644 packaging/app.searchlinux.Search.svg "$icons/scalable/apps/app.searchlinux.Search.svg"
gtk4-update-icon-cache -f -t "$icons" 2>/dev/null || gtk-update-icon-cache -f -t "$icons" 2>/dev/null || true
update-desktop-database "$apps" 2>/dev/null || true
echo "Installed to $bin"
