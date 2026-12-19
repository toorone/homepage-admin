// Run: node tests/js/widget_picker.js
// The add widget picker: "Other type…" reveals (and enables) the type box and
// focuses it; a second click hides it again. The openPanel event loads the
// named panel into #panel, and ignores anything that is not a local path.
const fs = require('fs');
const assert = require('assert');

const handlers = {};
global.window = { location: {} };
global.document = {
  body: { addEventListener: (n, f) => { (handlers[n] = handlers[n] || []).push(f); } },
  addEventListener() {},
  getElementById: (id) => (id === 'kind-other-box' ? box : null),
  querySelector: (s) => (s === '[data-kind-other]' ? card : null),
  querySelectorAll: () => [],
  createElement: () => ({}),
};
global.location = global.window.location;
const ajax = [];
global.htmx = { ajax: (...a) => ajax.push(a) };
global.Event = function (type) { this.type = type; };
const timers = [];
global.setTimeout = (f) => timers.push(f);
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
const fire = (n, e) => (handlers[n] || []).forEach((h) => h(e));

let focused = 0;
const input = { focus: () => { focused++; } };
const box = { hidden: true, disabled: true, querySelector: (s) => (s === '[role=combobox]' ? input : null) };
const attrs = { 'aria-expanded': 'false', 'aria-controls': 'kind-other-box' };
const card = {
  getAttribute: (k) => attrs[k],
  setAttribute: (k, v) => { attrs[k] = v; },
  closest: (s) => (s === '[data-kind-other]' ? card : null),
};
const click = (t) => fire('click', { target: t });

click(card);
assert.strictEqual(box.hidden, false);
assert.strictEqual(box.disabled, false);
assert.strictEqual(attrs['aria-expanded'], 'true');
assert.strictEqual(focused, 1);

click(card);
assert.strictEqual(box.hidden, true);
assert.strictEqual(box.disabled, true);
assert.strictEqual(attrs['aria-expanded'], 'false');
assert.strictEqual(focused, 1);

// Other open with text, then a card click: the box is folded away and
// disabled, so only the card's own kind is posted. Also when it is empty.
for (const text of ['mything', '']) {
  click(card);
  assert.strictEqual(box.disabled, false);
  input.value = text;
  const cardBtn = { closest: (s) => (s === '.kind-card[name=kind]' ? cardBtn : null) };
  click(cardBtn);
  assert.strictEqual(box.disabled, true);
  assert.strictEqual(box.hidden, true);
  assert.strictEqual(attrs['aria-expanded'], 'false');
}

// A click elsewhere does nothing.
click({ closest: () => null });
assert.strictEqual(box.hidden, true);

// openPanel: GET the panel into #panel, one turn later.
fire('openPanel', { detail: '/widgets/edit?index=3' });
assert.strictEqual(ajax.length, 0);
timers.forEach((f) => f());
assert.deepStrictEqual(ajax, [['GET', '/widgets/edit?index=3', { target: '#panel', swap: 'innerHTML' }]]);

// Not a local path: ignored.
timers.length = 0;
fire('openPanel', { detail: 'https://evil.example/' });
fire('openPanel', { detail: '//evil.example/' });
fire('openPanel', { detail: '/\\evil.example/' });
fire('openPanel', { detail: '' });
timers.forEach((f) => f());
assert.strictEqual(ajax.length, 1);
console.log('widget_picker: ok');
