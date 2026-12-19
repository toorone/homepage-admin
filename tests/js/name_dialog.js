// Run: node tests/js/name_dialog.js
// The add buttons open #name-dialog instead of window.prompt. Create stays
// disabled for a blank name; Enter or Create posts once; a failure (422 with a
// plain-text body) keeps the dialog open with the server's message and shows no
// error toast; success closes it and puts focus back; Escape and Cancel close
// without posting.
const fs = require('fs');
const assert = require('assert');

const bodyHandlers = {};
const docHandlers = {};
let ready = null;
let focused = null;

function classes() {
  const set = new Set();
  return {
    add: (c) => set.add(c),
    remove: (c) => set.delete(c),
    contains: (c) => set.has(c),
    toggle: (c, on) => { if (on === undefined) on = !set.has(c); if (on) set.add(c); else set.delete(c); return on; },
  };
}
function mk(tag, attrs) {
  const el = { tag, listeners: {}, className: '', dataset: {}, children: [], classList: classes(), attrs: Object.assign({}, attrs || {}), connected: true, hidden: false, textContent: '', value: '', disabled: false };
  el.addEventListener = (n, f) => { (el.listeners[n] = el.listeners[n] || []).push(f); };
  el.fire = (n, e) => {
    const ev = Object.assign({ target: el, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } }, e || {});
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
  el.focus = () => { focused = el; document.activeElement = el; };
  el.querySelector = () => null;
  el.querySelectorAll = () => [];
  return el;
}

const root = mk('div', { id: 'name-dialog' });
root.hidden = true;
const title = mk('h2');
const input = mk('input');
const err = mk('p');
err.hidden = true;
const cancel = mk('button');
const ok = mk('button');
ok.disabled = true;
const ids = { 'name-dialog': root, 'name-title': title, 'name-input': input, 'name-error': err, 'name-cancel': cancel, 'name-ok': ok };
const board = mk('div');
board.dataset.urlNewItem = '/items/new';
board.dataset.urlNewGroup = '/groups/new';
ids.board = board;
ids.toasts = mk('div');
const body = mk('body');
body.addEventListener = (n, f) => { (bodyHandlers[n] = bodyHandlers[n] || []).push(f); };
body.contains = (x) => !!(x && x.connected);
const main = mk('main');
const kids = (p, cs) => { p.children = cs; cs.forEach((c) => { c.parentElement = p; }); };
kids(body, [main, ids.toasts, root]);

let prompted = 0;
global.window = { addEventListener() {}, prompt: () => { prompted++; return 'x'; } };
global.document = {
  body,
  activeElement: body,
  addEventListener: (n, f) => { if (n === 'DOMContentLoaded') ready = f; else (docHandlers[n] = docHandlers[n] || []).push(f); },
  getElementById: (id) => ids[id] || null,
  createElement: (t) => mk(t),
  querySelector: () => null,
  querySelectorAll: () => [],
};
const posts = [];
global.htmx = { ajax: (verb, url, o) => posts.push({ verb, url, values: o.values }) };
global.setTimeout = () => 1;
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
ready();

const fireBody = (n, e) => (bodyHandlers[n] || []).forEach((h) => h(e));
// htmx announces the request's xhr in beforeRequest, then reuses it in later events.
let xhr = null;
const sent = () => { xhr = { status: 0, getResponseHeader: () => '{"toast":{}}' }; fireBody('htmx:beforeRequest', { detail: { xhr } }); return xhr; };
const key = (k, extra) => {
  const e = Object.assign({ key: k, target: document.activeElement, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; }, stopPropagation() {} }, extra || {});
  (docHandlers.keydown || []).forEach((h) => h(e));
  return e;
};
const type = (v) => { input.value = v; input.fire('input'); };
const isOpen = () => !root.hidden;
// Count toasts through the page's own handler: error toasts append a child.
const errorToasts = () => ids.toasts.children.filter((c) => c.className === 'toast error').length;

function click(act, parent, ttl) {
  const b = mk('button', {});
  b.dataset = { act, parent, title: ttl };
  document.activeElement = b;
  (bodyHandlers.click || []).forEach((h) => h({ target: { closest: (s) => (s === 'button[data-act]' ? b : null) } }));
  return b;
}

// Opens with the button's title, empty focused input, Create disabled.
const trigger = click('new-group', '0', 'New subgroup in \u201cMedia\u201d');
assert.ok(isOpen(), 'dialog open');
assert.strictEqual(title.textContent, 'New subgroup in \u201cMedia\u201d');
assert.strictEqual(input.value, '');
assert.strictEqual(focused, input, 'input focused');
assert.ok(ok.disabled, 'Create disabled when empty');
assert.ok(body.classList.contains('dialog-open'));
assert.ok(main.inert && !root.inert && !ids.toasts.inert, 'page behind is inert');
assert.strictEqual(prompted, 0, 'window.prompt never used');

type('  ');
assert.ok(ok.disabled, 'blank stays disabled');
let e = key('Enter');
assert.strictEqual(posts.length, 0, 'Enter on a blank name posts nothing');
type('Media');
assert.ok(!ok.disabled, 'Create enabled');

// Tab stays inside.
document.activeElement = input;
e = key('Tab');
assert.ok(e.defaultPrevented && focused === cancel, 'Tab: input -> Cancel');
document.activeElement = ok;
e = key('Tab');
assert.ok(focused === input, 'Tab wraps to the input');
document.activeElement = input;
e = key('Tab', { shiftKey: true });
assert.ok(focused === ok, 'Shift+Tab wraps back to Create');
document.activeElement = input;

