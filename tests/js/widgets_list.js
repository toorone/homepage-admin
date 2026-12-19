// Run: node tests/js/widgets_list.js
// The flat widgets list: no .groups container and no reorder URL, one ul.items.
const fs = require('fs');
const assert = require('assert');
const created = [];
const posts = [];
let ready = null;
const itemsEl = { dataset: { parent: '' } };
global.window = {};
global.document = {
  body: { addEventListener() {} },
  addEventListener: (n, f) => { if (n === 'DOMContentLoaded') ready = f; },
  getElementById: (id) => (id === 'board' ? { dataset: { urlMove: '/widgets/move', hashWidgets: 'abc' } } : null),
  querySelector: () => null,
  querySelectorAll: (s) => (s === '#board ul.items' ? [itemsEl] : []),
};
global.Sortable = { create: (el, opts) => { created.push({ el, opts }); return {}; } };
global.htmx = { ajax: (verb, url, o) => posts.push({ verb, url, values: o.values }) };
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
ready();

assert.strictEqual(created.length, 1, 'only the item list becomes sortable');
const opts = created[0].opts;
assert.strictEqual(opts.draggable, '.item');
assert.strictEqual(opts.handle, '.handle');
opts.onEnd({ from: itemsEl, to: itemsEl, oldIndex: 1, newIndex: 1, item: { dataset: { path: '1' } } });
assert.deepStrictEqual(posts, [], 'a drop where it started posts nothing');
opts.onEnd({ from: itemsEl, to: itemsEl, oldIndex: 3, newIndex: 0, item: { dataset: { path: '3' } } });
assert.deepStrictEqual(posts, [{ verb: 'POST', url: '/widgets/move', values: { from: '3', to_parent: '', to_index: '0' } }]);
console.log('widgets list ok');
