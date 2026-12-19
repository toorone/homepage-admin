// Run: node tests/js/tab_picker.js
// Group editor tab picker: typing a new tab name picks "New tab", and picking
// "New tab" moves focus to its name box.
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

const fire = (name, target) => (handlers[name] || []).forEach((f) => f({ target }));

let focused = 0;
const changes = [];
const radio = { checked: false, matches: (s) => s === '[data-tab-new-radio]', dispatchEvent: (e) => changes.push(e.type) };
const box = { value: '', matches: (s) => s === '[data-tab-new]', focus: () => { focused++; } };
const li = { querySelector: (s) => (s === '[data-tab-new-radio]' ? radio : s === '[data-tab-new]' ? box : null) };
radio.closest = box.closest = (s) => (s === 'li' ? li : null);

// Spaces alone pick nothing.
box.value = '  ';
fire('input', box);
assert.strictEqual(radio.checked, false, 'blank name leaves the choice alone');

box.value = 'Media';
fire('input', box);
assert.strictEqual(radio.checked, true, 'typing a name picks New tab');
assert.deepStrictEqual(changes, ['change'], 'the pick is announced once');

fire('change', radio);
assert.strictEqual(focused, 1, 'picking New tab focuses its name box');

radio.checked = false;
fire('change', radio);
assert.strictEqual(focused, 1, 'unpicked: focus stays put');
console.log('tab_picker ok');
