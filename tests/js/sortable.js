// Run: node tests/js/sortable.js
// Loads assets/app.js against a minimal fake DOM and checks the Sortable setup.
const fs = require('fs');
const assert = require('assert');
const created = [];
const posts = [];
let ready = null;
let dropTarget = null;
const groupsEl = { querySelectorAll: () => [{ dataset: { name: 'A' } }, { dataset: { name: 'B' } }] };
const itemsEl = { dataset: { parent: '0' } };
global.window = {};
global.document = {
  body: { addEventListener() {} },
  addEventListener: (n, f) => { if (n === 'DOMContentLoaded') ready = f; },
  getElementById: (id) => (id === 'board' ? { dataset: { urlReorder: '/groups/reorder', urlTab: '/groups/tab', urlMove: '/services/move' } } : null),
  querySelector: (s) => (s === '#board .groups' ? groupsEl : null),
  querySelectorAll: (s) => (s === '#board ul.items' ? [itemsEl] : []),
  elementFromPoint: () => dropTarget,
};
global.Sortable = { create: (el, opts) => { created.push({ el, opts }); return {}; } };
global.htmx = { ajax: (verb, url, o) => posts.push({ verb, url, values: o.values }) };
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
ready();

const g = created.find((c) => c.el === groupsEl).opts;
const it = created.find((c) => c.el === itemsEl).opts;
assert.strictEqual(it.emptyInsertThreshold, 20, 'item lists accept drops near empty lists');
assert.strictEqual(g.draggable, 'section.group', 'only top-level group sections drag as groups');

const ev = (oldIndex, newIndex) => ({
  item: { dataset: { path: '0' } }, oldIndex, newIndex,
  originalEvent: { clientX: 1, clientY: 1 },
});
g.onEnd(ev(1, 1));
assert.deepStrictEqual(posts, [], 'a group dropped where it started posts nothing');
g.onEnd(ev(0, 1));
assert.strictEqual(posts.length, 1);
assert.strictEqual(posts[0].url, '/groups/reorder');
dropTarget = {
  closest: (s) => (s === 'nav.tabs' ? {} : s === 'button[data-tab]' ? { dataset: { tab: 'Media' } } : null),
};
g.onEnd(ev(1, 1));
assert.strictEqual(posts.length, 2);
assert.deepStrictEqual(posts[1], { verb: 'POST', url: '/groups/tab', values: { path: '0', tab: 'Media' } }, 'drop on a tab still posts');
console.log('sortable ok');
