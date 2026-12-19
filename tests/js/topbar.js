// Run: node tests/js/topbar.js
// The sticky top bar gains class `scrolled` once the page is scrolled, and
// loses it back at the top.
const fs = require('fs');
const assert = require('assert');
const winHandlers = {};
let ready = null;
const classes = new Set();
const bar = {
  classList: {
    toggle: (c, on) => { if (on) classes.add(c); else classes.delete(c); },
    contains: (c) => classes.has(c),
  },
};
global.window = {
  scrollY: 0,
  addEventListener: (n, f) => { (winHandlers[n] = winHandlers[n] || []).push(f); },
};
global.document = {
  body: { addEventListener() {} },
  addEventListener: (n, f) => { if (n === 'DOMContentLoaded') ready = f; },
  getElementById: () => null,
  querySelector: (s) => (s === '.topbar' ? bar : null),
  querySelectorAll: () => [],
};
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
ready();
const scroll = (y) => { window.scrollY = y; (winHandlers.scroll || []).forEach((h) => h()); };

assert.ok(!classes.has('scrolled'), 'not scrolled at the top');
scroll(40);
assert.ok(classes.has('scrolled'), 'scrolled after scrolling down');
scroll(0);
assert.ok(!classes.has('scrolled'), 'back at the top');
// Loaded already scrolled (e.g. after a reload): the class is set on ready.
window.scrollY = 300;
ready();
assert.ok(classes.has('scrolled'), 'set on load when already scrolled');
console.log('topbar ok');
