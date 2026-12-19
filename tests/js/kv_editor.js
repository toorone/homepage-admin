// Run: node tests/js/kv_editor.js
// The field list: the switch and sub-rows write the posted textarea (true/false,
// JSON with typed values); the type toggle converts what it can; untouched rows
// keep their text; Add field focuses the new name box. Every write fires an
// input event so the form is marked dirty.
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

// ---- markup, as _kv_rows.html renders it -------------------------------------
const TYPES = [['auto', 'Auto'], ['string', 'Text'], ['number', 'Number'], ['boolean', 'Yes/No'], ['list', 'List'], ['map', 'Group']];
const radios = (list, cur, label, cls) => `<div class="kv-types${cls}" role="radiogroup" aria-label="${label}">` +
  list.map(([t, l]) => `<button type="button" role="radio" aria-checked="${t === cur}" data-type="${t}" title="${l}" aria-label="${l}" tabindex="${t === cur ? 0 : -1}"></button>`).join('') + '</div>';
const sub = (key, ty, value, isNull) => `<div class="kv-sub"${isNull ? ' data-null' : ''}><input type="text" class="kv-sub-key" value="${key}" aria-label="Item name">` +
  radios(TYPES.slice(1, 4), ty, 'Item type', ' kv-sub-types') +
  `<input type="text" class="kv-sub-value" value="${ty === 'boolean' ? '' : value}" aria-label="Item value"${ty === 'boolean' ? ' hidden' : ''}>` +
  `<button type="button" role="switch" aria-checked="${value === 'true'}" class="switch kv-sub-switch"${ty === 'boolean' ? '' : ' hidden'}></button>` +
  '<button type="button" class="icon-btn kv-sub-del"></button></div>';
const row = (key, ty, shape, value, subs, kind) => `<div class="kv-row kv-card" data-shape="${shape}">` +
  `<input type="hidden" name="extra_orig" value="${key}"><input type="text" class="kv-key" name="extra_key" value="${key}">` +
  radios(TYPES, ty, 'Value type', '') +
  `<input type="hidden" name="extra_type" value="${ty}" class="kv-type-value"><div class="kv-val">` +
  `<textarea class="kv-value${shape === 'yaml' ? ' code' : ''}" name="extra_value"${['bool', 'list', 'map'].includes(shape) ? ' hidden' : ''}>${value}</textarea>` +
  `<button type="button" role="switch" aria-checked="${shape === 'bool' && value === 'true'}" class="switch kv-switch"${shape === 'bool' ? '' : ' hidden'}></button>` +
  `<div class="kv-subs" data-kind="${kind || 'list'}"${shape === 'list' || shape === 'map' ? '' : ' hidden'}><div class="kv-sub-rows">${(subs || []).join('')}</div>` +
  `<template class="kv-sub-template">${sub('', 'string', '')}</template><button type="button" class="kv-sub-add"></button></div></div>` +
  '<button type="button" class="icon-btn kv-del"></button></div>';
const form = new El('form');
form.attrs['data-dirty-save'] = '';
body.appendChild(form);
parse('<div class="kv" data-prefix="extra"><div class="kv-rows">' +
  row('focus', 'boolean', 'bool', 'true') +
  row('format', 'map', 'map', 'dateStyle: short\nhour12: true\nn: 3\nnone: null', [sub('dateStyle', 'string', 'short'), sub('hour12', 'boolean', 'true'), sub('n', 'number', '3'), sub('none', 'string', '', true)], 'map') +
  row('tags', 'list', 'list', '- a\n- b', [sub('', 'string', 'a'), sub('', 'string', 'b')]) +
  row('flag', 'string', 'scalar', 'true') +
  row('nums', 'string', 'scalar', '[1, "x", false]') +
  row('headers', 'map', 'yaml', 'a:\n  b: 1') +
  row('note', 'string', 'scalar', 'Hello') +
  row('items', 'list', 'list', '- a\n- ""\n- b', [sub('', 'string', 'a'), sub('', 'string', ''), sub('', 'string', 'b')]) +
  row('opts', 'map', 'map', 'k: ""\nm: x', [sub('k', 'string', ''), sub('m', 'string', 'x')], 'map') +
  '<div class="kv-row kv-card" data-shape="scalar" data-mode="secret"><input type="hidden" name="extra_orig" value="token"><input type="text" class="kv-key" name="extra_key" value="token">' +
  radios(TYPES, 'string', 'Value type', '') + '<input type="hidden" name="extra_type" value="string" class="kv-type-value"><div class="kv-val"><input type="password" class="kv-value" name="extra_value" value=""></div><button type="button" class="icon-btn kv-del"></button></div>' +
  '</div><template class="kv-template">' + row('', 'auto', 'scalar', '') + '</template><button type="button" class="kv-add"></button></div>', form);

