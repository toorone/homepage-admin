// Run: node tests/js/tile_icons.js
// Icon tiles keep their initial letter until the icon has loaded: a loaded
// img gets class `loaded` (CSS then shows it and hides the letter); a failed
// one is hidden so the letter stays. Images already complete at start-up or
// after a swap are marked too, and the drawer's preview starts over when its
// address changes.
const fs = require('fs');
const assert = require('assert');

const bodyHandlers = {};
const docHandlers = {};
let ready = null;

function img(props) {
  const set = new Set();
  const attrs = {};
  const el = Object.assign({
    tagName: 'IMG',
    complete: false,
    naturalWidth: 0,
    hidden: false,
    classList: {
      add: (c) => set.add(c), remove: (c) => set.delete(c), contains: (c) => set.has(c),
      toggle: (c, on) => { if (on) set.add(c); else set.delete(c); },
    },
    setAttribute: (k, v) => { attrs[k] = v; },
    removeAttribute: (k) => { delete attrs[k]; },
    getAttribute: (k) => (k in attrs ? attrs[k] : null),
    matches: (s) => s === '.tile img',
  }, props);
  return el;
}

const early = img({ complete: true, naturalWidth: 32 });
const broken = img({ complete: true, naturalWidth: 0 });
const pending = img({});
let all = [early, broken, pending];

global.window = { addEventListener() {} };
global.document = {
  body: { addEventListener: (n, f) => { (bodyHandlers[n] = bodyHandlers[n] || []).push(f); } },
  addEventListener: (n, f, cap) => { if (n === 'DOMContentLoaded') ready = f; else (docHandlers[n] = docHandlers[n] || []).push({ f, cap }); },
  getElementById: () => null,
  querySelector: () => null,
  querySelectorAll: (s) => (s === '.tile img' ? all : []),
};
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
ready();

assert.ok(early.classList.contains('loaded'), 'already-loaded icon is shown');
assert.ok(broken.hidden, 'already-failed icon is hidden');
assert.ok(!pending.classList.contains('loaded') && !pending.hidden, 'loading icon waits, letter shows');

// load and error do not bubble: the listeners must capture.
const load = docHandlers.load || [];
const error = docHandlers.error || [];
assert.ok(load.length && load.every((h) => h.cap === true), 'load listener captures');
assert.ok(error.length && error.every((h) => h.cap === true), 'error listener captures');
load.forEach((h) => h.f({ target: pending }));
assert.ok(pending.classList.contains('loaded'), 'icon shown once loaded');

const late = img({});
error.forEach((h) => h.f({ target: late }));
assert.ok(late.hidden, 'failed icon hidden');

// Other elements' load events are ignored.
const other = img({ matches: () => false });
load.forEach((h) => h.f({ target: other }));
assert.ok(!other.classList.contains('loaded'));

// A swap marks icons that were complete before the listener saw them.
const swapped = img({ complete: true, naturalWidth: 16 });
all = [swapped];
(bodyHandlers['htmx:afterSwap'] || []).forEach((h) => h({ detail: { target: { id: 'board', querySelectorAll: () => [] } } }));
assert.ok(swapped.classList.contains('loaded'), 'complete icon after swap is shown');

// An icon its load event already marked is left alone by a later pass, even
// where the browser reports no natural width (some SVGs).
const sized0 = img({ complete: true, naturalWidth: 0 });
sized0.classList.add('loaded');
all = [sized0];
(bodyHandlers['htmx:afterSwap'] || []).forEach((h) => h({ detail: { target: { id: 'board', querySelectorAll: () => [] } } }));
assert.ok(!sized0.hidden && sized0.classList.contains('loaded'), 'loaded icon is not hidden later');

// The drawer preview: typing a new icon starts over (letter until it loads).
const preview = img({});
preview.classList.add('loaded');
preview.hidden = true;
const form = { querySelector: (s) => (s === 'img[data-icon-preview]' ? preview : null) };
const input = { value: 'mdi-home', closest: (s) => (s === 'form' ? form : null), matches: (s) => s === '[data-icon-input]' };
(bodyHandlers.input || []).forEach((h) => h({ target: input }));
assert.ok(!preview.classList.contains('loaded'), 'new address: not loaded yet');
assert.ok(!preview.hidden, 'new address: may show again');
assert.ok(/mdi\/svg/.test(preview.getAttribute('src')), 'preview address set');
console.log('tile icons ok');
