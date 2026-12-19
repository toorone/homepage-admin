// Run: node tests/js/tabs.js
// Tab bar behaviour against a minimal fake DOM: filtering, tab drops, tab reorder.
const fs = require('fs');
const assert = require('assert');
const bodyHandlers = {};
const docHandlers = {};
const created = [];
const posts = [];

function el(props) {
  const classes = new Set(props.classes || []);
  const attrs = {};
  return Object.assign({
    dataset: {},
    hidden: false,
    classList: {
      contains: (c) => classes.has(c),
      toggle: (c, on) => { if (on === undefined) on = !classes.has(c); if (on) classes.add(c); else classes.delete(c); return on; },
      add: (c) => classes.add(c),
      remove: (c) => classes.delete(c),
    },
    setAttribute: (k, v) => { attrs[k] = String(v); },
    getAttribute: (k) => (k in attrs ? attrs[k] : null),
    closest: () => null,
  }, props);
}

const all = el({ dataset: { tab: '' }, classes: ['all'] });
const t1 = el({ dataset: { tab: 't1' }, classes: ['tab'] });
const t2 = el({ dataset: { tab: 'My Apps' }, classes: ['tab'] });
let tabButtons = [t1, t2];
const acts1 = el({ dataset: { for: 't1' }, hidden: true });
const acts2 = el({ dataset: { for: 'My Apps' }, hidden: true });
const nav = el({
  querySelectorAll: (s) => {
    if (s === 'button[data-tab]') return [all].concat(tabButtons);
    if (s === 'button.tab') return tabButtons.slice();
    if (s === '.tab-acts') return [acts1, acts2];
    return [];
  },
});
const gA = el({ dataset: { path: '0', name: 'A', tab: 't1' } });
const gB = el({ dataset: { path: '1', name: 'B', tab: 'my apps' } }); // same slug as "My Apps"
const gC = el({ dataset: { path: '2', name: 'C', tab: '' } });
const fD = el({ dataset: { tab: 't1' }, classes: ['found-group'] });
const fE = el({ dataset: { tab: '' }, classes: ['found-group'] });
const found = el({});
const groupsEl = el({ querySelectorAll: () => [gA, gB, gC] });
const board = el({
  dataset: { board: 'services', urlTab: '/groups/tab', urlTabReorder: '/tabs/reorder', urlReorder: '/groups/reorder', hashSettings: 's1' },
  querySelector: (s) => (s === 'nav.tabs' ? nav : s === '.found' ? found : null),
  querySelectorAll: (s) => (s === '.groups > .group, .found-group' ? [gA, gB, gC, fD, fE] : []),
});
let ready = null;
let pointAt = null;
const pointed = [];
global.window = {};
global.document = {
  body: { addEventListener: (n, f) => { (bodyHandlers[n] = bodyHandlers[n] || []).push(f); } },
  addEventListener: (n, f) => { if (n === 'DOMContentLoaded') ready = f; else (docHandlers[n] = docHandlers[n] || []).push(f); },
  getElementById: (id) => (id === 'board' ? board : null),
  querySelector: (s) => (s === '#board .groups' ? groupsEl : s === '#board nav.tabs' ? nav : null),
  querySelectorAll: () => [],
  elementFromPoint: (x, y) => { pointed.push([x, y]); return pointAt; },
};
global.Sortable = { create: (e, opts) => { created.push({ el: e, opts }); return {}; } };
global.htmx = { ajax: (verb, url, o) => posts.push({ verb, url, values: o.values }) };
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();
ready();

const shown = () => [gA, gB, gC, fD, fE].map((g) => !g.classList.contains('hidden'));
const click = (b) => bodyHandlers.click.forEach((h) => h({ target: { closest: (s) => (s === 'nav.tabs button[data-tab]' ? b : null) } }));

// Default: All shows everything; no tab actions.
assert.deepStrictEqual(shown(), [true, true, true, true, true], 'All shows every group');
assert.ok(all.classList.contains('active'));
assert.strictEqual(all.getAttribute('aria-pressed'), 'true');
assert.strictEqual(t1.getAttribute('aria-pressed'), 'false');
assert.ok(acts1.hidden && acts2.hidden, 'no tab actions on All');

// Tab t1: hides only groups on another tab; untabbed groups stay.
click(t1);
assert.deepStrictEqual(shown(), [true, false, true, true, true]);
assert.ok(t1.classList.contains('active') && !all.classList.contains('active'));
assert.strictEqual(t1.getAttribute('aria-pressed'), 'true');
assert.ok(!acts1.hidden && acts2.hidden, 'only the active tab shows its actions');
assert.ok(!found.classList.contains('hidden'));

