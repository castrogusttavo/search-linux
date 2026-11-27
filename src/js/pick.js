// Pick something on the page to hide: it is outlined under the pointer, a
// click sends back a selector for it, Escape puts the picker away. Runs in
// its own world, so the page can neither see it nor answer for it.
(() => {
  if (window.__searchPick) { window.__searchPick(); return; }
  const HL = '__sp_hl';
  const style = document.createElement('style');
  style.textContent = `.${HL}{outline:2px solid #3b82f6!important;outline-offset:-2px!important;` +
    `background:rgba(59,130,246,.12)!important;cursor:crosshair!important}`;
  document.documentElement.appendChild(style);
  let current = null;

  const selectorFor = (el) => {
    const parts = [];
    for (let n = el; n && n.nodeType === 1 && n !== document.documentElement && parts.length < 6; n = n.parentElement) {
      let part = n.localName;
      if (n.id && document.querySelectorAll('#' + CSS.escape(n.id)).length === 1) {
        parts.unshift('#' + CSS.escape(n.id));
        break;
      }
      const classes = [...n.classList]
        .filter((c) => c !== HL && /^[A-Za-z_][\w-]*$/.test(c))
        .slice(0, 2);
      if (classes.length) part += '.' + classes.map((c) => CSS.escape(c)).join('.');
      const same = n.parentElement ? [...n.parentElement.children].filter((c) => c.localName === n.localName) : [];
      if (same.length > 1) part += ':nth-of-type(' + (same.indexOf(n) + 1) + ')';
      parts.unshift(part);
      if (document.querySelectorAll(parts.join(' > ')).length === 1) break;
    }
    return parts.join(' > ');
  };

  const over = (e) => {
    if (current) current.classList.remove(HL);
    current = e.target;
    current.classList.add(HL);
  };
  const stop = (e) => { e.preventDefault(); e.stopPropagation(); e.stopImmediatePropagation(); };
  const click = (e) => {
    stop(e);
    const target = e.target;
    done();
    window.webkit.messageHandlers.curtain.postMessage(selectorFor(target));
  };
  const key = (e) => { if (e.key === 'Escape') { stop(e); done(); } };

  function done() {
    if (current) current.classList.remove(HL);
    document.removeEventListener('mouseover', over, true);
    document.removeEventListener('click', click, true);
    document.removeEventListener('mousedown', stop, true);
    document.removeEventListener('keydown', key, true);
    style.remove();
    delete window.__searchPick;
  }

  document.addEventListener('mouseover', over, true);
  document.addEventListener('click', click, true);
  document.addEventListener('mousedown', stop, true);
  document.addEventListener('keydown', key, true);
  window.__searchPick = done;
})();