// Enter posts once; a second Enter while pending posts nothing.
e = key('Enter');
assert.ok(e.defaultPrevented);
key('Enter');
ok.fire('click');
assert.strictEqual(posts.length, 1, 'posted once');
assert.deepStrictEqual(posts[0], { verb: 'POST', url: '/groups/new', values: { parent: '0', name: 'Media' } });
assert.ok(ok.disabled, 'Create disabled while pending');
sent();

// 422: stays open with the message, no error toast, input refocused.
const message = 'A group called \u201cMedia\u201d already exists';
fireBody('toast', { detail: { kind: 'error', msg: message } }); // HX-Trigger arrives first
fireBody('htmx:responseError', { detail: { xhr: Object.assign(xhr, { status: 422, responseText: message }) } });
fireBody('htmx:afterRequest', { detail: { xhr, successful: false } });
assert.ok(isOpen(), 'dialog stays open');
assert.strictEqual(err.textContent, message);
assert.ok(!err.hidden, 'message shown');
assert.strictEqual(errorToasts(), 0, 'no error toast');
assert.strictEqual(focused, input);
assert.ok(!ok.disabled, 'can try again');
assert.strictEqual(input.getAttribute('aria-invalid'), 'true');
// Typing clears the message.
type('Media 2');
assert.ok(err.hidden && err.textContent === '', 'message cleared on typing');
assert.strictEqual(input.getAttribute('aria-invalid'), null);
key('Enter');
assert.strictEqual(posts.length, 2, 'retry posts again');
assert.strictEqual(posts[1].values.name, 'Media 2');
sent();

// 200: closes, focus back on the trigger.
fireBody('htmx:afterRequest', { detail: { xhr, successful: true } });
assert.ok(!isOpen(), 'closed on success');
assert.strictEqual(focused, trigger, 'focus back on the trigger');
assert.ok(!body.classList.contains('dialog-open'));
assert.ok(!main.inert, 'inert lifted');
// Error toasts outside the dialog's request still show.
fireBody('toast', { detail: { kind: 'error', msg: 'Other' } });
assert.strictEqual(errorToasts(), 1, 'other error toasts still show');

// A service uses the item endpoint; Cancel and Escape post nothing.
click('new-service', '0.1', 'New service in \u201cMedia\u201d');
type('Plex');
cancel.fire('click');
assert.ok(!isOpen() && posts.length === 2, 'Cancel closes without posting');
click('new-service', '0.1', 'New service in \u201cMedia\u201d');
assert.strictEqual(input.value, '', 'reopens empty');
type('Plex');
e = key('Escape');
assert.ok(e.defaultPrevented && !isOpen() && posts.length === 2, 'Escape closes without posting');
click('new-service', '0.1', 'New service in \u201cMedia\u201d');
type('Plex');
ok.fire('click');
sent();
assert.deepStrictEqual(posts[2], { verb: 'POST', url: '/items/new', values: { parent: '0.1', name: 'Plex' } });
fireBody('htmx:sendError', { detail: { xhr } });
assert.ok(isOpen() && err.textContent === 'Could not reach the server.', 'network failure is shown in the dialog');
key('Escape');

// Cancel while pending: a later failure shows its error toast as usual.
let before = errorToasts();
click('new-group', '', 'New group');
type('Late');
ok.fire('click');
const oldXhr = sent();
cancel.fire('click');
assert.ok(!isOpen());
fireBody('toast', { detail: { kind: 'error', msg: 'Late failure' } });
fireBody('htmx:responseError', { detail: { xhr: Object.assign(oldXhr, { status: 422, responseText: 'Late failure' }) } });
assert.strictEqual(errorToasts(), before + 1, 'error toast shown after the dialog was dismissed');

// Reopen and submit while the old request is pending: the old answer leaves the new dialog alone.
click('new-group', '', 'New group');
type('First');
ok.fire('click');
const xhrA = sent();
cancel.fire('click');
click('new-group', '', 'New group');
type('Second');
ok.fire('click');
const xhrB = sent();
fireBody('htmx:afterRequest', { detail: { xhr: xhrA, successful: true } });
assert.ok(isOpen() && ok.disabled, 'old response does not close or resolve the new dialog');
fireBody('htmx:responseError', { detail: { xhr: Object.assign(xhrA, { status: 422, responseText: 'old' }) } });
assert.strictEqual(err.textContent, '', 'old error not shown in the new dialog');
fireBody('htmx:afterRequest', { detail: { xhr: xhrB, successful: true } });
assert.ok(!isOpen(), 'its own response closes it');

// A conflict (reload toast) while pending closes the dialog and shows the toast.
before = errorToasts();
click('new-group', '', 'New group');
type('Conf');
ok.fire('click');
sent();
fireBody('toast', { detail: { kind: 'error', msg: 'Changed elsewhere', reload: true } });
assert.ok(!isOpen(), 'conflict closes the dialog');
assert.strictEqual(errorToasts(), before + 1, 'conflict toast shown');

// Enter during IME composition is not a submit.
click('new-group', '', 'New group');
type('Ime');
const n = posts.length;
key('Enter', { isComposing: true });
assert.strictEqual(posts.length, n, 'composing Enter posts nothing');
key('Escape');

// No endpoint: no dialog.
delete board.dataset.urlNewGroup;
click('new-group', '', 'New group');
assert.ok(!isOpen(), 'no endpoint: no dialog');
console.log('name dialog ok');
