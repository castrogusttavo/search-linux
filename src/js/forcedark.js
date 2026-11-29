// Shows a light page dark, by inverting it (src/browser/dark.rs adds the style that
// does it, for pages that carry `data-search-dark`). A page that is already dark is
// left alone. Runs in its own world; the DOM and styles are shared with the page.
(() => {
  window.__searchDarkOff = false;
  if (window.__searchDarkRan) { window.__searchDarkDecide && window.__searchDarkDecide(); return; }
  window.__searchDarkRan = true;
  const root = document.documentElement;
  if (!root || !/^(https?|file):$/.test(location.protocol)) return;

  // "rgb(r, g, b)" or "rgba(r, g, b, a)" (or the newer "rgb(r g b / a)"): [r, g, b, a].
  const parse = (c) => {
    const m = String(c).match(/-?[\d.]+%?/g);
    if (!m || m.length < 3) return null;
    const n = m.slice(0, 4).map((x) => parseFloat(x));
    return [n[0], n[1], n[2], m.length > 3 ? n[3] : 1];
  };
  // Perceived brightness, 0 (black) to 1 (white).
  const lum = (r, g, b) => (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;

  const decide = () => {
    if (window.__searchDarkOff) return;
    // Read the page's own colours, not those of the style being added.
    root.removeAttribute('data-search-dark');
    let dark = false;
    try {
      const scheme = getComputedStyle(root).colorScheme || '';
      const asked = /(^|\s)dark(\s|$)/.test(scheme) && !/(^|\s)light(\s|$)/.test(scheme);
      let bg = null;
      for (const el of [document.body, root]) {
        if (!el) continue;
        const c = parse(getComputedStyle(el).backgroundColor);
        if (c && c[3] > 0.1) { bg = c; break; }
      }
      // No background at all is the browser's canvas: white, unless it declared dark only.
      if (bg) dark = lum(bg[0], bg[1], bg[2]) < 0.45;
      else dark = asked;
    } catch (e) { dark = false; }
    if (!dark) root.setAttribute('data-search-dark', '');
  };
  window.__searchDarkDecide = decide;

  // Optimistic until the page's colours are known, so a light page never flashes light.
  root.setAttribute('data-search-dark', '');
  const settle = () => { decide(); };
  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', settle, { once: true });
  } else {
    settle();
  }
  window.addEventListener('load', settle, { once: true });
})();
