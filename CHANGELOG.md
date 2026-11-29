# Changelog

## 0.0.9

Several windows, dark pages, swipe to go back, and less CPU.

**Added**
- **Several windows at once:** `Ctrl+N`, or launching Search again (a launcher, `SUPER+B`),
  opens a new window with a blank tab instead of only raising the existing one. Links from
  other programs open as a tab in the window in use. History, bookmarks and site
  permissions are shared by all windows. The app quits when the last window closes.
  Limit: only the oldest open window's tabs are saved as the session, so on the next start
  one window comes back, not all of them.
- **Swipe to go back and forward:** a horizontal two-finger swipe over a page goes back or
  forward (Settings → Browsing turns it off). The back and forward buttons of a mouse work too.
- **Force dark on pages:** Settings → Appearance. Pages with no dark style of their own are
  shown dark (inverted, with pictures and video left alone); a page that is already dark is
  left as it is, and a site can be exempted from its menu.
- **Hot tabs sleep sooner:** a tab out of sight whose page keeps burning CPU (a worker, a
  WebGL loop) is put to sleep long before the usual half hour. Tabs playing media, kept
  awake, or in view are never touched.
- `scripts/measure.py`: sums real memory and CPU per process, helpers included, for
  before/after comparisons.

**Better**
- A page loading in a dark window no longer flashes light: the page background follows the
  theme, and changes with it.
- The memory a busy page may hold now follows the computer's RAM (a quarter of it, between
  768 MB and 4 GB per page) instead of a fixed 768 MB, which made heavy pages such as design
  tools stall while the browser trimmed them in a loop.

## 0.0.8

Search now tells you when there is a newer version, and can install it.

**Added**
- **Updates inside the app:** a few seconds after start, and every few hours, Search
  looks for a newer release. When there is one, a note appears with **Update**; it
  downloads, checks the signature, replaces itself and offers **Restart** (your tabs
  come back). Nothing is installed without a click.
- Every file the app installs by itself is signed (minisign). The public key is built
  into the program, and the signature names the version and the file, so an old or
  forged file is refused.
- AppImage and the user install (`~/.local/bin/search`) update themselves. A system
  package (.deb, .rpm, Arch) is never touched: the note gives the command to run.
- Settings → About: **Check now**, and a switch to turn the automatic check off.

## 0.0.7

A sidebar that moves like a browser's, and packages for the Linux you use.

**Added**
- **Packages on every release:** `.deb` (Ubuntu 24.04+, Debian 13), `.rpm`
  (Fedora), an Arch package, an AppImage and a tarball, for x86_64 and, for the
  first four, aarch64, with `SHA256SUMS`. Built and started once by CI before
  they are attached.
- AppStream metadata, so software centers can describe it.

**Better**
- The column folds away and comes back with a smooth slide (the page makes room
  as it goes), the floating column fades in and out, and hovers ease instead of
  snapping.
- The window's three lights are round with their colour, with their symbols
  showing when the pointer is over them.
