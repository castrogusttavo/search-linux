// Translating a page: collects its text, and later puts the translation in the
// text's place (as text, never as markup), keeping what was there so it can be
// put back. Runs in its own world.
(() => {
  // A set, not a string: `'SCRIPT'.includes('P')` would skip every paragraph.
  const SKIP = new Set(['SCRIPT', 'STYLE', 'NOSCRIPT', 'TEXTAREA', 'CODE', 'PRE', 'SVG', 'IFRAME', 'OBJECT']);
  const nodes = [];
  const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT, {
    acceptNode(n) {
      if (!n.nodeValue || !n.nodeValue.trim() || n.nodeValue.trim().length < 2) return NodeFilter.FILTER_REJECT;
      for (let p = n.parentElement; p; p = p.parentElement) {
        if (SKIP.has(p.tagName.toUpperCase()) || p.isContentEditable) return NodeFilter.FILTER_REJECT;
      }
      return n.parentElement && n.parentElement.getClientRects().length ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
    },
  });
  let total = 0;
  while (walker.nextNode() && nodes.length < 2500 && total < 80000) {
    nodes.push(walker.currentNode);
    total += walker.currentNode.nodeValue.length;
  }
  window.__searchNodes = nodes;
  window.__searchApply = (list) => {
    nodes.forEach((n, i) => {
      if (typeof list[i] !== 'string') return;
      if (n.__searchOriginal === undefined) n.__searchOriginal = n.nodeValue;
      const lead = n.nodeValue.match(/^\s*/)[0], trail = n.nodeValue.match(/\s*$/)[0];
      n.nodeValue = lead + list[i] + trail;
    });
  };
  window.__searchRestore = () => {
    (window.__searchNodes || []).forEach((n) => { if (n.__searchOriginal !== undefined) { n.nodeValue = n.__searchOriginal; } });
  };
  return JSON.stringify(nodes.map((n) => n.nodeValue.trim()));
})()
