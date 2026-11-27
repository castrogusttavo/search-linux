#!/usr/bin/env bash
# Builds the release binary and installs it for the current user.
set -euo pipefail
cd "$(dirname "$0")"
prefix="${PREFIX:-$HOME/.local}"

cargo build --release
install -Dm755 target/release/search "$prefix/bin/search"
install -Dm644 packaging/app.searchlinux.Search.desktop "$prefix/share/applications/app.searchlinux.Search.desktop"
update-desktop-database "$prefix/share/applications" 2>/dev/null || true
echo "Installed to $prefix/bin/search"
