// Sign-ins: notices a form being sent with a password in it, and a password
// field being used, and tells the browser, which decides what to do. It never
// fills anything on its own: filling happens only when the browser calls
// window.__searchFill after a person has chosen an account.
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

  const set = (el, value) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, value);
    el.dispatchEvent(new Event('input', { bubbles: true }));
    el.dispatchEvent(new Event('change', { bubbles: true }));
  };
  window.__searchFill = (username, password) => {
    const active = document.activeElement;
    const pw = active instanceof HTMLInputElement && active.type === 'password' ? active : passwords()[0];
    if (!pw) return false;
    const user = usernameFor(pw);
    if (user && username) set(user, username);
    set(pw, password);
    return true;
  };
})();
