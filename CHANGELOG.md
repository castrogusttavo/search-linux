# Changelog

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