// Homepage matches tabs by slug: "My Apps" shows the group stored as "my apps".
click(t2);
assert.deepStrictEqual(shown(), [false, true, true, false, true]);
assert.ok(acts1.hidden && !acts2.hidden);

// The found section hides when none of its groups are on the active tab.
fE.dataset.tab = 'other';
click(t2);
assert.ok(found.classList.contains('hidden'), 'found section hides with its groups');
assert.deepStrictEqual(shown().slice(3), [false, false]);
click(t1);
assert.ok(!found.classList.contains('hidden'), 'and returns on a tab that has one');
fE.dataset.tab = '';
click(t2);

// The active tab vanishes (board swap): fall back to All.
tabButtons = [t1];
bodyHandlers['htmx:afterSwap'].forEach((h) => h({ detail: { target: board } }));
assert.strictEqual(window.activeTab, '');
assert.deepStrictEqual(shown(), [true, true, true, true, true], 'vanished tab falls back to All');
assert.ok(all.classList.contains('active'));
tabButtons = [t1, t2];

// Group drops on the tab bar.
const g = created.find((c) => c.el === groupsEl).opts;
const onTab = (btn) => ({ closest: (s) => (s === 'nav.tabs' ? nav : s === 'button[data-tab]' ? btn : null) });
const drop = () => ({ item: gA, oldIndex: 0, newIndex: 0, originalEvent: { clientX: 5, clientY: 5 } });
pointAt = onTab(t1);
g.onEnd(drop());
assert.deepStrictEqual(posts, [], 'drop on its own tab posts nothing');
pointAt = onTab(all);
g.onEnd(drop());
assert.deepStrictEqual(posts, [], 'drop on All posts nothing');
pointAt = onTab(t2);
g.onEnd(drop());
assert.deepStrictEqual(posts, [{ verb: 'POST', url: '/groups/tab', values: { path: '0', tab: 'My Apps' } }]);

// Firefox reports (0,0) on drop: use the last dragover position.
docHandlers.dragover.forEach((h) => h({ clientX: 40, clientY: 70 }));
pointed.length = 0;
g.onEnd({ item: gC, oldIndex: 2, newIndex: 2, originalEvent: { clientX: 0, clientY: 0 } });
assert.deepStrictEqual(pointed, [[40, 70]], 'falls back to the last dragover point');
assert.deepStrictEqual(posts[1], { verb: 'POST', url: '/groups/tab', values: { path: '2', tab: 'My Apps' } });
pointed.length = 0;
g.onEnd({ item: gC, oldIndex: 2, newIndex: 2, originalEvent: {} });
assert.deepStrictEqual(pointed, [[40, 70]], 'missing coordinates fall back too');

// A new drag does not reuse where the last one ended.
g.onStart({});
pointed.length = 0;
g.onEnd({ item: gC, oldIndex: 2, newIndex: 2, originalEvent: { clientX: 0, clientY: 0 } });
assert.deepStrictEqual(pointed, [], 'onStart forgets the last dragover point');

// Tab reorder.
const n = created.find((c) => c.el === nav);
assert.ok(n, 'tab bar is sortable');
assert.strictEqual(n.opts.draggable, 'button.tab');
posts.length = 0;
n.opts.onStart({});
n.opts.onEnd({ oldIndex: 1, newIndex: 1 });
assert.deepStrictEqual(posts, [], 'unchanged tab order posts nothing');
n.opts.onStart({});
tabButtons = [t2, t1];
n.opts.onEnd({ oldIndex: 2, newIndex: 1 });
assert.deepStrictEqual(posts, [{ verb: 'POST', url: '/tabs/reorder', values: { board: 'services', order: ['My Apps', 't1'] } }]);

// A group already on the tab under another spelling of the same slug stays put.
posts.length = 0;
pointAt = onTab(t2);
g.onEnd({ item: gB, oldIndex: 1, newIndex: 1, originalEvent: { clientX: 5, clientY: 5 } });
assert.deepStrictEqual(posts, [], '"my apps" dropped on "My Apps" posts nothing');

// After a new tab or a rename the server names the tab to stay on (HX-Trigger
// `activeTab`, which htmx passes as { value }); the swap then keeps it.
click(t1);
const t3 = el({ dataset: { tab: 'Fresh' }, classes: ['tab'] });
tabButtons = [t1, t2, t3];
assert.ok(bodyHandlers.activeTab, 'listens for activeTab');
bodyHandlers.activeTab.forEach((h) => h({ detail: { value: 'Fresh' } }));
bodyHandlers['htmx:afterSwap'].forEach((h) => h({ detail: { target: board } }));
assert.strictEqual(window.activeTab, 'Fresh');
assert.ok(t3.classList.contains('active') && !t1.classList.contains('active'));
tabButtons = [t1, t2];
console.log('tabs ok');