let inputs = 0;
body.addEventListener('input', (e) => { if (e.target.matches('textarea.kv-value')) inputs++; });
const R = (k) => form.querySelectorAll('.kv-row').find((r) => r.querySelector('.kv-key').value === k);
const val = (k) => R(k).querySelector('textarea.kv-value').value;
const ty = (k) => R(k).querySelector('input.kv-type-value').value;
const radio = (k, t) => R(k).querySelector('.kv-types').querySelectorAll('[role=radio]').find((b) => b.getAttribute('data-type') === t);
const untouched = { headers: 'a:\n  b: 1', note: 'Hello' };

// Switch toggles write true/false and mark the form dirty.
const sw = R('focus').querySelector('.kv-switch');
sw.click();
assert.strictEqual(sw.getAttribute('aria-checked'), 'false');
assert.strictEqual(val('focus'), 'false');
assert.strictEqual(inputs, 1, 'input fired');
assert.ok(form.classList.contains('dirty'), 'form marked dirty');
sw.click();
assert.strictEqual(val('focus'), 'true');

// Editing a map sub-row writes JSON with typed values.
const fmt = R('format');
const subs = () => fmt.querySelector('.kv-sub-rows').querySelectorAll('.kv-sub');
subs()[0].querySelector('.kv-sub-value').value = 'long';
subs()[0].querySelector('.kv-sub-value').dispatchEvent(new Event('input', { bubbles: true }));
assert.deepStrictEqual(JSON.parse(val('format')), { dateStyle: 'long', hour12: true, n: 3, none: null });
assert.strictEqual(val('format'), '{"dateStyle":"long","hour12":true,"n":3,"none":null}', 'a stored null left empty stays null');
// A number that does not parse stays text; yes/no switch writes a boolean.
subs()[2].querySelector('.kv-sub-value').value = '3x';
subs()[2].querySelector('.kv-sub-value').dispatchEvent(new Event('input', { bubbles: true }));
subs()[1].querySelector('.kv-sub-switch').click();
assert.deepStrictEqual(JSON.parse(val('format')), { dateStyle: 'long', hour12: false, n: '3x', none: null });
// A sub-row's type change converts its value.
subs()[0].querySelectorAll('[role=radio]')[2].click(); // Yes/No
assert.strictEqual(subs()[0].querySelector('.kv-sub-switch').hidden, false);
assert.strictEqual(subs()[0].querySelector('.kv-sub-value').hidden, true);
assert.deepStrictEqual(JSON.parse(val('format')), { dateStyle: false, hour12: false, n: '3x', none: null });

