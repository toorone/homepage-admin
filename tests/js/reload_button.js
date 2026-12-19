// Run: node tests/js/reload_button.js
// The toast's Reload button refetches the board when there is one with a
// refresh URL, and reloads the whole page otherwise (Settings, Docker, Files).
const fs = require('fs');
const assert = require('assert');

function run(board) {
  const handlers = {};
  const ajax = [];
  let reloads = 0;
  const toasts = { children: [], appendChild(c) { this.children.push(c); } };
  const mk = () => {
    const el = { children: [], listeners: {}, className: '', dataset: {} };
    el.appendChild = (c) => el.children.push(c);
    el.addEventListener = (n, f) => { el.listeners[n] = f; };
    el.remove = () => {};
    return el;
  };
  global.window = { location: { reload: () => { reloads++; } } };
  global.document = {
    body: { addEventListener: (n, f) => { handlers[n] = f; } },
    addEventListener() {},
    getElementById: (id) => (id === 'board' ? board : id === 'toasts' ? toasts : id === 'panel' ? null : null),
    createElement: mk,
  };
  global.location = global.window.location;
  global.htmx = { ajax: (...a) => ajax.push(a) };
  global.setTimeout = () => 0;
  new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
  handlers.toast({ detail: { kind: 'error', msg: 'Changed elsewhere', reload: true } });
  const el = toasts.children[0];
  const btn = el.children.find((c) => c.textContent === 'Reload');
  btn.listeners.click();
  return { ajax, reloads };
}

let r = run({ dataset: { urlRefresh: '/services/board' } });
assert.deepStrictEqual(r.ajax, [['GET', '/services/board', { target: '#board', swap: 'outerHTML' }]]);
assert.strictEqual(r.reloads, 0);

r = run(null);
assert.strictEqual(r.ajax.length, 0, 'no board: no htmx fetch');
assert.strictEqual(r.reloads, 1, 'no board: full reload');

r = run({ dataset: {} });
assert.strictEqual(r.ajax.length, 0, 'board without refresh url: no htmx fetch');
assert.strictEqual(r.reloads, 1, 'board without refresh url: full reload');
console.log('reload_button ok');
