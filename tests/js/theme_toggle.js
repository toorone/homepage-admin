// Run: node tests/js/theme_toggle.js
// With no `theme` in settings.yaml the top bar has a toggle: it switches the
// scheme on <html>, relabels itself and remembers the choice in localStorage.
// When the theme is set (`data-theme-locked`) the stored choice is ignored.
const fs = require('fs');
const assert = require('assert');
const src = fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8');

function el(attrs) {
  const a = Object.assign({}, attrs);
  return {
    getAttribute: (k) => (k in a ? a[k] : null),
    setAttribute: (k, v) => { a[k] = String(v); },
    hasAttribute: (k) => k in a,
    attrs: a,
  };
}

function boot(htmlAttrs, stored, withButton, noRoot) {
  const store = {};
  if (stored) store['hpa-theme'] = stored;
  const root = el(htmlAttrs);
  const btn = withButton ? el({ 'data-theme-toggle': '', 'aria-label': 'Switch to light theme' }) : null;
  if (btn) btn.closest = (s) => (s === '[data-theme-toggle]' ? btn : null);
  let ready = null;
  const clicks = [];
  global.window = {
    scrollY: 0,
    addEventListener() {},
    localStorage: {
      getItem: (k) => (k in store ? store[k] : null),
      setItem: (k, v) => { store[k] = String(v); },
    },
  };
  global.document = {
    documentElement: noRoot ? undefined : root,
    body: { addEventListener: (n, f) => { if (n === 'click') clicks.push(f); } },
    addEventListener: (n, f) => { if (n === 'DOMContentLoaded') ready = f; },
    getElementById: () => null,
    querySelector: (s) => (s === '[data-theme-toggle]' ? btn : null),
    querySelectorAll: () => [],
  };
  new Function(src)();
  ready();
  const click = (target) => clicks.forEach((f) => f({ target, preventDefault() {} }));
  return { root, btn, store, click };
}

// Unlocked, nothing stored: dark, toggle offers light.
let p = boot({ 'data-theme': 'dark', 'data-palette': 'slate' }, null, true);
assert.strictEqual(p.root.getAttribute('data-theme'), 'dark');
assert.strictEqual(p.btn.getAttribute('aria-label'), 'Switch to light theme');
p.click(p.btn);
assert.strictEqual(p.root.getAttribute('data-theme'), 'light', 'switched to light');
assert.strictEqual(p.store['hpa-theme'], 'light', 'remembered');
assert.strictEqual(p.btn.getAttribute('aria-label'), 'Switch to dark theme');
assert.strictEqual(p.btn.getAttribute('title'), 'Switch to dark theme');
p.click(p.btn);
assert.strictEqual(p.root.getAttribute('data-theme'), 'dark', 'and back');
assert.strictEqual(p.store['hpa-theme'], 'dark');
assert.strictEqual(p.btn.getAttribute('aria-label'), 'Switch to light theme');
// A click elsewhere does nothing.
p.click({ closest: () => null });
assert.strictEqual(p.root.getAttribute('data-theme'), 'dark');

// Unlocked, light stored: applied on load and the label follows.
p = boot({ 'data-theme': 'dark', 'data-palette': 'slate' }, 'light', true);
assert.strictEqual(p.root.getAttribute('data-theme'), 'light', 'stored choice applied');
assert.strictEqual(p.btn.getAttribute('aria-label'), 'Switch to dark theme');

// A junk stored value is ignored.
p = boot({ 'data-theme': 'dark', 'data-palette': 'slate' }, 'purple', true);
assert.strictEqual(p.root.getAttribute('data-theme'), 'dark');

// Locked: the setting wins over a stored choice, and there is no toggle.
p = boot({ 'data-theme': 'dark', 'data-palette': 'rose', 'data-theme-locked': '' }, 'light', false);
assert.strictEqual(p.root.getAttribute('data-theme'), 'dark', 'setting wins');
assert.strictEqual(p.store['hpa-theme'], 'light', 'stored value untouched');

// Without documentElement (as in other tests' mocks) loading and clicking don't throw.
assert.doesNotThrow(() => {
  p = boot({ 'data-theme': 'dark' }, 'light', true, true);
  p.click(p.btn);
});
assert.strictEqual(p.store['hpa-theme'], 'light', 'nothing written without a root');
console.log('theme toggle ok');