// Adding and removing sub-rows.
fmt.querySelector('.kv-sub-add').click();
assert.strictEqual(subs().length, 5);
assert.strictEqual(focused, subs()[4].querySelector('.kv-sub-key'), 'a new map item focuses its name');
assert.strictEqual(val('format'), '{"dateStyle":false,"hour12":false,"n":"3x","none":null}', 'an empty item is left out');
subs()[4].querySelector('.kv-sub-key').value = 'extra';
subs()[4].querySelector('.kv-sub-key').dispatchEvent(new Event('input', { bubbles: true }));
assert.deepStrictEqual(JSON.parse(val('format')), { dateStyle: false, hour12: false, n: '3x', none: null, extra: '' });
subs()[0].querySelector('.kv-sub-del').click();
assert.deepStrictEqual(JSON.parse(val('format')), { hour12: false, n: '3x', none: null, extra: '' });
const tags = R('tags');
tags.querySelector('.kv-sub-add').click();
const tagSubs = tags.querySelector('.kv-sub-rows').querySelectorAll('.kv-sub');
assert.strictEqual(focused, tagSubs[2].querySelector('.kv-sub-value'), 'a new list item focuses its value');
tagSubs[2].querySelector('.kv-sub-value').value = 'c';
tagSubs[2].querySelector('.kv-sub-value').dispatchEvent(new Event('input', { bubbles: true }));
tagSubs[0].querySelector('.kv-sub-del').click();
assert.strictEqual(val('tags'), '["b","c"]');
assert.strictEqual(tags.querySelector('.kv-sub-rows').querySelectorAll('.kv-sub').length, 2);

// Type change: text "true" -> Yes/No turns the switch on.
radio('flag', 'boolean').click();
assert.strictEqual(ty('flag'), 'boolean');
assert.strictEqual(R('flag').getAttribute('data-shape'), 'bool');
assert.strictEqual(R('flag').querySelector('.kv-switch').getAttribute('aria-checked'), 'true');
assert.strictEqual(R('flag').querySelector('.kv-switch').hidden, false);
assert.strictEqual(R('flag').querySelector('textarea.kv-value').hidden, true);
assert.strictEqual(val('flag'), 'true');
assert.strictEqual(radio('flag', 'boolean').getAttribute('aria-checked'), 'true');
assert.strictEqual(radio('flag', 'string').getAttribute('aria-checked'), 'false');
assert.strictEqual(radio('flag', 'boolean').getAttribute('tabindex'), '0');
// ... and back to Text keeps "true".
radio('flag', 'string').click();
assert.strictEqual(val('flag'), 'true');
assert.strictEqual(R('flag').querySelector('textarea.kv-value').hidden, false);
// JSON text -> List becomes typed sub-rows.
radio('nums', 'list').click();
const ns = R('nums').querySelector('.kv-sub-rows').querySelectorAll('.kv-sub');
assert.strictEqual(ns.length, 3);
assert.strictEqual(ns[0].querySelector('.kv-sub-value').value, '1');
assert.strictEqual(ns[2].querySelector('.kv-sub-switch').hidden, false);
assert.strictEqual(val('nums'), '[1,"x",false]');
assert.strictEqual(ty('nums'), 'list');
// List -> Group can't convert: starts empty.
radio('nums', 'map').click();
assert.strictEqual(R('nums').querySelector('.kv-sub-rows').querySelectorAll('.kv-sub').length, 0);
assert.strictEqual(R('nums').querySelector('.kv-subs').getAttribute('data-kind'), 'map');
assert.strictEqual(val('nums'), '{}');
// Text keeps its text as a number (the server says if it isn't one); text
// that is not true/false -> Yes/No: switch off.
radio('note', 'number').click();
assert.strictEqual(val('note'), 'Hello');
radio('note', 'boolean').click();
assert.strictEqual(R('note').querySelector('.kv-switch').getAttribute('aria-checked'), 'false');
assert.strictEqual(val('note'), 'false');

// Arrow keys move the choice within the toggle.
const before = ty('flag');
assert.strictEqual(before, 'string');
const kd = new Event('keydown', { bubbles: true });
kd.key = 'ArrowRight';
radio('flag', 'string').dispatchEvent(kd);
assert.ok(kd.defaultPrevented);
assert.strictEqual(ty('flag'), 'number');
assert.strictEqual(focused, radio('flag', 'number'));

