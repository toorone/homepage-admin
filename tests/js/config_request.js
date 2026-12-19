// Run: node tests/js/config_request.js
// Loads assets/app.js against a minimal fake DOM and checks the hash injection.
const fs = require('fs');
const assert = require('assert');
const handlers = {};
const board = { dataset: { hashServices: 'NEW_S', hashSettings: 'NEW_T' } };
global.window = {};
global.document = {
  body: { addEventListener: (n, f) => { (handlers[n] = handlers[n] || []).push(f); } },
  addEventListener() {},
  getElementById: (id) => (id === 'board' ? board : null),
};
global.htmx = {};
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
// The request carries a real FormData; `parameters` is a Proxy over the values
// (htmx's has no `has` trap), so the handler must go through `formData`.
const run = (fd, verb) => {
  const params = {};
  const formData = new FormData();
  fd.forEach((k) => formData.append(k, 'x'));
  const parameters = new Proxy(params, {});
  const e = { detail: { verb, formData, parameters } };
  handlers['htmx:configRequest'].forEach((h) => h(e));
  return params;
};
assert.deepStrictEqual(run([], 'post'), { hash_services: 'NEW_S', hash_settings: 'NEW_T' }, 'board post gets hashes');
assert.deepStrictEqual(run(['hash_services', 'hash_settings'], 'post'), {}, 'panel keeps its own hashes');
assert.deepStrictEqual(run([], 'get'), {}, 'GET untouched');
console.log('config_request ok');
