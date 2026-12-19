// Run: node tests/js/list_field.js
// List fields of the widget forms: the hidden input keeps the server's JSON
// until a row is edited, added or removed; then it holds the rows' texts as a
// JSON array and an input event marks the form dirty. Enter adds a row below,
// Backspace in an empty row removes it, focus follows.
const fs = require('fs');
const assert = require('assert');

// ---- a small DOM: enough HTML, selectors and events for these rows ----------
const VOID = new Set(['input', 'br', 'img', 'meta', 'link', 'hr']);
let focused = null;
class El {
  constructor(tag) {
    this.tagName = tag; this.attrs = {}; this.children = []; this.parentNode = null;
    this.listeners = {}; this._value = null; this.text = '';
    if (tag === 'template') this.content = new El('#fragment');
  }
  get classList() {
    const el = this;
    const list = () => (el.attrs.class || '').split(/\s+/).filter(Boolean);
    return {
      contains: (c) => list().includes(c),
      add: (c) => { if (!list().includes(c)) el.attrs.class = list().concat(c).join(' '); },
      remove: (c) => { el.attrs.class = list().filter((x) => x !== c).join(' '); },
    };
  }
  get hidden() { return 'hidden' in this.attrs; }
  set hidden(v) { if (v) this.attrs.hidden = ''; else delete this.attrs.hidden; }
  get value() {
    if (this._value !== null) return this._value;
    return this.tagName === 'textarea' ? this.text : (this.attrs.value || '');
  }
  set value(v) { this._value = String(v); }
  get dataset() {
    const el = this;
    return new Proxy({}, { get: (_, k) => el.attrs['data-' + String(k).replace(/[A-Z]/g, (c) => '-' + c.toLowerCase())] });
  }
  getAttribute(k) { return k in this.attrs ? this.attrs[k] : null; }
  setAttribute(k, v) { this.attrs[k] = String(v); }
  removeAttribute(k) { delete this.attrs[k]; }
  hasAttribute(k) { return k in this.attrs; }
  addEventListener(n, f) { (this.listeners[n] = this.listeners[n] || []).push(f); }
  dispatchEvent(ev) {
    ev.target = ev.target || this;
    for (let n = this; n; n = n.parentNode) (n.listeners[ev.type] || []).forEach((f) => f(ev));
    return !ev.defaultPrevented;
  }
  click() { this.dispatchEvent(new Event('click', { bubbles: true })); }
  focus() { focused = this; }
  insertBefore(c, ref) {
    const kids = c.tagName === "#fragment" ? c.children.slice() : [c];
    kids.forEach((k) => { if (k.parentNode) k.remove(); k.parentNode = this; this.children.splice(this.children.indexOf(ref), 0, k); });
    return c;
  }
  appendChild(c) {
    const kids = c.tagName === '#fragment' ? c.children.slice() : [c];
    kids.forEach((k) => { if (k.parentNode) k.remove(); k.parentNode = this; this.children.push(k); });
    return c;
  }
  remove() {
    const p = this.parentNode;
    if (p) { p.children.splice(p.children.indexOf(this), 1); this.parentNode = null; }
  }
  get nextElementSibling() { const s = this.parentNode && this.parentNode.children; return s ? s[s.indexOf(this) + 1] || null : null; }
  get previousElementSibling() { const s = this.parentNode && this.parentNode.children; return s ? s[s.indexOf(this) - 1] || null : null; }
  cloneNode() {
    const c = new El(this.tagName);
    c.attrs = Object.assign({}, this.attrs); c.text = this.text;
    this.children.forEach((k) => c.appendChild(k.cloneNode(true)));
    if (this.content) this.content.children.forEach((k) => c.content.appendChild(k.cloneNode(true)));
    return c;
  }
  // Compound selectors (tag, .class, [attr], [attr="v"]), descendant
  // combinators and comma lists. Template content is not searched.
  matches(sel) { return sel.split(',').some((s) => matchChain(this, s.trim().split(/\s+/))); }
  closest(sel) { for (let n = this; n && n.tagName !== '#fragment'; n = n.parentNode) if (n.matches && n.matches(sel)) return n; return null; }
  querySelectorAll(sel) {
    const out = [];
    const walk = (n) => n.children.forEach((k) => { if (k.matches(sel)) out.push(k); walk(k); });
    walk(this);
    return out;
  }
  querySelector(sel) { return this.querySelectorAll(sel)[0] || null; }
}
function matchOne(el, s) {
  const re = /^([a-z]*)((?:\.[\w-]+|\[[^\]]+\])*)$/;
  const m = s.match(re);
  if (!m) throw new Error('selector ' + s);
  if (m[1] && el.tagName !== m[1]) return false;
  for (const p of m[2].match(/\.[\w-]+|\[[^\]]+\]/g) || []) {
    if (p[0] === '.') { if (!el.classList.contains(p.slice(1))) return false; continue; }
    const a = p.slice(1, -1).match(/^([\w-]+)(?:=["']?([^"']*)["']?)?$/);
    if (!(a[1] in el.attrs)) return false;
    if (a[2] !== undefined && el.attrs[a[1]] !== a[2]) return false;
  }
  return true;
}
function matchChain(el, parts) {
  if (!matchOne(el, parts[parts.length - 1])) return false;
  if (parts.length === 1) return true;
  for (let n = el.parentNode; n && n.attrs; n = n.parentNode) if (matchChain(n, parts.slice(0, -1))) return true;
  return false;
}
function parse(html, into) {
  const stack = [into];
  const top = () => { const t = stack[stack.length - 1]; return t.content || t; };
  const re = /<\/([a-z]+)>|<([a-z]+)((?:\s+[\w-]+(?:="[^"]*")?)*)\s*>|([^<]+)/g;
  let m;
  while ((m = re.exec(html))) {
    if (m[1]) { stack.pop(); continue; }
    if (m[4]) { if (top().tagName === 'textarea') top().text += m[4]; continue; }
    const el = new El(m[2]);
    for (const a of m[3].matchAll(/([\w-]+)(?:="([^"]*)")?/g)) el.attrs[a[1]] = (a[2] || '').replace(/&quot;/g, '"').replace(/&amp;/g, '&');
    top().appendChild(el);
    if (!VOID.has(m[2])) stack.push(el);
  }
  return into;
}

global.Event = function (type, o) { this.type = type; this.bubbles = !!(o && o.bubbles); this.defaultPrevented = false; this.preventDefault = () => { this.defaultPrevented = true; }; };
const body = new El('body');
global.window = { addEventListener() {} };
global.document = {
  body,
  addEventListener() {},
  getElementById: () => null,
  querySelector: (s) => body.querySelector(s),
  querySelectorAll: (s) => body.querySelectorAll(s),
};
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();

// ---- markup, as _info_fields.html renders it ----------------------------------
const rowHtml = (v) => `<div class="list-row"><input type="text" class="list-item" value="${v}" aria-label="Item of Watchlist"><button type="button" class="icon-btn list-del"></button></div>`;
const form = new El('form');
form.attrs['data-dirty-save'] = '';
body.appendChild(form);
parse('<div class="field list-field" role="group"><span class="field-label">Watchlist</span>' +
  '<input type="hidden" name="f_watchlist" value="[&quot;GME&quot;,&quot;AMC&quot;]" class="list-value">' +
  '<div class="list-rows">' + rowHtml('GME') + rowHtml('AMC') + '</div>' +
  '<template class="list-template">' + rowHtml('') + '</template>' +
  '<button type="button" class="btn list-add"></button></div>', form);

const field = form.querySelector('.list-field');
const hidden = field.querySelector('input.list-value');
const items = () => field.querySelectorAll('.list-rows .list-item');
let inputs = 0;
body.addEventListener('input', (e) => { if (e.target === hidden) inputs++; });
const key = (el, k) => { const ev = new Event('keydown', { bubbles: true }); ev.key = k; el.dispatchEvent(ev); return ev; };

// Untouched: the server's text.
assert.strictEqual(hidden.value, '["GME","AMC"]');

// Typing rewrites the JSON and marks the form dirty.
items()[1].value = 'AMD';
items()[1].dispatchEvent(new Event('input', { bubbles: true }));
assert.deepStrictEqual(JSON.parse(hidden.value), ['GME', 'AMD']);
assert.ok(inputs >= 1, 'input fired on the hidden value');
assert.ok(form.classList.contains('dirty'), 'form marked dirty');

// Add item appends an empty row and focuses it.
field.querySelector('.list-add').click();
assert.strictEqual(items().length, 3);
assert.strictEqual(focused, items()[2]);
items()[2].value = 'NVDA';
items()[2].dispatchEvent(new Event('input', { bubbles: true }));
assert.deepStrictEqual(JSON.parse(hidden.value), ['GME', 'AMD', 'NVDA']);

// Enter inserts a row below the current one, without submitting.
const ev = key(items()[0], 'Enter');
assert.ok(ev.defaultPrevented, 'Enter does not submit the form');
assert.strictEqual(items().length, 4);
assert.strictEqual(focused, items()[1]);
assert.strictEqual(items()[1].value, '');
assert.deepStrictEqual(JSON.parse(hidden.value), ['GME', '', 'AMD', 'NVDA']);

// Backspace in an empty row removes it and focuses the row above.
assert.ok(key(items()[1], 'Backspace').defaultPrevented);
assert.strictEqual(items().length, 3);
assert.strictEqual(focused, items()[0]);
// Backspace in a row with text is left to the browser.
assert.ok(!key(items()[0], 'Backspace').defaultPrevented);
assert.strictEqual(items().length, 3);

// The remove button drops a row; removing the last one focuses Add item.
field.querySelectorAll('.list-del')[1].click();
assert.deepStrictEqual(JSON.parse(hidden.value), ['GME', 'NVDA']);
field.querySelectorAll('.list-del')[0].click();
field.querySelectorAll('.list-del')[0].click();
assert.strictEqual(items().length, 0);
assert.strictEqual(hidden.value, '[]');
assert.strictEqual(focused, field.querySelector('.list-add'));

console.log('list_field: ok');
