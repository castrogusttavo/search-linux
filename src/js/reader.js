// Reading mode: the article, and nothing else, over the page. Run again to
// put the page back. Nothing is sent anywhere and the page is not changed
// underneath: the reader is one element laid over it.
(() => {
  const ID = '__search_reader';
  const existing = document.getElementById(ID);
  if (existing) { existing.remove(); document.documentElement.style.overflow = ''; return; }

  const BAD = 'script,style,noscript,iframe,form,nav,aside,footer,header,button,input,select,textarea,svg,canvas,video,audio,dialog,[role=navigation],[role=banner],[role=complementary],[aria-hidden=true]';
  const text = (el) => (el.textContent || '').replace(/\s+/g, ' ').trim();

  // The container that holds the most running text: paragraphs score for
  // themselves and, a little less, for the elements around them.
  const pick = () => {
    for (const sel of ['article', '[role=main] article', 'main article']) {
      const el = document.querySelector(sel);
      if (el && text(el).length > 400) return el;
    }
    const scores = new Map();
    for (const p of document.querySelectorAll('p')) {
      const len = text(p).length;
      if (len < 60) continue;
      for (const [el, w] of [[p.parentElement, 1], [p.parentElement && p.parentElement.parentElement, 0.5]]) {
        if (el) scores.set(el, (scores.get(el) || 0) + len * w);
      }
    }
    let best = null, top = 0;
    for (const [el, s] of scores) if (s > top) { best = el; top = s; }
    return best || document.querySelector('main') || document.body;
  };

  const source = pick();
  const clone = source.cloneNode(true);
  clone.querySelectorAll(BAD).forEach((n) => n.remove());
  clone.querySelectorAll('*').forEach((n) => {
    for (const a of [...n.attributes]) {
      const keep = (n.localName === 'a' && a.name === 'href') || (n.localName === 'img' && (a.name === 'src' || a.name === 'alt'));
      if (!keep) n.removeAttribute(a.name);
    }
    if (n.localName === 'a') { const h = n.getAttribute('href') || ''; if (/^\s*javascript:/i.test(h)) n.removeAttribute('href'); }
  });

  const h1 = document.querySelector('h1');
  const title = (h1 && text(h1)) || document.title;
  const first = clone.querySelector('h1');
  if (first && text(first) === title) first.remove();

  const host = document.createElement('div');
  host.id = ID;
  Object.assign(host.style, { position: 'fixed', inset: '0', zIndex: '2147483647', overflow: 'auto' });
  const root = host.attachShadow({ mode: 'closed' });
  const dark = matchMedia('(prefers-color-scheme: dark)').matches;
  root.innerHTML = `<style>
    :host{all:initial}
    .page{min-height:100%;background:${dark ? '#1c1c1c' : '#fff'};color:${dark ? '#ececec' : '#171717'}}
    .sheet{max-width:680px;margin:0 auto;padding:64px 24px 120px;font:20px/1.65 Georgia,'Iowan Old Style',serif}
    .sheet article{margin:0;padding:0}
    h1{font:600 34px/1.2 -apple-system,'Inter',system-ui,sans-serif;margin:0 0 32px}
    h2,h3,h4{font-family:-apple-system,'Inter',system-ui,sans-serif;line-height:1.3;margin:1.8em 0 .6em}
    img{max-width:100%;height:auto;border-radius:6px;margin:1em 0}
    a{color:inherit;text-decoration:underline;text-decoration-color:${dark ? '#666' : '#bbb'}}
    pre,code{font:15px/1.5 ui-monospace,Menlo,monospace;background:${dark ? '#262626' : '#f4f4f4'};border-radius:4px}
    code{padding:.1em .3em} pre{padding:14px;overflow:auto}
    blockquote{margin:1.2em 0;padding-left:1em;border-left:3px solid ${dark ? '#444' : '#ddd'};color:${dark ? '#b5b5b5' : '#555'}}
  </style><div class="page"><div class="sheet"></div></div>`;
  const article = root.querySelector('.sheet');
  const heading = document.createElement('h1');
  heading.textContent = title;
  article.append(heading, clone);

  host.addEventListener('keydown', (e) => { if (e.key === 'Escape') host.remove(); });
  document.documentElement.appendChild(host);
  document.documentElement.style.overflow = 'hidden';
})();
