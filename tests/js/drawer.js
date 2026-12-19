// Run: node tests/js/drawer.js
// The edit drawer (#panel) has a backdrop behind it while it holds a panel:
// opening a panel shows it; closing by Escape, the close button, a successful
// save (HX-Trigger `closePanel`) or a click on the backdrop hides it; it never
// stays once #panel is empty. Focus goes back to what opened the drawer.
const fs = require('fs');
const assert = require('assert');

const bodyHandlers = {};
const docHandlers = {};
let ready = null;
let observer = null;

function classes() {
  const set = new Set();
  return {
    set,
    add: (c) => set.add(c),
    remove: (c) => set.delete(c),
    contains: (c) => set.has(c),
    toggle: (c, on) => { if (on === undefined) on = !set.has(c); if (on) set.add(c); else set.delete(c); return on; },
  };
}
function mk(tag) {
  const el = { tag, listeners: {}, className: '', dataset: {}, children: [], classList: classes(), parent: null };
  el.addEventListener = (n, f) => { (el.listeners[n] = el.listeners[n] || []).push(f); };
  el.fire = (n, e) => (el.listeners[n] || []).forEach((f) => f(Object.assign({ target: el, currentTarget: el }, e || {})));
  el.appendChild = (c) => { el.children.push(c); c.parent = el; return c; };
  el.setAttribute = (k, v) => { el[k] = v; };
  el.closest = () => null;
  el.matches = () => false;
  return el;
}

const body = mk('body');
body.addEventListener = (n, f) => { (bodyHandlers[n] = bodyHandlers[n] || []).push(f); };
body.contains = (x) => !!(x && x.connected);
const panel = mk('aside');
panel.id = 'panel';
panel.innerHTML = '';
panel.querySelectorAll = () => [];
panel.querySelector = () => null;
let focused = null;
const trigger = mk('button');
trigger.connected = true;
trigger.focus = () => { focused = trigger; };

global.window = { addEventListener() {} };
global.MutationObserver = function (cb) {
  observer = { cb, observe: (target, opts) => { observer.target = target; observer.opts = opts; } };
  return observer;
};
global.document = {
  body,
  addEventListener: (n, f) => { if (n === 'DOMContentLoaded') ready = f; else (docHandlers[n] = docHandlers[n] || []).push(f); },
  getElementById: (id) => (id === 'panel' ? panel : null),
  createElement: mk,
  querySelector: () => null,
  querySelectorAll: () => [],
};
global.htmx = { ajax() {} };
const queued = [];
global.setTimeout = (f) => { queued.push(f); return queued.length; };
const flush = () => { while (queued.length) queued.shift()(); };
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
ready();

const fireBody = (n, e) => (bodyHandlers[n] || []).forEach((h) => h(e));
const fireDoc = (n, e) => (docHandlers[n] || []).forEach((h) => h(e));
const backdrop = () => body.children.find((c) => c.className === 'drawer-backdrop');
const isOpen = () => body.classList.contains('drawer-open');

// Open a panel the way htmx does: a request from a trigger, then the swap.
function open() {
  fireBody('htmx:beforeRequest', { detail: { elt: trigger, target: panel } });
  panel.innerHTML = '\n<form class="edit-form">…</form>';
  fireBody('htmx:afterSwap', { detail: { target: panel } });
}

assert.ok(!isOpen(), 'closed at load');
assert.ok(observer && observer.target === panel, '#panel is watched for content changes');
assert.ok(observer.opts.childList && !observer.opts.characterData, 'children only: text edits inside are not watched');

// Opening adds the backdrop.
open();
assert.ok(isOpen(), 'open after a panel is swapped in');
assert.ok(backdrop(), 'backdrop element exists');

// Escape closes it, and focus returns to the trigger.
fireDoc('keydown', { key: 'Escape', target: body, defaultPrevented: false });
assert.strictEqual(panel.innerHTML, '', 'Escape empties the panel');
assert.ok(!isOpen(), 'Escape removes the backdrop');
assert.strictEqual(focused, trigger, 'focus back on the trigger');

// Escape with no drawer open does nothing.
focused = null;
fireDoc('keydown', { key: 'Escape', target: body, defaultPrevented: false });
assert.strictEqual(focused, null);

