// Run: node tests/js/settings_index.js
// Settings' section index: the section in view is marked current (scrollspy,
// IntersectionObserver with a scroll fallback); at the bottom of the page the
// last section is; a jump link scrolls to its section, focuses it and marks it.
const fs = require('fs');
const assert = require('assert');

function classes() {
  const set = new Set();
  return {
    add: (c) => set.add(c), remove: (c) => set.delete(c), contains: (c) => set.has(c),
    toggle: (c, on) => { if (on === undefined) on = !set.has(c); if (on) set.add(c); else set.delete(c); return on; },
  };
}

function load(withIO) {
  const bodyHandlers = {};
  const winHandlers = {};
  let ready = null;
  const ios = [];
  const names = ['general', 'appearance', 'background', 'providers'];
  const secs = {};
  const tops = {};
  let focused = null;
  const scrolled = [];
  names.forEach((n, i) => {
    tops[n] = 200 + i * 600;
    secs['set-' + n] = {
      id: 'set-' + n,
      getBoundingClientRect: () => ({ top: tops[n], bottom: tops[n] + 500 }),
      scrollIntoView: (o) => scrolled.push(['set-' + n, o]),
      focus: () => { focused = 'set-' + n; },
    };
  });
  let endTop = 3000;
  const end = { getBoundingClientRect: () => ({ top: endTop, bottom: endTop }) };
  const links = names.map((n) => {
    const a = { attrs: { href: '#set-' + n }, classList: classes() };
    a.getAttribute = (k) => (k in a.attrs ? a.attrs[k] : null);
    a.setAttribute = (k, v) => { a.attrs[k] = String(v); };
    a.removeAttribute = (k) => { delete a.attrs[k]; };
    a.closest = (s) => (s === '.settings-index a' ? a : null);
    return a;
  });
  const nav = {
    querySelectorAll: (s) => (s === 'a[href^="#"]' ? links : []),
    querySelector: (s) => (s === '.settings-end' ? end : null),
  };
  const form = { querySelector: (s) => (s === '.settings-end' ? end : null) };

  global.window = {
    innerHeight: 800,
    addEventListener: (n, f) => { (winHandlers[n] = winHandlers[n] || []).push(f); },
    matchMedia: () => ({ matches: false }),
    history: { replaceState() {} },
  };
  global.IntersectionObserver = withIO
    ? function (cb, opts) { const o = { cb, opts, targets: [], observe(t) { this.targets.push(t); }, disconnect() { this.gone = true; } }; ios.push(o); return o; }
    : undefined;
  global.requestAnimationFrame = (f) => f();
  global.document = {
    body: { addEventListener: (n, f) => { (bodyHandlers[n] = bodyHandlers[n] || []).push(f); }, classList: classes() },
    addEventListener: (n, f) => { if (n === 'DOMContentLoaded') ready = f; },
    getElementById: (id) => secs[id] || null,
    querySelector: (s) => (s === '.settings-index' ? nav : s === '.settings-end' ? end : null),
    querySelectorAll: () => [],
    documentElement: { scrollHeight: 4000 },
  };
  global.htmx = {};
  new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
  ready();
  const current = () => links.filter((a) => a.classList.contains('active')).map((a) => a.attrs.href);
  const scrollTo = (y) => {
    names.forEach((n, i) => { tops[n] = 200 + i * 600 - y; });
    endTop = 3000 - y;
    ios.forEach((o) => o.cb([]));
    (winHandlers.scroll || []).forEach((h) => h({}));
  };
  return { ios, links, current, scrollTo, bodyHandlers, scrolled, focused: () => focused, form };
}

for (const withIO of [true, false]) {
  const t = load(withIO);
  const tag = withIO ? 'IO' : 'scroll fallback';
  if (withIO) {
    assert.ok(t.ios.length, 'uses IntersectionObserver when there is one');
    const seen = [].concat(...t.ios.map((o) => o.targets));
    assert.ok(seen.length >= 5, 'observes every section and the end of the form');
  }
  // At the top: the first section is current, only one at a time.
  assert.deepStrictEqual(t.current(), ['#set-general'], tag + ': first section current at load');
  assert.strictEqual(t.links[0].attrs['aria-current'], 'true');
  assert.ok(!('aria-current' in t.links[1].attrs));
  // Scrolled so Background's top is under the top bar.
  t.scrollTo(1300);
  assert.deepStrictEqual(t.current(), ['#set-background'], tag + ': section in view is current');
  assert.ok(!('aria-current' in t.links[0].attrs), tag + ': old one cleared');
  t.scrollTo(700);
  assert.deepStrictEqual(t.current(), ['#set-appearance'], tag + ': back up');
  // The end of the form in view: the last section, even if its top isn't up yet.
  t.scrollTo(2300);
  assert.deepStrictEqual(t.current(), ['#set-providers'], tag + ': bottom of the page marks the last section');

  // Modified clicks (new tab/window) and other buttons are left to the browser.
  t.scrollTo(0);
  for (const mod of [{ ctrlKey: true }, { metaKey: true }, { shiftKey: true }, { altKey: true }, { button: 1 }]) {
    let p = false;
    (t.bodyHandlers.click || []).forEach((h) => h(Object.assign({ target: t.links[2], button: 0, preventDefault() { p = true; } }, mod)));
    assert.ok(!p && t.scrolled.length === 0, tag + ': modified click left alone ' + JSON.stringify(mod));
  }
  // A jump link scrolls its section into view, focuses it and marks it.
  let prevented = false;
  (t.bodyHandlers.click || []).forEach((h) => h({ target: t.links[2], button: 0, preventDefault() { prevented = true; } }));
  assert.ok(prevented, tag + ': link handled');
  assert.strictEqual(t.scrolled.length, 1);
  assert.strictEqual(t.scrolled[0][0], 'set-background', tag + ': jumps to its section');
  assert.strictEqual(t.scrolled[0][1].block, 'start');
  assert.strictEqual(t.focused(), 'set-background', tag + ': section focused');
  assert.deepStrictEqual(t.current(), ['#set-background'], tag + ': clicked link marked at once');
  // While the page scrolls there (the section still off screen) it stays marked.
  t.scrollTo(300);
  assert.deepStrictEqual(t.current(), ['#set-background'], tag + ': marked on the way there');
  // Once reached it stays marked while on screen, and is dropped once it leaves.
  t.scrollTo(1300);
  assert.deepStrictEqual(t.current(), ['#set-background']);
  t.scrollTo(2300);
  assert.deepStrictEqual(t.current(), ['#set-providers'], tag + ': off screen, the pin is dropped');
}
console.log('settings_index ok');
