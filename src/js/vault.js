// Sign-ins: notices a form being sent with a password in it, a login form on
// the page, and a password field being used, and tells the browser, which
// decides what to do. It never fills anything itself: filling happens only
// when the browser calls window.__searchFill, for an account a person picked
// or the one account a site has.
// Runs in its own world, so the page can neither see it nor answer for it.
(() => {
  if (window.__searchVault) return;
  window.__searchVault = true;
  const post = (m) => window.webkit.messageHandlers.vault.postMessage(JSON.stringify(m));
  const shown = (el) => {
    const r = el.getBoundingClientRect(), s = getComputedStyle(el);
    return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none';
  };
  const passwords = () => [...document.querySelectorAll('input[type=password]')].filter(shown);
  const textual = (i) => ['text', 'email', 'tel', 'search', ''].includes((i.type || '').toLowerCase());

  // The field for the name: the nearest text field before the password.
  const usernameFor = (pw) => {
    const scope = pw.form || document;
    let best = null;
    for (const i of scope.querySelectorAll('input')) {
      if (i === pw) break;
      if (textual(i) && shown(i)) best = i;
    }
    return best;
  };

  const capture = (form) => {
    const pw = [...form.querySelectorAll('input[type=password]')].find((i) => i.value);
    if (!pw || pw.value.length > 1000) return;
    const user = usernameFor(pw);
    post({ type: 'submit', username: user ? user.value.slice(0, 500) : '', password: pw.value });
  };
  document.addEventListener('submit', (e) => { if (e.target instanceof HTMLFormElement) capture(e.target); }, true);
  document.addEventListener('click', (e) => {
    const b = e.target instanceof Element && e.target.closest('button,input[type=submit],input[type=image]');
    if (b && b.form) capture(b.form);
  }, true);

  // A password field in use: the browser may offer accounts for this site.
  document.addEventListener('focusin', (e) => {
    if (e.target instanceof HTMLInputElement && passwords().length) post({ type: 'focus' });
  }, true);
  document.addEventListener('focusout', () => {
    setTimeout(() => {
      if (!(document.activeElement instanceof HTMLInputElement)) post({ type: 'blur' });
    }, 200);
  }, true);

  // A login form on the page, once it is there (it may be drawn late):
  // the browser may fill it, if it has just one account for this site.
  let announced = false, pending = 0;
  const announce = () => {
    clearTimeout(pending);
    pending = setTimeout(() => {
      const has = passwords().length > 0;
      if (has && !announced) { announced = true; post({ type: 'form' }); }
      else if (!has) { announced = false; }
    }, 300);
  };
  new MutationObserver(announce).observe(document.documentElement, { childList: true, subtree: true });
  announce();

  const set = (el, value) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  };
  // With `onlyEmpty`, nothing a person has typed is ever written over.
  window.__searchFill = (username, password, onlyEmpty) => {
    const active = document.activeElement;
    const pw = active instanceof HTMLInputElement && active.type === 'password' ? active : passwords()[0];
    if (!pw || (onlyEmpty && pw.value)) return false;
    const user = usernameFor(pw);
    if (user && username && !(onlyEmpty && user.value)) set(user, username);
    set(pw, password);
    return true;
  };
})();
