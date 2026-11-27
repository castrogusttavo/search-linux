// The page's headings, as JSON, for the outline panel. Run in its own world.
(() => {
  const shown = (el) => el.getClientRects().length > 0;
  return JSON.stringify(
    [...document.querySelectorAll('h1,h2,h3,h4,h5,h6')]
      .filter(shown)
      .slice(0, 400)
      // `i` is its place among the visible headings, which is how it is found again.
      .map((h, i) => ({ i, l: Number(h.tagName[1]), t: (h.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 140) }))
      .filter((h) => h.t)
  );
})()
