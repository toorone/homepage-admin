// Run: node tests/js/toast_undo.js
// A toast with `undo` gets an Undo button that posts the change id to /undo
// through htmx and removes the toast; it stays 10 s, paused while hovered or
// focused. Toasts without `undo` have no button and go after 3 s.
const fs = require('fs');
const assert = require('assert');

function setup(board) {
  const handlers = {};
  const ajax = [];
  const timers = new Map();
  let nextTimer = 1;
  let now = 1000;
  const toasts = { children: [], appendChild(c) { this.children.push(c); c.parent = this; } };
  const mk = (tag) => {
    const el = { tag, children: [], listeners: {}, className: '', dataset: {}, removed: false };
    el.appendChild = (c) => { el.children.push(c); c.parent = el; };
    el.addEventListener = (n, f) => { (el.listeners[n] = el.listeners[n] || []).push(f); };
    el.fire = (n, e) => (el.listeners[n] || []).forEach((f) => f(e || {}));
    el.remove = () => { el.removed = true; };
    el.contains = (x) => { for (let n = x; n; n = n.parent) if (n === el) return true; return false; };
    return el;
  };
  global.window = { location: { reload() {} } };
  global.document = {
    body: { addEventListener: (n, f) => { (handlers[n] = handlers[n] || []).push(f); } },
    addEventListener() {},
    getElementById: (id) => (id === 'board' ? board : id === 'toasts' ? toasts : null),
    createElement: mk,
  };
  global.htmx = { ajax: (...a) => ajax.push(a) };
  global.setTimeout = (f, ms) => { const id = nextTimer++; timers.set(id, { f, ms }); return id; };
  global.clearTimeout = (id) => { timers.delete(id); };
  global.Date = { now: () => now };
  new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
  const show = (t) => { handlers.toast.forEach((h) => h({ detail: t })); return toasts.children[toasts.children.length - 1]; };
  const runTimers = () => { const all = [...timers.values()]; timers.clear(); all.forEach((t) => t.f()); };
  return { show, ajax, timers, runTimers, advance: (ms) => { now += ms; } };
}

const btn = (el, text) => el.children.find((c) => c.tag === 'button' && c.textContent === text);

// No undo: no button, the usual 3 s.
let s = setup({ dataset: {} });
let el = s.show({ kind: 'ok', msg: 'Saved' });
assert.ok(!btn(el, 'Undo'), 'no Undo without undo');
assert.deepStrictEqual([...s.timers.values()].map((t) => t.ms), [3000]);
s.runTimers();
assert.ok(el.removed, 'plain toast goes away');

// Undo: the button posts the change id and the board, and removes the toast.
s = setup({ dataset: {} });
el = s.show({ kind: 'ok', msg: 'Deleted service “Plex”', undo: '20261218T143946.354Z', board: 'services' });
const u = btn(el, 'Undo');
assert.ok(u, 'Undo button');
assert.strictEqual(u.type, 'button');
assert.deepStrictEqual([...s.timers.values()].map((t) => t.ms), [10000], 'stays 10 s');
u.fire('click');
assert.deepStrictEqual(s.ajax, [[
  'POST', '/undo',
  { values: { change: '20261218T143946.354Z', board: 'services' }, target: '#board', swap: 'outerHTML' },
]]);
assert.ok(el.removed, 'clicking Undo removes the toast');

// No board on the page: the server's HX-Refresh does the rest, nothing is swapped.
s = setup(null);
el = s.show({ kind: 'ok', msg: 'Deleted tab “A”', undo: 'X', board: 'services' });
btn(el, 'Undo').fire('click');
assert.deepStrictEqual(s.ajax, [['POST', '/undo', { values: { change: 'X', board: 'services' }, swap: 'none' }]]);

// Hover pauses the timer; leaving resumes it with the time that was left.
s = setup({ dataset: {} });
el = s.show({ kind: 'ok', msg: 'Deleted widget “search”', undo: 'Y', board: 'widgets' });
s.advance(4000);
el.fire('mouseenter');
assert.strictEqual(s.timers.size, 0, 'hover pauses');
s.advance(60000);
assert.ok(!el.removed);
el.fire('mouseleave');
assert.deepStrictEqual([...s.timers.values()].map((t) => t.ms), [6000], 'resumes with what was left');
s.runTimers();
assert.ok(el.removed, 'goes after the rest of its time');

// Focus pauses too, and stays paused while focus moves within the toast.
s = setup({ dataset: {} });
el = s.show({ kind: 'ok', msg: 'Deleted bookmark “GitHub”', undo: 'Z', board: 'bookmarks' });
el.fire('focusin', { target: btn(el, 'Undo') });
assert.strictEqual(s.timers.size, 0, 'focus pauses');
el.fire('focusout', { relatedTarget: btn(el, 'Undo') });
assert.strictEqual(s.timers.size, 0, 'focus still inside: still paused');
// Hovered and focused: leaving with the mouse alone does not resume.
el.fire('mouseenter');
el.fire('mouseleave');
assert.strictEqual(s.timers.size, 0, 'still focused: still paused');
el.fire('focusout', { relatedTarget: null });
assert.strictEqual(s.timers.size, 1, 'focus left: resumes');
console.log('toast_undo ok');
