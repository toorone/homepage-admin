// Run: node tests/js/confirm.js
// hx-confirm opens the styled dialog (#confirm) instead of the browser's
// confirm(): Cancel, Escape and a click on the scrim don't issue the request;
// the confirm button and Enter do, once. Focus goes to Cancel, stays between
// the two buttons, and returns to the trigger. Deletes are danger-styled.
// Title and verb come from data-confirm-title / data-confirm-verb, else from
// the message. Closing the drawer with unsaved edits asks "Discard changes?".
const fs = require('fs');
const assert = require('assert');

const bodyHandlers = {};
const docHandlers = {};
let ready = null;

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
let focused = null;
function mk(tag, attrs) {
  const el = { tag, listeners: {}, className: '', dataset: {}, children: [], classList: classes(), attrs: Object.assign({}, attrs || {}), connected: true, hidden: false, textContent: '' };
  el.addEventListener = (n, f) => { (el.listeners[n] = el.listeners[n] || []).push(f); };
  el.fire = (n, e) => {
    const ev = Object.assign({ target: el, currentTarget: el, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } }, e || {});
    (el.listeners[n] || []).forEach((f) => f(ev));
    return ev;
  };
  el.appendChild = (c) => { el.children.push(c); return c; };
  el.setAttribute = (k, v) => { el.attrs[k] = String(v); };
  el.getAttribute = (k) => (k in el.attrs ? el.attrs[k] : null);
  el.hasAttribute = (k) => k in el.attrs;
  el.removeAttribute = (k) => { delete el.attrs[k]; };
  el.closest = () => null;
  el.matches = () => false;
  el.contains = (x) => x === el;
  el.focus = () => { focused = el; };
  el.querySelector = () => null;
  el.querySelectorAll = () => [];
  return el;
}

// The dialog in base.html.
const root = mk('div', { id: 'confirm' });
root.hidden = true;
const title = mk('h2');
const text = mk('p');
const ok = mk('button');
ok.classList.add('btn'); ok.classList.add('btn-primary');
const cancel = mk('button');
root.contains = (x) => [root, title, text, ok, cancel].includes(x);
const ids = { confirm: root, 'confirm-title': title, 'confirm-body': text, 'confirm-ok': ok, 'confirm-cancel': cancel };

const body = mk('body');
body.addEventListener = (n, f) => { (bodyHandlers[n] = bodyHandlers[n] || []).push(f); };
body.contains = (x) => !!(x && x.connected);
const panel = mk('aside');
panel.id = 'panel';
// body > [topbar, main > layout > [board, #panel], #toasts, #confirm]
const topbar = mk('header');
const main = mk('main');
const layout = mk('div');
const oldBoard = mk('div');
const toasts = mk('div');
const kids = (p, cs) => { p.children = cs; cs.forEach((c) => { c.parentElement = p; }); };
panel.innerHTML = '';
let panelForm = null;
panel.querySelector = (s) => (s === 'form.dirty' && panelForm && panelForm.classList.contains('dirty') ? panelForm : null);
ids.panel = panel;
kids(layout, [oldBoard, panel]);
kids(main, [layout]);
kids(body, [topbar, main, toasts, root]);
ids.toasts = toasts;
body.appendChild = (c) => { body.children.push(c); c.parentElement = body; return c; };

