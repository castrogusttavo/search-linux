# Changelog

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