// Escape someone else already handled (e.g. a dialog) leaves the drawer open.
open();
fireDoc('keydown', { key: 'Escape', target: body, defaultPrevented: true });
assert.ok(isOpen(), 'a handled Escape does not close the drawer');

// The close button.
const closeBtn = mk('button');
closeBtn.closest = (s) => (s === '.close-panel' ? closeBtn : null);
fireBody('click', { target: closeBtn });
assert.strictEqual(panel.innerHTML, '');
assert.ok(!isOpen(), 'close button removes the backdrop');

// A successful save: HX-Trigger closePanel. htmx fires the header's events
// one after another on the form inside the panel, and closePanel comes before
// toast, so the panel empties only after the current turn: otherwise the
// form is detached and the "Saved" toast never bubbles up to body.
open();
fireBody('closePanel', {});
assert.ok(panel.innerHTML !== '', 'not emptied while the other HX-Trigger events still fire');
flush();
assert.strictEqual(panel.innerHTML, '');
assert.ok(!isOpen(), 'closePanel removes the backdrop');

// A click on the backdrop.
open();
backdrop().fire('click');
assert.strictEqual(panel.innerHTML, '');
assert.ok(!isOpen(), 'backdrop click closes');

// Never stays after #panel is emptied some other way (the observer sees it).
open();
panel.innerHTML = '';
observer.cb([]);
assert.ok(!isOpen(), 'emptied #panel drops the backdrop');
// …and a whitespace-only panel counts as empty.
open();
panel.innerHTML = '\n  ';
fireBody('htmx:afterSwap', { detail: { target: panel } });
assert.ok(!isOpen(), 'whitespace-only panel is empty');

// A trigger that is gone (the board was swapped) is not focused.
open();
trigger.connected = false;
focused = null;
fireBody('closePanel', {});
flush();
assert.strictEqual(focused, null, 'detached trigger is not focused');

// Only one backdrop, however often it opens.
open(); fireBody('closePanel', {}); flush(); open();
assert.strictEqual(body.children.filter((c) => c.className === 'drawer-backdrop').length, 1);

// Focus on open: the name field, else the first usable field, else Close.
{
  const field = (name, extra) => Object.assign(mk('input'), { name, disabled: false, readOnly: false, hidden: false, focus() { focused = this; } }, extra || {});
  const closeB = mk('button'); closeB.focus = () => { focused = closeB; };
  const setPanel = (fields, nameField) => {
    panel.querySelector = (s) => (s === 'input[name=name]' ? nameField || null : s === '.close-panel' ? closeB : null);
    panel.querySelectorAll = (s) => (/input|textarea|select/.test(s) && !/data-icon/.test(s) ? fields : []);
  };
  const to = field('to');
  setPanel([field('ro', { readOnly: true }), field('off', { disabled: true }), field('gone', { hidden: true }), to]);
  focused = null; open();
  assert.strictEqual(focused, to, 'rename-like panel focuses its first usable field');
  fireBody('closePanel', {}); flush();
  setPanel([]);
  focused = null; open();
  assert.strictEqual(focused, closeB, 'a panel with no inputs focuses the close button');
  fireBody('closePanel', {}); flush();
  panel.querySelector = () => null; panel.querySelectorAll = () => [];
}
// A save that goes on to another panel (openPanel) loads it with no source
// element, so htmx reports the body as the requester: the Add widget button
// stays the focus target for when that form closes.
{
  trigger.connected = true; focused = null;
  open();
  const realAjax = global.htmx.ajax;
  global.htmx.ajax = () => {
    fireBody('htmx:beforeRequest', { detail: { elt: body, target: panel } });
    panel.innerHTML = '\n<form class="edit-form">next</form>';
    fireBody('htmx:afterSwap', { detail: { target: panel } });
  };
  fireBody('openPanel', { detail: '/widgets/edit?index=3' });
  flush();
  global.htmx.ajax = realAjax;
  fireDoc('keydown', { key: 'Escape', target: body, defaultPrevented: false });
  assert.strictEqual(focused, trigger, 'focus returns to the original trigger, not body');
}
console.log('drawer ok');
