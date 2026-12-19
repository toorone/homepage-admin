// Run: node tests/js/combobox.js
// The type picker: filters as you type (prefix matches first), arrows and
// Enter pick without submitting, Escape closes only the list (the event is
// marked handled so the drawer stays open), any typed value stays as typed,
// and the widget docs link follows the value.
const fs = require('fs');
const assert = require('assert');

const handlers = {};
global.window = { location: {} };
global.document = {
  body: { addEventListener: (n, f) => { (handlers[n] = handlers[n] || []).push(f); } },
  addEventListener() {},
  getElementById: () => null,
  querySelector: () => null,
  querySelectorAll: () => [],
  createElement: () => ({}),
};
global.location = global.window.location;
global.htmx = { ajax() {} };
global.Event = function (type, opts) { this.type = type; this.bubbles = !!(opts && opts.bubbles); };
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();

// ---- a tiny stub of the combobox markup -------------------------------------
class Node {
  constructor() { this.attrs = {}; this.kids = []; this.hidden = false; this.sent = []; }
  getAttribute(k) { return k in this.attrs ? this.attrs[k] : null; }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  removeAttribute(k) { delete this.attrs[k]; }
  scrollIntoView() {}
  dispatchEvent(ev) { this.sent.push(ev.type); }
}
function build(opts, value) {
  const section = new Node();
  const combo = new Node();
  const input = new Node();
  const list = new Node();
  const link = new Node();
  input.attrs = { role: 'combobox', 'aria-expanded': 'false', 'aria-controls': 'c-list' };
  input.value = value || '';
  list.attrs = { role: 'listbox', id: 'c-list' };
  list.hidden = true;
  link.attrs = { href: 'https://gethomepage.dev/widgets/services/', 'data-docs-widget': '' };
  list.kids = opts.map(([v, title, doc], i) => {
    const li = new Node();
    li.attrs = { role: 'option', id: 'c-' + i, 'data-value': v, 'data-title': title, 'data-doc': doc };
    li.closest = (s) => (s === '.combo' ? combo : s === '[role=option]' ? li : s === '.combo-list' ? list : null);
    return li;
  });
  list.appendChild = (li) => { list.kids = list.kids.filter((k) => k !== li).concat(li); };
  combo.querySelector = (s) => (s === '[role=listbox]' ? list : s === '[role=combobox]' ? input : null);
  input.focus = () => {};
  combo.querySelectorAll = (s) => (s === '[role=option]' ? list.kids.slice() : []);
  input.closest = (s) => (s === '.combo' ? combo : s === '.form-section' ? section : null);
  list.closest = (s) => (s === '.combo' ? combo : null);
  section.querySelector = (s) => (s === '[data-docs-widget]' ? link : null);
  return { input, list, link, combo };
}
const DOC = (d) => 'https://gethomepage.dev/widgets/services/' + d + '/';
const OPTS = [
  ['adguard', 'Adguard Home', DOC('adguard-home')],
  ['sonarr', 'Sonarr', DOC('sonarr')],
  ['radarr', 'Radarr', DOC('radarr')],
  ['transmission', 'Transmission', DOC('transmission')],
  ['unifi', 'UniFi Controller', DOC('unifi-controller')],
];

const fire = (name, target, extra) => {
  const ev = Object.assign({ target, defaultPrevented: false, stopped: false }, extra);
  ev.preventDefault = () => { ev.defaultPrevented = true; };
  ev.stopPropagation = () => { ev.stopped = true; };
  (handlers[name] || []).forEach((f) => f(ev));
  return ev;
};
const key = (c, k) => fire('keydown', c.input, { key: k });
const shown = (c) => c.list.kids.filter((k) => !k.hidden).map((k) => k.attrs['data-value']);
const typed = (c, v) => { c.input.value = v; c.input.sent = []; fire('input', c.input); };
const open = (c) => c.input.attrs['aria-expanded'] === 'true' && !c.list.hidden;

// Filtering: prefix matches first, then substring; case-insensitive; title too.
let c = build(OPTS);
typed(c, 'son');
assert.deepStrictEqual(shown(c), ['sonarr'], 'son lists sonarr');
assert.ok(open(c), 'typing opens the list');
typed(c, 'AR');
assert.ok(shown(c).includes('sonarr') && shown(c).includes('radarr') && !shown(c).includes('unifi'), 'substring on the value, any case');
typed(c, 'r');
assert.deepStrictEqual(shown(c).slice(0, 1), ['radarr'], 'prefix matches come before substring matches');
typed(c, 'unifi c');
assert.deepStrictEqual(shown(c), ['unifi'], 'the title is searched too');
typed(c, 'zzz');
assert.deepStrictEqual(shown(c), [], 'no match, nothing listed');
assert.ok(!open(c), 'no match closes the list');

