#!/usr/bin/env bash
# Builds an AppImage of the release binary. Run on Ubuntu 24.04 (the oldest
# system with libadwaita 1.5), after `cargo build --release`, with the build
# dependencies installed (see .github/workflows/release.yml).
#
# WebKitGTK is the hard part. The library starts its helper processes from a
# path baked into it (/usr/lib/<triplet>/webkitgtk-6.0), which doesn't exist
# inside an AppImage. So the helpers are bundled, and the library has "/usr"
# replaced, in place, by "././" (same length), which makes that path relative to
# the current directory; AppRun then starts the program from AppDir/usr. The
# sandbox helpers (bwrap, xdg-dbus-proxy) and GStreamer are bundled too.
set -euo pipefail
cd "$(dirname "$0")/../.."
root="$PWD"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
arch="$(uname -m)"
triplet="$arch-linux-gnu"
build="$root/build/appimage"
appdir="$build/AppDir"
libdir="$appdir/usr/lib/$triplet"

rm -rf "$build"
mkdir -p "$appdir/usr/bin" "$libdir" "$appdir/apprun-hooks" "$build/tools"
cd "$build"

# ---- tools ---------------------------------------------------------------------
fetch() { curl -fsSL --retry 3 -o "$2" "$1" && chmod +x "$2"; }
fetch "https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-$arch.AppImage" tools/linuxdeploy
fetch "https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gtk/master/linuxdeploy-plugin-gtk.sh" tools/linuxdeploy-plugin-gtk.sh
fetch "https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gstreamer/master/linuxdeploy-plugin-gstreamer.sh" tools/linuxdeploy-plugin-gstreamer.sh
export PATH="$build/tools:$PATH"
export APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=1

# ---- the program and its files ---------------------------------------------------
install -Dm755 "$root/target/release/search" "$appdir/usr/bin/search"
install -Dm644 "$root/packaging/app.searchlinux.Search.desktop" "$appdir/usr/share/applications/app.searchlinux.Search.desktop"
install -Dm644 "$root/packaging/app.searchlinux.Search.svg" "$appdir/usr/share/icons/hicolor/scalable/apps/app.searchlinux.Search.svg"
install -Dm644 "$root/packaging/app.searchlinux.Search.metainfo.xml" "$appdir/usr/share/metainfo/app.searchlinux.Search.metainfo.xml"

# ---- WebKit's helper processes, and the sandbox's -----------------------------------
webkit="/usr/lib/$triplet/webkitgtk-6.0"
mkdir -p "$libdir/webkitgtk-6.0"
cp -a "$webkit"/. "$libdir/webkitgtk-6.0/"
for helper in bwrap xdg-dbus-proxy; do
  cp -a "$(command -v $helper)" "$appdir/usr/bin/"
done
# TLS: without glib-networking https doesn't work.
mkdir -p "$appdir/usr/lib/gio/modules"
cp -a "/usr/lib/$triplet/gio/modules/." "$appdir/usr/lib/gio/modules/" 2>/dev/null || true

# ---- libraries ----------------------------------------------------------------------
export DEPLOY_GTK_VERSION=4
export DEPLOY_GSTREAMER_VERSION=1.0 2>/dev/null || true
args=(--appdir "$appdir"
  --executable "$appdir/usr/bin/search"
  --desktop-file "$appdir/usr/share/applications/app.searchlinux.Search.desktop"
  --icon-file "$appdir/usr/share/icons/hicolor/scalable/apps/app.searchlinux.Search.svg"
  --plugin gtk --plugin gstreamer)
for bin in "$libdir"/webkitgtk-6.0/WebKit*Process "$appdir/usr/bin/bwrap" "$appdir/usr/bin/xdg-dbus-proxy"; do
  [ -e "$bin" ] && args+=(--executable "$bin")
done
for lib in "$libdir"/webkitgtk-6.0/injected-bundle/*.so "$appdir"/usr/lib/gio/modules/*.so; do
  [ -e "$lib" ] && args+=(--library "$lib")
done
linuxdeploy "${args[@]}"

# ---- the path inside libwebkitgtk -------------------------------------------------------
patched=0
for lib in "$appdir"/usr/lib/libwebkitgtk-6.0.so* "$libdir"/libwebkitgtk-6.0.so*; do
  [ -f "$lib" ] && [ ! -L "$lib" ] || continue
  sed -i -e 's|/usr|././|g' "$lib"
  patched=$((patched + 1))
done
[ "$patched" -ge 1 ] || { echo "libwebkitgtk-6.0 not found in the AppDir" >&2; exit 1; }

# ---- start-up -------------------------------------------------------------------------
cat > "$appdir/apprun-hooks/search-webkit.sh" <<'HOOK'
#!/bin/sh
# WebKit's helpers are found relative to the current directory (see build.sh).
export GIO_EXTRA_MODULES="$APPDIR/usr/lib/gio/modules${GIO_EXTRA_MODULES:+:$GIO_EXTRA_MODULES}"
export PATH="$APPDIR/usr/bin:$PATH"
cd "$APPDIR/usr"
HOOK
chmod +x "$appdir/apprun-hooks/search-webkit.sh"

# ---- the image ----------------------------------------------------------------------------
export LINUXDEPLOY_OUTPUT_VERSION="$version"
export LINUXDEPLOY_OUTPUT_APP_NAME="Search"
linuxdeploy --appdir "$appdir" --output appimage
mkdir -p "$root/dist"
mv Search-*.AppImage "$root/dist/Search-$version-$arch.AppImage"
echo "Built dist/Search-$version-$arch.AppImage"
