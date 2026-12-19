// Run: node tests/js/board_urls.js
// The board JS is page-agnostic: hashes and endpoints come from #board data attributes.
const fs = require('fs');
const assert = require('assert');
const handlers = {};
const created = [];
const posts = [];
let ready = null;
let dropTarget = null;
const board = {
  dataset: {
    hashBookmarks: 'b1', hashSettings: 's1',
    urlMove: '/bookmarks/move', urlReorder: '/bookmarks/reorder',
    urlTab: '/bookmarks/groups/tab', urlTabReorder: '/tabs/reorder', board: 'bookmarks',
    urlNewItem: '/bookmarks/new', urlNewGroup: '/bookmarks/groups/new', urlRefresh: '/bookmarks/board',
  },
};
const gA = { dataset: { name: 'A' } };
const gB = { dataset: { name: 'B' } };
const groupsEl = {
  children: [gA, gB],
  querySelectorAll: () => groupsEl.children.slice(),
  removeChild(c) { groupsEl.children = groupsEl.children.filter((x) => x !== c); },
  insertBefore(c, ref) {
    const at = ref ? groupsEl.children.indexOf(ref) : groupsEl.children.length;
    groupsEl.children.splice(at, 0, c);
  },
};
const itemsEl = { dataset: { parent: '0' } };
// A toast container that records what is appended, with elements that remember their parts.
function mk(tag) {
  const e = {
    tag, className: '', textContent: '', type: '', listeners: {}, kids: [], removed: false,
    appendChild(c) { e.kids.push(c); return c; },
    addEventListener(n, f) { e.listeners[n] = f; },
    remove() { e.removed = true; },
  };
  return e;
}
const toasts = mk('div');
const prompts = [];
let promptAnswer = null;
global.window = { prompt: (m) => { prompts.push(m); return promptAnswer; } };
global.document = {
  body: { addEventListener: (n, f) => { (handlers[n] = handlers[n] || []).push(f); } },
  addEventListener: (n, f) => { if (n === 'DOMContentLoaded') ready = f; },
  createElement: mk,
  getElementById: (id) => (id === 'board' ? board : id === 'toasts' ? toasts : id === 'panel' ? { innerHTML: 'open' } : null),
  querySelector: (s) => (s === '#board .groups' ? groupsEl : null),
  querySelectorAll: (s) => (s === '#board ul.items' ? [itemsEl] : []),
  elementFromPoint: () => dropTarget,
};
global.Sortable = { create: (el, opts) => { created.push({ el, opts }); return {}; } };
global.htmx = { ajax: (verb, url, o) => posts.push({ verb, url, values: o.values }) };
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
ready();

// A real FormData and a Proxy for `parameters`, as htmx passes them.
const request = (fields) => {
  const target = {};
  const formData = new FormData();
  fields.forEach((k) => formData.append(k, 'x'));
  handlers['htmx:configRequest'].forEach((h) =>
    h({ detail: { verb: 'post', formData, parameters: new Proxy(target, {}) } }));
  return target;
};
const params = request([]);
assert.deepStrictEqual(params, { hash_bookmarks: 'b1', hash_settings: 's1' }, 'every data-hash-* is sent as hash_*');

const keep = request(['hash_bookmarks']);
assert.deepStrictEqual(keep, { hash_settings: 's1' }, 'a hash already in the form is kept');

const it = created.find((c) => c.el === itemsEl).opts;
it.onEnd({ from: {}, to: { dataset: { parent: '2' } }, item: { dataset: { path: '0.1' } }, oldIndex: 0, newIndex: 1 });
assert.deepStrictEqual(posts[0], { verb: 'POST', url: '/bookmarks/move', values: { from: '0.1', to_parent: '2', to_index: '1' } });

const g = created.find((c) => c.el === groupsEl).opts;
g.onEnd({ item: { dataset: { path: '0' } }, oldIndex: 0, newIndex: 1, originalEvent: { clientX: 1, clientY: 1 } });
assert.strictEqual(posts[1].url, '/bookmarks/reorder');
// Bookmark groups move between tabs through the bookmarks endpoint.
dropTarget = { closest: (s) => (s === 'nav.tabs' ? {} : s === 'button[data-tab]' ? { dataset: { tab: 'Reading' } } : null) };
g.onEnd({ item: { dataset: { path: '1', tab: '' } }, oldIndex: 1, newIndex: 1, originalEvent: { clientX: 1, clientY: 1 } });
assert.deepStrictEqual(posts[2], { verb: 'POST', url: '/bookmarks/groups/tab', values: { path: '1', tab: 'Reading' } });

// Dropping on a tab when the board has no tab endpoint changes nothing: the group goes back.
const urlTab = board.dataset.urlTab;
delete board.dataset.urlTab;
const nPosts = posts.length;
groupsEl.children = [gB, gA]; // Sortable moved A from 0 to 1
g.onEnd({ item: gA, oldIndex: 0, newIndex: 1, originalEvent: { clientX: 1, clientY: 1 } });
assert.strictEqual(posts.length, nPosts, 'no urlTab: no post, and no reorder either');
assert.deepStrictEqual(groupsEl.children, [gA, gB], 'the group is put back where it was');
gA.dataset.tab = '';
board.dataset.urlTab = urlTab;

// Add buttons post to the board's own endpoints.
const click = (b) => handlers.click.forEach((h) => h({ target: { closest: (s) => (s === 'button[data-act]' ? b : null) } }));
promptAnswer = '  New one ';
click({ dataset: { act: 'new-service', parent: '0' } });
assert.deepStrictEqual(posts.pop(), { verb: 'POST', url: '/bookmarks/new', values: { parent: '0', name: 'New one' } });
assert.strictEqual(prompts.pop(), 'Service name');
click({ dataset: { act: 'new-group', parent: '' } });
assert.deepStrictEqual(posts.pop(), { verb: 'POST', url: '/bookmarks/groups/new', values: { parent: '', name: 'New one' } });
assert.strictEqual(prompts.pop(), 'Group name');
promptAnswer = '   ';
click({ dataset: { act: 'new-group', parent: '' } });
assert.strictEqual(posts.length, nPosts, 'a blank name posts nothing');
prompts.length = 0;
// No endpoint: no prompt at all.
const urlNewGroup = board.dataset.urlNewGroup;
delete board.dataset.urlNewGroup;
promptAnswer = 'X';
click({ dataset: { act: 'new-group', parent: '' } });
assert.deepStrictEqual(prompts, [], 'does not ask for a name it cannot use');
assert.strictEqual(posts.length, nPosts);
board.dataset.urlNewGroup = urlNewGroup;

// Toasts: a plain one shows its message; a reload toast refetches the board on Reload.
handlers.toast.forEach((h) => h({ detail: { kind: 'ok', msg: 'Saved' } }));
assert.strictEqual(toasts.kids[0].className, 'toast ok');
assert.strictEqual(toasts.kids[0].kids[0].textContent, 'Saved');
handlers.toast.forEach((h) => h({ detail: { kind: 'error', msg: 'Changed elsewhere', reload: true } }));
const rt = toasts.kids[1];
assert.strictEqual(rt.className, 'toast error');
const reload = rt.kids.find((k) => k.textContent === 'Reload');
reload.listeners.click();
assert.deepStrictEqual(posts.pop(), { verb: 'GET', url: '/bookmarks/board', values: undefined });
assert.ok(rt.removed, 'the toast goes away');
console.log('board_urls ok');
