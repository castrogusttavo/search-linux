# Search for Linux

A small, fast, quiet web browser, after [Search](https://github.com/driceroland/Search)
for the Mac. Tabs down the left and the page; one field; nothing in the way.
Written in Rust on GTK 4, libadwaita and WebKitGTK.

Not affiliated with Office Commun. The design, the block list and the behaviours
are modelled on their MIT-licensed work (see `LICENSE`).

This is a port of the idea and the look, not of the code: the original is
SwiftUI on WKWebView, which has no Linux equivalent. See `CHANGELOG.md` for
what is done and what is not.

## Build

Needs GTK 4.12+, libadwaita 1.4+, WebKitGTK 6.0 (2.42+) and a Rust toolchain and a C compiler (SQLite is built in, for importing).

```sh
# Arch
sudo pacman -S gtk4 libadwaita webkitgtk-6.0
# Debian/Ubuntu 24.04
sudo apt install libgtk-4-dev libadwaita-1-dev libwebkitgtk-6.0-dev

cargo run                 # development
./install.sh              # release build, installed under ~/.local
```

## Packages

Each release has `.deb` (Ubuntu 24.04+, Debian 13), `.rpm` (Fedora), an Arch
package, a tarball and an AppImage, with `SHA256SUMS`. The `.deb`, `.rpm`, Arch
and tarball keep WebKit's process sandbox; the **AppImage runs without it**
(WebKit's sandbox can't see an AppImage's files), so prefer the others where you
can. Building is `./install.sh`.

## Keyboard

`Ctrl` is the original's `⌘`, and `Alt` its `⌥`.

| | |
|---|---|
| `Ctrl+L` address · `Ctrl+K` switch tab · `Ctrl+T` new · `Ctrl+W` close · `Ctrl+Shift+T` reopen | `Ctrl+[` `Ctrl+]` or `Alt+←` `Alt+→` back, forward |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` next, previous tab · `Ctrl+1`–`9` jump | `Ctrl+S` fold the column · `F11` full screen |
| `Alt+1`–`9` go to a space · `Ctrl+Alt+S` new space | `Ctrl+Alt+N` split view · `Ctrl+Alt+←` `→` other page |
| `Ctrl+Shift+B` bookmark · `Ctrl+Alt+B` bookmarks | `Ctrl+Y` history · `Ctrl+Shift+J` downloads |
| `Ctrl+Shift+R` reading mode · `Ctrl+F` find | `Ctrl+Shift+H` hide something · `Ctrl+Shift+U` what is hidden |
| `Ctrl+D` duplicate · `Ctrl+Shift+C` copy address · `Ctrl+Shift+V` paste and go | `Ctrl+Shift+P` pin · `Ctrl+Shift+N` private tab · `Ctrl+,` settings |
| `Ctrl+Alt+L` passwords · `Ctrl+P` print | `Ctrl+=` `Ctrl+-` `Ctrl+0` zoom |
| `Ctrl+Shift+S` tabs down the left or across the top | `Ctrl+Shift+O` outline · `Ctrl+Shift+Y` translate |
| `Ctrl+S` fold the tabs; reach the left edge to bring them out | Drag a tab onto the page to split |
| `F5` / `Ctrl+R` reload · `Ctrl+Alt+R` reload from origin | `Esc` puts away whatever is open |

## Where things are

Small JSON files in `~/.local/share/search/` (tabs, history, bookmarks, hidden
things, settings, site permissions): readable by you, nowhere else. There is no
server and no telemetry. Passwords are in `vault.bin` in the same folder,
encrypted with your master password (Argon2id, XChaCha20-Poly1305) and readable
only by your user; the master password is never stored, so it can't be recovered.

Set it as your default browser from your desktop's settings; the `.desktop` file
in `packaging/` declares the web schemes.

## Testing without a screen

`SEARCH_DATA=dir` keeps all data elsewhere. The dev hooks `SEARCH_URLS`,
`SEARCH_DO`, `SEARCH_SHOT` and `SEARCH_LOOK` open pages, run steps, render the
window to a PNG and pick a look, so it can run headless:

```sh
WLR_BACKENDS=headless WLR_RENDERER=pixman SEARCH_DATA=/tmp/s \
  SEARCH_URLS=example.com SEARCH_SHOT=/tmp/s.png cage -- target/debug/search
```