// Untouched rows keep their text exactly.
assert.strictEqual(val('headers'), untouched.headers);
assert.strictEqual(R('headers').getAttribute('data-shape'), 'yaml');
// A YAML row switched between list and map keeps its box.
radio('headers', 'list').click();
assert.strictEqual(val('headers'), untouched.headers);
assert.strictEqual(R('headers').querySelector('textarea.kv-value').hidden, false);
// ... and to Text starts empty.
radio('headers', 'string').click();
assert.strictEqual(val('headers'), '');
assert.ok(!R('headers').querySelector('textarea.kv-value').classList.contains('code'));
// ... and back to Group brings the YAML back.
radio('headers', 'map').click();
assert.strictEqual(val('headers'), untouched.headers);
assert.strictEqual(R('headers').getAttribute('data-shape'), 'yaml');
assert.ok(R('headers').querySelector('textarea.kv-value').classList.contains('code'));

// Arrowing through the types and back loses nothing.
const tg = R('tags');
const arrow = (k) => { const e = new Event('keydown', { bubbles: true }); e.key = k; focused.dispatchEvent(e); };
radio('tags', 'list').focus();
arrow('ArrowRight'); // Group: empty
assert.strictEqual(val('tags'), '{}');
arrow('ArrowRight'); // wraps to Auto
assert.strictEqual(ty('tags'), 'auto');
arrow('ArrowLeft');
arrow('ArrowLeft'); // List again
assert.strictEqual(ty('tags'), 'list');
assert.strictEqual(val('tags'), '["b","c"]');
assert.strictEqual(tg.querySelector('.kv-sub-rows').querySelectorAll('.kv-sub').length, 2);

// Stored empty items survive an edit of a sibling; only new empty rows are left out.
const it = R('items').querySelector('.kv-sub-rows').querySelectorAll('.kv-sub');
it[0].querySelector('.kv-sub-value').value = 'a2';
it[0].querySelector('.kv-sub-value').dispatchEvent(new Event('input', { bubbles: true }));
assert.strictEqual(val('items'), '["a2","","b"]');
const op = R('opts').querySelector('.kv-sub-rows').querySelectorAll('.kv-sub');
op[1].querySelector('.kv-sub-value').value = 'y';
op[1].querySelector('.kv-sub-value').dispatchEvent(new Event('input', { bubbles: true }));
assert.strictEqual(val('opts'), '{"k":"","m":"y"}');
R('opts').querySelector('.kv-sub-add').click();
assert.strictEqual(val('opts'), '{"k":"","m":"y"}', 'a new blank item is left out');

// A secret row's toggle changes only the type; the masked box is untouched.
const tok = form.querySelectorAll('.kv-row').find((r) => r.querySelector('.kv-key').value === 'token');
tok.querySelectorAll('[role=radio]').find((b) => b.getAttribute('data-type') === 'number').click();
assert.strictEqual(tok.querySelector('input.kv-type-value').value, 'number');
assert.strictEqual(tok.querySelector('input.kv-value').value, '');
assert.strictEqual(tok.querySelector('input.kv-value').getAttribute('type'), 'password');

// Add field appends a blank Auto row and focuses its name box.
form.querySelector('.kv-add').click();
const rows = form.querySelector('.kv-rows').querySelectorAll('.kv-row');
const last = rows[rows.length - 1];
assert.strictEqual(focused, last.querySelector('.kv-key'));
assert.strictEqual(last.querySelector('input.kv-type-value').value, 'auto');
// The new row's controls work too.
last.querySelectorAll('[role=radio]').find((b) => b.getAttribute('data-type') === 'list').click();
last.querySelector('.kv-sub-add').click();
last.querySelector('.kv-sub-value').value = '5';
last.querySelector('.kv-sub-value').dispatchEvent(new Event('input', { bubbles: true }));
assert.strictEqual(last.querySelector('textarea.kv-value').value, '["5"]');

console.log('kv_editor ok');