global.window = { addEventListener() {} };
global.document = {
  body,
  activeElement: body,
  addEventListener: (n, f) => { if (n === 'DOMContentLoaded') ready = f; else (docHandlers[n] = docHandlers[n] || []).push(f); },
  getElementById: (id) => ids[id] || null,
  createElement: (t) => mk(t),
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
const key = (k, target, extra) => {
  const e = Object.assign({ key: k, target: target || document.activeElement, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, stopPropagation() {} }, extra || {});
  (docHandlers.keydown || []).forEach((h) => h(e));
  return e;
};
const isOpen = () => !root.hidden;

// An hx-confirm request, the way htmx 2 fires it.
function ask(elt, question) {
  let issued = 0;
  const ev = {
    detail: { elt, question, issueRequest: (skip) => { assert.strictEqual(skip, true, 'issueRequest(true)'); issued++; } },
    defaultPrevented: false,
    preventDefault() { this.defaultPrevented = true; },
  };
  document.activeElement = elt;
  fireBody('htmx:confirm', ev);
  return { ev, issued: () => issued };
}

// Requests without hx-confirm are left alone.
{
  const plain = mk('button');
  const r = ask(plain, null);
  assert.ok(!r.ev.defaultPrevented, 'no question: htmx goes ahead by itself');
  assert.ok(!isOpen(), 'no dialog without a question');
}

// A delete opens the dialog, danger-styled, focus on Cancel.
const del = mk('button', { 'hx-confirm': 'Delete this service?', 'data-confirm-title': 'Delete service?', 'data-confirm-verb': 'Delete' });
let r = ask(del, 'Delete this service?');
assert.ok(r.ev.defaultPrevented, 'the native confirm is replaced');
assert.ok(isOpen(), 'dialog open');
assert.strictEqual(title.textContent, 'Delete service?');
assert.strictEqual(text.textContent, 'Delete this service?');
assert.strictEqual(ok.textContent, 'Delete');
assert.strictEqual(cancel.textContent, 'Cancel');
assert.ok(ok.classList.contains('btn-danger') && !ok.classList.contains('btn-primary'), 'delete is danger');
assert.strictEqual(focused, cancel, 'focus on Cancel');
assert.ok(body.classList.contains('dialog-open'));
assert.ok(topbar.inert && main.inert, 'page behind the dialog is inert');
assert.ok(!root.inert && !toasts.inert, 'dialog and toasts stay usable');

// Tab and Shift+Tab stay between the two buttons.
document.activeElement = cancel;
let e = key('Tab', cancel);
assert.ok(e.defaultPrevented && focused === ok, 'Tab: Cancel -> confirm');
document.activeElement = ok;
e = key('Tab', ok);
assert.ok(e.defaultPrevented && focused === cancel, 'Tab: confirm -> Cancel');
document.activeElement = cancel;
e = key('Tab', cancel, { shiftKey: true });
assert.ok(e.defaultPrevented && focused === ok, 'Shift+Tab wraps too');
document.activeElement = body;
e = key('Tab', body);
assert.ok(e.defaultPrevented && (focused === ok || focused === cancel), 'focus outside is pulled back in');

// Cancel: no request, focus back on the trigger.
focused = null;
cancel.fire('click');
assert.ok(!isOpen(), 'Cancel closes');
assert.strictEqual(r.issued(), 0, 'Cancel issues nothing');
assert.strictEqual(focused, del, 'focus back on the trigger');
assert.ok(!body.classList.contains('dialog-open'));
assert.ok(!topbar.inert && !main.inert, 'inert lifted on close');

// Escape: no request.
r = ask(del, 'Delete this service?');
e = key('Escape', cancel);
assert.ok(e.defaultPrevented, 'Escape is handled');
assert.ok(!isOpen() && r.issued() === 0, 'Escape cancels');

// A click on the scrim cancels; a click inside the card does not.
r = ask(del, 'Delete this service?');
root.fire('mousedown', { target: text });
root.fire('click', { target: text });
assert.ok(isOpen(), 'click inside the card keeps it open');
root.fire('mousedown', { target: text });
root.fire('click', { target: root });
assert.ok(isOpen(), 'press in the card, release on the scrim: stays open');
root.fire('mousedown', { target: root });
root.fire('click', { target: root });
assert.ok(!isOpen() && r.issued() === 0, 'scrim click cancels');

// Confirm button: the request is issued once, even on a double click.
r = ask(del, 'Delete this service?');
ok.fire('click');
ok.fire('click');
assert.ok(!isOpen(), 'confirm closes');
assert.strictEqual(r.issued(), 1, 'confirm issues the request once');

// Enter presses the focused button: the browser clicks it; the dialog adds
// nothing of its own. On Cancel (where focus starts) nothing is issued.
r = ask(del, 'Delete this service?');
e = key('Enter', cancel);
assert.ok(!e.defaultPrevented, 'Enter is left to the focused button');
assert.ok(isOpen() && r.issued() === 0, 'Enter itself never confirms');
cancel.fire('click'); // what the browser does for Enter on Cancel
assert.strictEqual(r.issued(), 0, 'Enter on Cancel issues nothing');
r = ask(del, 'Delete this service?');
document.activeElement = ok;
key('Enter', ok);
ok.fire('click'); // Enter on the confirm button
assert.strictEqual(r.issued(), 1, 'Enter on the confirm button issues once');
// Holding Enter on a delete button: the repeats must not press anything in the dialog.
r = ask(del, 'Delete this service?');
e = key('Enter', cancel, { repeat: true });
assert.ok(e.defaultPrevented, 'repeated Enter swallowed');
document.activeElement = ok;
e = key('Enter', ok, { repeat: true });
assert.ok(e.defaultPrevented && isOpen() && r.issued() === 0, 'repeat on confirm ignored too');
cancel.fire('click');

// Keys do nothing once the dialog is closed.
e = key('Enter', body, { repeat: true });
assert.ok(!e.defaultPrevented, 'closed dialog leaves Enter alone');

// A detached trigger is not focused.
const gone = mk('button', {});
r = ask(gone, 'Delete this widget?');
gone.connected = false;
focused = null;
cancel.fire('click');
assert.strictEqual(focused, null, 'detached trigger not focused');

// Derived titles and verbs.
r = ask(mk('button'), 'Delete group and everything in it?');
assert.strictEqual(title.textContent, 'Delete?');
assert.strictEqual(ok.textContent, 'Delete');
assert.ok(ok.classList.contains('btn-danger'));
cancel.fire('click');
const form = mk('form');
r = ask(form, 'Restore services.yaml to before this change? The current version is backed up first.');
assert.strictEqual(ok.textContent, 'Restore');
assert.ok(ok.classList.contains('btn-primary') && !ok.classList.contains('btn-danger'), 'restore is not danger');
cancel.fire('click');
r = ask(mk('button'), 'Replace the file?');
assert.strictEqual(ok.textContent, 'Restore');
cancel.fire('click');
r = ask(mk('button'), 'Really?');
assert.strictEqual(title.textContent, 'Are you sure?');
assert.strictEqual(ok.textContent, 'Continue');
assert.ok(ok.classList.contains('btn-primary'));
cancel.fire('click');
// data-confirm-body names the item.
r = ask(mk('button', { 'data-confirm-title': 'Delete service?', 'data-confirm-verb': 'Delete', 'data-confirm-body': '\u201cPi-hole\u201d will be removed.' }), 'Delete this service?');
assert.strictEqual(text.textContent, '\u201cPi-hole\u201d will be removed.', 'body from data-confirm-body');
cancel.fire('click');
// Attributes win over the message.
r = ask(mk('form', { 'data-confirm-title': 'Restore this version?', 'data-confirm-verb': 'Restore' }), 'Restore the original?');
assert.strictEqual(title.textContent, 'Restore this version?');
assert.strictEqual(ok.textContent, 'Restore');
assert.ok(!ok.classList.contains('btn-danger'));
ok.fire('click');
assert.strictEqual(r.issued(), 1);

// ---- Discard changes? on the drawer ------------------------------------------
const trigger = mk('button');
function openPanel() {
  fireBody('htmx:beforeRequest', { detail: { elt: trigger, target: panel } });
  panel.innerHTML = '<form class="edit-form">…</form>';
  panelForm = mk('form');
  fireBody('htmx:afterSwap', { detail: { target: panel } });
}
const field = () => {
  const f = mk('input');
  f.closest = (s) => (s === '#panel form' ? panelForm : null);
  return f;
};
const drawerOpen = () => panel.innerHTML !== '';

// Clean: Escape closes at once.
openPanel();
assert.ok(topbar.inert && oldBoard.inert, 'page behind the drawer is inert');
assert.ok(!panel.inert && !main.inert && !layout.inert && !toasts.inert, 'drawer, its ancestors and toasts stay usable');
assert.ok(!body.children.find((c) => c.className === 'drawer-backdrop').inert, 'backdrop clickable');
key('Escape', body);
assert.ok(!drawerOpen() && !isOpen(), 'clean drawer closes without asking');
assert.ok(!topbar.inert && !oldBoard.inert, 'inert lifted when the drawer closes');

// An edit marks the panel form dirty; Escape asks first.
openPanel();
fireBody('input', { target: field() });
assert.ok(panelForm.classList.contains('dirty'), 'panel form marked dirty');
const inField = field();
document.activeElement = inField;
key('Escape', inField);
assert.ok(drawerOpen(), 'dirty drawer stays open');
assert.ok(isOpen(), 'discard dialog open');
assert.strictEqual(title.textContent, 'Discard changes?');
assert.strictEqual(text.textContent, "Your edits to this panel haven't been saved.");
assert.ok(main.inert && !root.inert, 'over the drawer, the drawer too is inert');
assert.strictEqual(cancel.textContent, 'Keep editing');
assert.strictEqual(ok.textContent, 'Discard');
assert.ok(ok.classList.contains('btn-danger'), 'Discard is danger');
// Escape on the dialog keeps editing; it must not reach the drawer.
focused = null;
key('Escape', cancel);
assert.ok(!isOpen() && drawerOpen(), 'Escape = keep editing');
assert.ok(!main.inert && !panel.inert && topbar.inert, 'back to the drawer: only the page is inert');
assert.strictEqual(focused, inField, 'focus back in the field');

// Keep editing via the button.
key('Escape', inField);
cancel.fire('click');
assert.ok(drawerOpen(), 'Keep editing keeps the drawer');

// The close button and the backdrop ask too; Discard closes.
const closeBtn = mk('button');
closeBtn.closest = (s) => (s === '.close-panel' ? closeBtn : null);
fireBody('click', { target: closeBtn });
assert.ok(isOpen() && drawerOpen(), 'close button asks');
focused = null;
trigger.connected = true;
ok.fire('click');
assert.ok(!isOpen() && !drawerOpen(), 'Discard closes the drawer');
assert.strictEqual(focused, trigger, 'focus back on what opened the drawer');
assert.ok(!body.classList.contains('drawer-open'));

openPanel();
fireBody('change', { target: field() });
const backdrop = body.children.find((c) => c.className === 'drawer-backdrop');
backdrop.fire('click');
assert.ok(isOpen() && drawerOpen(), 'backdrop click asks');
ok.fire('click');
assert.ok(!drawerOpen());

// A successful save closes without asking (HX-Trigger closePanel).
openPanel();
fireBody('input', { target: field() });
fireBody('closePanel', {});
flush();
assert.ok(!drawerOpen() && !isOpen(), 'save closes without asking');

// Escape inside a select or a datalist input is left to the control.
openPanel();
const sel = mk('select');
sel.matches = (s) => s.split(',').map((x) => x.trim()).includes('select');
key('Escape', sel);
assert.ok(drawerOpen() && !isOpen(), 'Escape in a select does not close');
const listInput = mk('input');
listInput.matches = (s) => s.split(',').map((x) => x.trim()).includes('input[list]');
key('Escape', listInput);
assert.ok(drawerOpen() && !isOpen(), 'Escape in a datalist input does not close');
key('Escape', body);
assert.ok(!drawerOpen(), 'Escape elsewhere closes');

// After a save replaced #board, focus goes to #board.
const board = mk('div');
ids.board = board;
openPanel();
trigger.connected = false;
focused = null;
fireBody('closePanel', {});
flush();
assert.strictEqual(focused, board, 'focus on the new board');
assert.strictEqual(board.getAttribute('tabindex'), '-1');

// ---- focus after a confirmed delete --------------------------------------------
ids.board = undefined;
function listWith(n, parent) {
  const ul = mk('ul', { 'data-parent': parent });
  ul.tagName = 'UL';
  const items = [];
  for (let i = 0; i < n; i++) {
    const li = mk('li');
    li.matches = (s) => s === '.item, .group';
    const btn = mk('button', { 'hx-post': '/items/delete' });
    btn.classList.add('danger');
    btn.closest = (s) => (s === '.item, .group' ? li : null);
    li.btn = btn;
    li.querySelector = (s) => (s === 'button.danger[hx-post="/items/delete"]' ? btn : null);
    items.push(li);
  }
  kids(ul, items);
  return ul;
}
const before = listWith(3, '0');
const trig = before.children[1].btn;
const newBoard = mk('div');
let newList = listWith(2, '0');
newBoard.querySelector = (s) => (s === 'UL[data-parent="0"]' ? newList : null);
r = ask(trig, 'Delete this service?');
ok.fire('click');
assert.strictEqual(r.issued(), 1);
// htmx swaps the board: the trigger is gone.
trig.connected = false;
ids.board = newBoard;
focused = null;
fireBody('htmx:afterSettle', { detail: { elt: trig } });
assert.strictEqual(focused, newList.children[1].btn, 'focus on the same button of the row that took its place');
// The last row deleted: the one before it.
const t2 = listWith(2, '0');
r = ask(t2.children[1].btn, 'Delete this service?');
ok.fire('click');
t2.children[1].btn.connected = false;
newList = listWith(1, '0');
focused = null;
fireBody('htmx:afterSettle', { detail: {} });
assert.strictEqual(focused, newList.children[0].btn, 'last row: the previous one');
// Nothing left in the list: the board.
const t3 = listWith(1, '0');
r = ask(t3.children[0].btn, 'Delete this service?');
ok.fire('click');
t3.children[0].btn.connected = false;
newList = listWith(0, '0');
focused = null;
fireBody('htmx:afterSettle', { detail: {} });
assert.strictEqual(focused, newBoard, 'empty list: the board');
assert.strictEqual(newBoard.getAttribute('tabindex'), '-1');
// A later swap with no confirmed delete pending moves nothing.
focused = null;
fireBody('htmx:afterSettle', { detail: {} });
assert.strictEqual(focused, null, 'only once');
// A failed delete keeps focus where it is (the trigger is still there).
const t4 = listWith(2, '0');
r = ask(t4.children[0].btn, 'Delete this service?');
ok.fire('click');
fireBody('htmx:afterRequest', { detail: { successful: false, elt: t4.children[0].btn } });
focused = null;
fireBody('htmx:afterSettle', { detail: {} });
assert.strictEqual(focused, null, 'failed request: no focus move');
// Rows hidden by the tab filter don't count, before or after the swap.
{
  const old = listWith(4, '0');
  old.children[0].classList.add('hidden');
  old.children[2].classList.add('hidden');
  const tr = old.children[3].btn; // visible index 1 of 2
  r = ask(tr, 'Delete this service?');
  ok.fire('click');
  tr.connected = false;
  newList = listWith(3, '0');
  newList.children[0].classList.add('hidden');
  newList.children[2].classList.add('hidden');
  focused = null;
  fireBody('htmx:afterSettle', { detail: {} });
  assert.strictEqual(focused, newList.children[1].btn, 'hidden rows are skipped: the one visible row left');
  // Everything left is hidden: the board.
  const old2 = listWith(2, '0');
  r = ask(old2.children[1].btn, 'Delete this service?');
  ok.fire('click');
  old2.children[1].btn.connected = false;
  newList = listWith(2, '0');
  newList.children[0].classList.add('hidden');
  newList.children[1].classList.add('hidden');
  focused = null;
  fireBody('htmx:afterSettle', { detail: {} });
  assert.strictEqual(focused, newBoard, 'all rows hidden: the board');
}
console.log('confirm ok');
