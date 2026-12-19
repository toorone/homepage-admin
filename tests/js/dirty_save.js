// Run: node tests/js/dirty_save.js
// Forms that opt in with data-dirty-save: dirty on input/change/kv edits,
// beforeunload guard while dirty, flag cleared on a successful htmx submit.
const fs = require('fs');
const assert = require('assert');
const bodyHandlers = {};
const winHandlers = {};

function makeForm() {
  const classes = new Set();
  const f = {
    classes,
    classList: {
      add: (c) => classes.add(c),
      remove: (c) => classes.delete(c),
      contains: (c) => classes.has(c),
    },
  };
  f.closest = (s) => (s === '[data-dirty-save]' ? f : null);
  return f;
}
const form = makeForm();
const plain = { closest: () => null }; // a field outside any opted-in form
const field = (inForm) => ({ closest: (s) => (s === '[data-dirty-save]' ? inForm : null), matches: () => false });
const kvDel = (inForm) => {
  const btn = { closest: (s) => (s === '[data-dirty-save]' ? inForm : s === '.kv-row' ? { remove() {} } : null) };
  return { closest: (s) => (s === '.kv-del' ? btn : s === '[data-dirty-save]' ? inForm : null) };
};

let drawerDirty = false;
const panel = { innerHTML: '<form>', querySelector: (s) => (s === 'form.dirty' && drawerDirty ? {} : null) };
global.window = { addEventListener: (n, f) => { (winHandlers[n] = winHandlers[n] || []).push(f); } };
global.document = {
  body: { addEventListener: (n, f) => { (bodyHandlers[n] = bodyHandlers[n] || []).push(f); } },
  addEventListener() {},
  getElementById: (id) => (id === 'panel' ? panel : null),
  querySelectorAll: (s) => (s === '[data-dirty-save].dirty' ? (form.classes.has('dirty') ? [form] : []) : []),
};
global.htmx = {};
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
const fire = (name, e) => (bodyHandlers[name] || []).forEach((h) => h(e));
const leave = () => {
  const e = { defaultPrevented: false, returnValue: undefined, preventDefault() { this.defaultPrevented = true; } };
  (winHandlers.beforeunload || []).forEach((h) => h(e));
  return e;
};

assert.ok(!form.classes.has('dirty'), 'clean form is not dirty');
assert.ok(!leave().defaultPrevented, 'clean form: leaving is not blocked');

fire('input', { target: field(null) });
fire('change', { target: plain });
assert.ok(!form.classes.has('dirty'), 'input outside an opted-in form is ignored');

fire('input', { target: field(form) });
assert.ok(form.classes.has('dirty'), 'input marks the form dirty');
assert.ok(leave().defaultPrevented, 'dirty form: leaving asks for confirmation');

form.classes.delete('dirty');
fire('change', { target: field(form) });
assert.ok(form.classes.has('dirty'), 'change marks the form dirty');

// A failed submit keeps the edits.
fire('htmx:afterRequest', { detail: { successful: false, elt: form } });
assert.ok(form.classes.has('dirty'), 'failed save keeps the flag');
assert.ok(leave().defaultPrevented, 'failed save: still guarded');

// A successful submit of another element does not clear it.
fire('htmx:afterRequest', { detail: { successful: true, elt: makeForm() } });
assert.ok(form.classes.has('dirty'), 'other element success keeps the flag');

// A successful submit clears it.
fire('htmx:afterRequest', { detail: { successful: true, elt: form } });
assert.ok(!form.classes.has('dirty'), 'successful save clears the flag');
assert.ok(!leave().defaultPrevented, 'after save: leaving is not blocked');

// Adding or removing a key/value row is an edit too.
fire('click', { target: kvDel(form) });
assert.ok(form.classes.has('dirty'), 'removing a row marks the form dirty');

// Adding a key/value row marks the form dirty.
form.classes.delete('dirty');
const appended = [];
const kv = {
  querySelector: (s) =>
    s === 'template.kv-template' ? { content: { cloneNode: () => ({ row: true }) } }
      : s === '.kv-rows' ? { appendChild: (c) => appended.push(c) } : null,
};
const addBtn = { closest: (s) => (s === '.kv' ? kv : s === '[data-dirty-save]' ? form : null) };
fire('click', { target: { closest: (s) => (s === '.kv-add' ? addBtn : null) } });
assert.strictEqual(appended.length, 1, 'a row was added');
assert.ok(form.classes.has('dirty'), 'adding a row marks the form dirty');

// A dirty drawer form (not data-dirty-save) also guards leaving the page.
form.classes.delete('dirty');
assert.ok(!leave().defaultPrevented, 'clean again: not blocked');
drawerDirty = true;
assert.ok(leave().defaultPrevented, 'dirty drawer form: leaving asks for confirmation');
drawerDirty = false;
assert.ok(!leave().defaultPrevented, 'saved drawer: not blocked');
console.log('dirty_save ok');
