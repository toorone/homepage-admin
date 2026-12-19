// Run: node tests/js/code_textarea.js
// Tab inside textarea[data-code] inserts two spaces; elsewhere it is left alone.
const fs = require('fs');
const assert = require('assert');
const handlers = {};
global.window = {};
global.document = {
  body: { addEventListener: (n, f) => { (handlers[n] = handlers[n] || []).push(f); } },
  addEventListener() {},
  getElementById: () => null,
  querySelector: () => null,
  querySelectorAll: () => [],
  execCommand: () => false,
};
new Function(fs.readFileSync(__dirname + '/../../assets/app.js', 'utf8'))();

function area(value, start, end, code) {
  const ta = {
    value, selectionStart: start, selectionEnd: end, events: [],
    matches: (s) => code && s === 'textarea[data-code]',
    setRangeText(t, s, e, mode) {
      this.value = this.value.slice(0, s) + t + this.value.slice(e);
      if (mode === 'end') this.selectionStart = this.selectionEnd = s + t.length;
    },
    dispatchEvent(ev) { this.events.push(ev.type); },
  };
  return ta;
}
function key(target, k, mods) {
  const e = Object.assign({ key: k, target, defaultPrevented: false, preventDefault() { this.defaultPrevented = true; } }, mods);
  (handlers.keydown || []).forEach((h) => h(e));
  return e;
}
global.Event = function (type) { this.type = type; };

let ta = area('ab:\n', 2, 2, true);
let e = key(ta, 'Tab', {});
assert.ok(e.defaultPrevented, 'tab does not move focus');
assert.strictEqual(ta.value, 'ab  :\n');
assert.strictEqual(ta.selectionStart, 4);
assert.deepStrictEqual(ta.events, ['input']);

ta = area('abcdef', 1, 4, true);
key(ta, 'Tab', {});
assert.strictEqual(ta.value, 'a  ef', 'a selection is replaced');

ta = area('x', 0, 0, true);
e = key(ta, 'Tab', { shiftKey: true });
assert.ok(!e.defaultPrevented && ta.value === 'x', 'shift+tab keeps its meaning');
e = key(ta, 'a', {});
assert.ok(!e.defaultPrevented && ta.value === 'x');
ta = area('x', 0, 0, false);
e = key(ta, 'Tab', {});
assert.ok(!e.defaultPrevented && ta.value === 'x', 'other fields are untouched');
ta = area('x', 0, 0, true);
key(ta, 'Escape', {});
e = key(ta, 'Tab', {});
assert.ok(!e.defaultPrevented && ta.value === 'x', 'tab after escape moves focus');
e = key(ta, 'Tab', {});
assert.ok(e.defaultPrevented && ta.value === '  x', 'and the one after inserts again');
key(ta, 'Escape', {});
key(ta, 'a', {});
e = key(ta, 'Tab', {});
assert.ok(e.defaultPrevented, 'typing cancels the escape');

// Where execCommand works it does the insert (keeping native undo) and
// setRangeText is not used.
const cmds = [];
document.execCommand = (c, ui, v) => { cmds.push([c, ui, v]); return true; };
ta = area('x', 0, 0, true);
e = key(ta, 'Tab', {});
assert.ok(e.defaultPrevented);
assert.deepStrictEqual(cmds, [['insertText', false, '  ']]);
assert.strictEqual(ta.value, 'x', 'the browser edits, not setRangeText');
assert.deepStrictEqual(ta.events, [], 'and the browser fires input itself');
// It throwing falls back too.
document.execCommand = () => { throw new Error('no'); };
ta = area('x', 0, 0, true);
key(ta, 'Tab', {});
assert.strictEqual(ta.value, '  x');
console.log('code textarea ok');