- A pair in the column is a segmented line: the page with the keyboard is a card.
- A press on a tab switches to it at once, and the page has the keyboard, as in
  Zen and Helium. Dragging a tab onto the page still splits: when a drag begins,
  the page that was in front comes back to it (that's where the tab is dropped),
  and a drag that doesn't make a pair leaves the pressed tab in front.

**Fixed**
- **Sign-ins were lost every time the browser closed.** WebKit keeps cookies
  only while the program runs unless told where to put them, and nothing did.
  Pages now load in a session of their own, its cookies in a database in the
  data folder, so signing in to a site lasts. Sign-ins that would have ended
  when the browser closed (cookies with no end date) are kept for two weeks, as
  the tabs that come back are expected to be signed in; Settings › Privacy turns
  that off. Private tabs keep nothing, as before.
- The three window lights stay in the column (or the top bar) and go away with
  it: with the column folded they no longer sit over the page.
- The close button of a tab in a pair couldn't be clicked.
- The column's tint of colour for a space didn't show on GTK before 4.16 (Ubuntu
  24.04's); it is mixed in the program now.
- Arch: the package failed to link (makepkg's LTO against the SQLite built in).

## 0.0.6

Split view you can drag, and a column that comes out when you reach for it.

**Added**
- **Drag a tab onto the page** to put it beside the page in front: two halves
  light up, and the tab goes on the one you drop it on. Which page is on the
  left is kept, and comes back at launch.
- **A pair is one line in the column** (or one pill in the strip): its two tabs
  side by side, the one with the keyboard marked, each with its own close button
  and its own right-click menu. Choosing either half chooses that page.
- **The folded column comes out over the page** when the pointer reaches the
  left edge, as in Zen and Helium: nothing is resized, it floats with a shadow,
  and goes back a moment after the pointer leaves (not while a menu is open or a
  tab is being dragged). The window's three lights wait in the page's corner
  meanwhile. The fold is remembered.

**Fixed**
- Panels, questions and notes opened from Settings (passwords, site permissions,
  the master password, clearing history…) appeared in the main window, behind
  Settings. Each window now has its own place for them, and the one in use is
  used, so they appear over it.
- The installed launcher entry now names the program's full path and has an
  icon, so launchers with a minimal PATH (wofi under Hyprland) list it.

## 0.0.5

Everything the original had that a Linux browser can have, and a welcome.

**Added**
- **Tabs across the top** (`Ctrl+Shift+S` flips between that and down the left):
  the same tabs as pills in a strip, with the pins, spaces and Settings beside
  them. Both layouts share one body per tab, so nothing is built twice.
- **Themes**: a wall behind the blank tab, drawn once as its background (so it
  costs nothing while you browse): a colour, a gradient, or a picture of your
  own, each with a light and a dark.
- **Settings** in the original's own shape: a rail of sections (What's New,
  General, Appearance, Themes, Tabs, Browsing, Spaces & Pins, Passwords, Privacy,
  Keyboard, About) and rows with their controls, replacing the stock preferences
  window. Choose the search engine; see and undo what was paused or kept awake;
  clear history.
- **Bring things over** from Chrome, Chromium, Brave, Edge, Vivaldi, Opera,
  Helium and Firefox: bookmarks and history, read once when you ask, from a copy
  of the other browser's files, merged without duplicates. Passwords are not
  brought: those browsers lock them with the desktop's keyring.
- **Page outline** (`Ctrl+Shift+O`): the page's headings, to jump to one.
- **Page translation** (`Ctrl+Shift+Y`): through a LibreTranslate-compatible
  server **you** set in Settings › Browsing. Until one is set nothing is sent;
  the first time for a server you are told what goes where; only the page's text
  is sent. The same keys put the original back.
- **A welcome** on the first run: what this is, bringing your things over, which
  way to hold the tabs, and whether links from other programs open here. And
  after an update, a note of what changed.

**Fixed**
- A page-translation script skipped every paragraph (it matched `P` inside the
  word `SCRIPT`); found by a test and fixed before release.

**Not in this one** (and not coming): Chrome extensions (WebKitGTK has no
equivalent of what the Mac version uses), iCloud sync and Handoff. The original's
murals and stickers are its authors' artwork and are not copied; a colour,
gradient or your own picture stand in.

## 0.0.4

Passwords, and what a browser needs to be the one you open links in.

**Added**
- **Passwords**, in a vault of their own: one encrypted file (`vault.bin`),
  opened with a master password you choose. Argon2id stretches the password
  (64 MiB, three passes) into the key; XChaCha20-Poly1305 seals the sign-ins
  with a fresh nonce at every save, and the file's header is authenticated, so
  changing a cost parameter to make guessing cheaper fails like a wrong password.
  A form sent with a password in it offers to save it. When the vault is open
  and a site has exactly one account saved, its login is filled by itself (with
  several, they are offered when a password field is used and never guessed
  between; anything already typed is left alone; Settings can turn this off).
  `Ctrl+Alt+L` lists them (Enter copies, and the clipboard is cleared after 30
  seconds; Delete removes). Only secure pages (and this machine's own) are
  offered or saved from, and a sign-in is only ever offered to the exact host it
  was saved for. The vault locks itself after 15 minutes. Settings can lock it
  and change the master password. See `src/vault.rs` for what this does and does
  not protect against.
- Site permissions: a page asking for the camera, microphone, screen, location
  or notifications asks you once per site; Settings lists them to flip or forget.
  Notifications you allow are shown by the desktop.
- Open as the default browser: links and files from other programs, and
  `search URL`, open a tab in the running window.
- Zoom (`Ctrl+=`, `Ctrl+-`, `Ctrl+0`), print (`Ctrl+P`), and a page's video
  full screen takes the whole window.
- In a tab's menu: don't block ads on this site (for the sites the blocker
  breaks), and keep this site awake (its tabs never sleep).

**Fixed**
- Switching the ad blocker off in Settings also removed the password vault's
  page script; it now removes only its own.
- A second `search` no longer opens a second window.

**Not yet**: tabs across the top, themes and walls for the blank tab, the
original's own Settings window, importing from other browsers, page translation
and outline, Chrome extensions (WebKitGTK has no equivalent), sync.

## 0.0.3

Rooms to keep things in, and two pages at once.

**Added**
- Spaces: groups of tabs, each with a wash of colour behind the column. Dots at
  the foot of the column switch between them (`Alt+1`–`9`); right-click a dot to
  rename or delete; `+` or `Ctrl+Alt+S` makes a new one. They come back at launch.
- Split view: two tabs side by side (`Ctrl+Alt+N`, or Split view in a tab's
  menu); `Ctrl+Alt+←/→` moves between the pages. Pairs come back at launch,
  and closing one page gives the other the whole area.
- A menu on each tab (right-click): pin, split, duplicate, copy address, close
  others, close. Drag a tab to move it.
- YouTube's ads are taken out of the player's own data before it reads it,
  and an ad that plays anyway is muted and sped up. Ported from the original.

**Fixed**
- A tab that only existed to start a download closes when the download is done
  (and the download is no longer cut short by it).
- Tab-jump keys are `Ctrl+1`–`9`; `Alt+1`–`9` are for spaces.

**Not yet**: passwords and passkeys (this machine, like many on Hyprland, has
no Secret Service running; the storage choice is still to be made), themes and
walls, tabs across the top, the original's own Settings window, Chrome
extensions, sync.

## 0.0.2

The browser is now one you can live in: it remembers, it blocks, and it lets
unused tabs go.

**Added**
- Ad and tracker blocker, with the original's rule list, enforced inside
  WebKit's networking before a request is made.
- Last session's tabs come back, as rows only: none costs a process until it
  is clicked. Reopen a closed tab, duplicate a tab, copy the address, paste and go.
- Pages that open a new window (`target=_blank`, `window.open`) get a tab.
- History, with places finished under the field as you type, and a history panel.
- Open tabs by name (`Ctrl+K`), bookmarks (`Ctrl+Shift+B`, panel `Ctrl+Alt+B`),
  downloads (`Ctrl+Shift+J`), find in page (`Ctrl+F`).
- Hide something on a site for good (`Ctrl+Shift+H`), and see or restore what
  is hidden (`Ctrl+Shift+U`).
- Reading mode (`Ctrl+Shift+R`).
- Pinned tabs, as tiles at the top (`Ctrl+Shift+P`).
- Private tabs (`Ctrl+Shift+N`): their own cookie jar, no history, nothing kept.
- Settings (`Ctrl+,`): look (light, dark, system), how soon tabs sleep, ad blocker.

**Lighter**
- Tabs left alone sleep like the original's (half an hour; five minutes when
  memory is short; at once when it is critical) and come back where they were.
  Measured with five tabs: 1676 MB to 684 MB.
- WebKit told how much a page's process may hold; no page cache; no autoplay.
- Release builds are LTO, `panic = "abort"`, stripped.

**Fixed**
- The memory-pressure limits were set in an order WebKit rejects, so they
  were ignored.

**Not yet** (planned): passwords and passkeys, spaces, split view, themes and
walls, YouTube's own ad removal, Chrome extensions, sync.

## 0.0.1

Window, tabs down the left, the one field, lazy web views, the original's look.