// Arrows and Enter pick, and do not submit.
c = build(OPTS);
typed(c, 'r');
let ev = key(c, 'ArrowDown');
assert.ok(ev.defaultPrevented, 'ArrowDown does not scroll the page');
const first = shown(c)[0];
assert.strictEqual(c.input.attrs['aria-activedescendant'], c.list.kids.find((k) => k.attrs['data-value'] === first).attrs.id);
key(c, 'ArrowDown');
key(c, 'ArrowUp');
assert.strictEqual(c.list.kids.find((k) => k.attrs.id === c.input.attrs['aria-activedescendant']).attrs['data-value'], first, 'ArrowUp goes back');
c.input.sent = [];
ev = key(c, 'Enter');
assert.ok(ev.defaultPrevented, 'Enter with the list open does not submit the form');
assert.strictEqual(c.input.value, first, 'Enter fills the box');
assert.ok(!open(c), 'picking closes the list');
assert.ok(c.input.sent.includes('input') && c.input.sent.includes('change'), 'a pick is announced so the form is marked edited');
assert.strictEqual(c.link.attrs.href, OPTS.find((o) => o[0] === first)[2], 'the docs link follows the pick');

// Enter with the list closed submits as usual.
ev = key(c, 'Enter');
assert.ok(!ev.defaultPrevented, 'closed list: Enter is left alone');

// ArrowDown on a closed list opens the whole list.
c = build(OPTS, 'sonarr');
key(c, 'ArrowDown');
assert.ok(open(c));
assert.strictEqual(shown(c).length, OPTS.length, 'arrow opens everything, not just the match');

// A typed type not in the list stays as typed; Enter does not replace it.
c = build(OPTS);
typed(c, 'zzz');
ev = key(c, 'Enter');
assert.strictEqual(c.input.value, 'zzz');
assert.ok(!ev.defaultPrevented, 'nothing open: Enter submits the typed value');
assert.strictEqual(c.link.attrs.href, 'https://gethomepage.dev/widgets/services/', 'unknown type: the widget index');
assert.strictEqual(c.link.attrs['aria-label'], 'Homepage docs: service widgets (opens in a new tab)');

// Open list, nothing highlighted: Enter closes it and keeps the typed text.
typed(c, 'son');
ev = key(c, 'Enter');
assert.strictEqual(c.input.value, 'son', 'typed text is kept');
assert.ok(!open(c));

// Escape closes only the list and marks the event handled.
c = build(OPTS);
typed(c, 's');
assert.ok(open(c));
ev = key(c, 'Escape');
assert.ok(ev.defaultPrevented, 'Escape is marked handled');
assert.ok(ev.stopped, 'Escape stops propagating');
assert.ok(!open(c), 'Escape closes the list');
assert.strictEqual(c.input.value, 's', 'Escape keeps the text');
ev = key(c, 'Escape');
assert.ok(!ev.defaultPrevented, 'with the list closed Escape goes on to close the drawer');

// The docs link follows typing, with the widget's name as its topic.
c = build(OPTS);
typed(c, 'sonarr');
assert.strictEqual(c.link.attrs.href, DOC('sonarr'));
assert.strictEqual(c.link.attrs['aria-label'], 'Homepage docs: Sonarr (opens in a new tab)');
assert.strictEqual(c.link.attrs.title, 'Homepage docs: Sonarr (opens in a new tab)');
typed(c, '');
assert.strictEqual(c.link.attrs.href, 'https://gethomepage.dev/widgets/services/');

// Mouse: pressing an option keeps focus in the box; clicking picks.
c = build(OPTS);
typed(c, 'r');
const opt = c.list.kids.find((k) => k.attrs['data-value'] === 'radarr');
ev = fire('mousedown', opt);
assert.ok(ev.defaultPrevented, 'mousedown keeps the focus in the input');
fire('click', opt);
assert.strictEqual(c.input.value, 'radarr');
assert.ok(!open(c));

// Leaving the box closes the list and keeps the text.
c = build(OPTS);
typed(c, 'ra');
fire('focusout', c.input);
assert.ok(!open(c), 'blur closes the list');
assert.strictEqual(c.input.value, 'ra');

// Pressing the list's scrollbar (the list itself, not an option) must not
// blur the box either, or focusout would close the list under the pointer.
c = build(OPTS);
typed(c, 'r');
c.list.closest = (s) => (s === '.combo' ? c.combo : s === '.combo-list' ? c.list : null);
ev = fire('mousedown', c.list);
assert.ok(ev.defaultPrevented, 'mousedown on the list (scrollbar) keeps the focus in the input');
ev = fire('mousedown', { closest: () => null });
assert.ok(!ev.defaultPrevented, 'mousedown elsewhere is left alone');

// With real bubbling (dispatchEvent reaches the body handlers) a pick must
// stay closed: its own input event does not filter and reopen the list.
c = build(OPTS);
c.input.dispatchEvent = (e) => { c.input.sent.push(e.type); fire(e.type, c.input); };
typed(c, 'r');
key(c, 'ArrowDown');
c.input.sent = [];
key(c, 'Enter');
assert.ok(c.input.sent.includes('input') && c.input.sent.includes('change'), 'the pick still announces itself');
assert.ok(!open(c), 'the list stays closed after an Enter pick');
typed(c, 'ra');
assert.ok(open(c), 'typing afterwards filters and opens again');
const o2 = c.list.kids.find((k) => k.attrs['data-value'] === 'radarr');
fire('click', o2);
assert.ok(!open(c), 'the list stays closed after a click pick');
ev = key(c, 'Enter');
assert.ok(!ev.defaultPrevented, 'the next Enter submits');

console.log('combobox ok');
