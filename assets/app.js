(function () {
  'use strict';
  window.activeTab = null;

  // Every non-GET request carries the hashes of the board it was made from.
  document.body.addEventListener('htmx:configRequest', function (e) {
    var verb = (e.detail.verb || '').toLowerCase();
    if (verb === 'get') return;
    var b = document.getElementById('board');
    if (!b) return;
    // An open edit panel carries the hashes it was rendered with; keep them, so
    // a save made after the board changed underneath it gets a 409.
    // `detail.parameters` is a Proxy with no `has` trap, so `in` is useless
    // there; `detail.formData` is the real FormData of the request.
    var fd = e.detail.formData;
    // Every data-hash-<file> becomes hash_<file> (camelCase key -> snake_case).
    Object.keys(b.dataset).forEach(function (k) {
      if (!/^hash[A-Z]/.test(k)) return;
      var field = k.replace(/[A-Z]/g, function (c) { return '_' + c.toLowerCase(); });
      if (!(fd && fd.has(field))) e.detail.parameters[field] = b.dataset[k];
    });
  });

  // ---- toasts -------------------------------------------------------------
  // Server errors carry their toast in HX-Trigger, which htmx turns into a
  // `toast` event (also for 4xx). That is the only path that shows them, so
  // each one appears once. A response without HX-Trigger gets a generic toast.
  function showToast(t) {
    if (!t || !t.msg) return;
    var el = document.createElement('div');
    el.className = 'toast ' + (t.kind === 'error' ? 'error' : 'ok');
    var span = document.createElement('span');
    span.textContent = t.msg;
    el.appendChild(span);
    if (t.reload) {
      var btn = document.createElement('button');
      btn.type = 'button';
      btn.textContent = 'Reload';
      btn.addEventListener('click', function () {
        refetchBoard();
        el.remove();
      });
      el.appendChild(btn);
      var x = document.createElement('button');
      x.type = 'button';
      x.textContent = 'Dismiss';
      x.addEventListener('click', function () { el.remove(); });
      el.appendChild(x);
      // No timeout: a reload toast stays until clicked or dismissed.
    } else if (t.undo) {
      var u = document.createElement('button');
      u.type = 'button';
      u.textContent = 'Undo';
      u.addEventListener('click', function () {
        undo(t.undo, t.board);
        el.remove();
      });
      el.appendChild(u);
      expireAfter(el, 10000);
    } else {
      setTimeout(function () { el.remove(); }, 3000);
    }
    document.getElementById('toasts').appendChild(el);
  }

  // Through htmx, so the write guard's headers go with it. The server answers
  // with the re-rendered board, or HX-Refresh on a page without one.
  function undo(change, board) {
    var values = { change: change, board: board || '' };
    if (document.getElementById('board')) {
      htmx.ajax('POST', '/undo', { values: values, target: '#board', swap: 'outerHTML' });
    } else {
      htmx.ajax('POST', '/undo', { values: values, swap: 'none' });
    }
  }

  // Remove `el` after `ms`, not counting time while it is hovered or holds focus.
  function expireAfter(el, ms) {
    var left = ms, started = 0, timer = null, hovered = false, focused = false;
    function run() {
      if (timer !== null || hovered || focused) return;
      started = Date.now();
      timer = setTimeout(function () { el.remove(); }, left);
    }
    function pause() {
      if (timer === null) return;
      clearTimeout(timer);
      timer = null;
      left = Math.max(0, left - (Date.now() - started));
    }
    el.addEventListener('mouseenter', function () { hovered = true; pause(); });
    el.addEventListener('mouseleave', function () { hovered = false; run(); });
    el.addEventListener('focusin', function () { focused = true; pause(); });
    el.addEventListener('focusout', function (e) {
      if (e.relatedTarget && el.contains(e.relatedTarget)) return;
      focused = false;
      run();
    });
    run();
  }

  document.body.addEventListener('toast', function (e) { showToast(e.detail); });

  // ---- drawer ---------------------------------------------------------------------
  // #panel is the edit drawer. While it holds a panel, body has class
  // `drawer-open` and a backdrop sits behind it (CSS fades it in and out); a
  // click on the backdrop closes the drawer. syncDrawer() runs after every
  // change to #panel, so the backdrop never outlives the panel.
  var drawerTrigger = null;
  var backdropEl = null;

  function panelOpen() {
    var p = document.getElementById('panel');
    return !!(p && typeof p.innerHTML === 'string' && p.innerHTML.trim() !== '');
  }

  function syncDrawer() {
    var body = document.body;
    if (!body || !body.classList) return;
    var open = panelOpen();
    if (open && !backdropEl && typeof document.createElement === 'function') {
      backdropEl = document.createElement('div');
      backdropEl.className = 'drawer-backdrop';
      if (backdropEl.setAttribute) backdropEl.setAttribute('aria-hidden', 'true');
      backdropEl.addEventListener('click', requestClose);
      body.appendChild(backdropEl);
    }
    body.classList.toggle('drawer-open', open);
    syncInert();
  }

  // ---- inert background -------------------------------------------------------
  // While the dialog is open everything but it (and the toasts) is inert; while
  // only the drawer is, everything but the drawer, its backdrop and the toasts
  // (a conflict toast's Reload is the way out). Keyboard users can't wander
  // behind an overlay, and a dirty drawer can't be left or replaced silently.
  var inerted = [];
  function syncInert() {
    inerted.forEach(function (el) { el.inert = false; });
    inerted = [];
    var keep = [];
    if (confirmOpen()) keep = [dlgEl('confirm')];
    else if (panelOpen()) keep = [document.getElementById('panel'), backdropEl];
    if (!keep.length) return;
    keep.push(document.getElementById('toasts'));
    keep = keep.filter(Boolean);
    // The kept elements and their ancestors stay; every other child of those
    // ancestors goes inert.
    var spared = keep.slice();
    var parents = [];
    keep.forEach(function (k) {
      for (var p = k.parentElement; p; p = p.parentElement) {
        if (spared.indexOf(p) < 0) spared.push(p);
        if (parents.indexOf(p) < 0) parents.push(p);
      }
    });
    parents.forEach(function (p) {
      Array.prototype.forEach.call(p.children || [], function (c) {
        if (spared.indexOf(c) >= 0 || c.tagName === 'SCRIPT') return;
        c.inert = true;
        inerted.push(c);
      });
    });
  }

  function closePanel() {
    var p = document.getElementById('panel');
    var wasOpen = panelOpen();
    if (p) p.innerHTML = '';
    syncDrawer();
    // Back to what opened the drawer, if it is still on the page.
    var t = drawerTrigger;
    drawerTrigger = null;
    if (!wasOpen) return;
    if (t && t.focus && document.body.contains && document.body.contains(t)) {
      t.focus({ preventScroll: true });
      return;
    }
    // The trigger went with the old board (a save swaps #board): keyboard
    // users land on the new board rather than on body.
    var b = document.getElementById('board');
    if (b && b.focus) {
      if (b.setAttribute && !(b.hasAttribute && b.hasAttribute('tabindex'))) b.setAttribute('tabindex', '-1');
      b.focus({ preventScroll: true });
    }
  }

  // The panel's form has edits not yet saved (class `dirty`, see markDirty).
  function panelDirty() {
    var p = document.getElementById('panel');
    return !!(p && p.querySelector && p.querySelector('form.dirty'));
  }

  // A close the user asked for (backdrop, Escape, Cancel, ×): unsaved edits
  // are only thrown away after "Discard changes?".
  function requestClose() {
    if (!panelOpen()) return;
    if (!panelDirty()) { closePanel(); return; }
    askConfirm({
      title: 'Discard changes?',
      body: "Your edits to this panel haven't been saved.",
      verb: 'Discard',
      cancel: 'Keep editing',
      danger: true
    }, closePanel);
  }

  // Sent in HX-Trigger by a successful panel save. htmx fires that header's
  // events in turn on the form inside the panel, closePanel before toast, so
  // empty the panel only after this turn; emptying it now would detach the
  // form and the "Saved" toast would never reach body.
  document.body.addEventListener('closePanel', function () { setTimeout(closePanel, 0); });

  // Remember what asked for a panel, to return focus there on close.
  document.body.addEventListener('htmx:beforeRequest', function (e) {
    var d = e.detail;
    if (d && d.target && d.target.id === 'panel' && d.elt) drawerTrigger = d.elt;
  });
  document.body.addEventListener('htmx:afterSwap', syncDrawer);

  // ---- confirm dialog -------------------------------------------------------------
  // #confirm (base.html) replaces the browser's confirm() for hx-confirm and
  // asks "Discard changes?" for the drawer. Focus starts on Cancel and stays
  // between the two buttons; Escape, Cancel or a click on the scrim cancel;
  // Enter or the confirm button go ahead, once. Focus then returns to what
  // had it before.
  var dlg = null; // { onOk, trigger } while open

  function dlgEl(id) { return document.getElementById(id); }
  function confirmOpen() { return !!dlg; }

  var dlgWired = false;
  function wireDialog() {
    if (dlgWired) return;
    var root = dlgEl('confirm');
    if (!root) return;
    dlgWired = true;
    dlgEl('confirm-ok').addEventListener('click', function () { finishDialog(true); });
    dlgEl('confirm-cancel').addEventListener('click', function () { finishDialog(false); });
    // Only a press and release both on the scrim cancel: a drag that starts in
    // the card (selecting its text) and ends outside does not.
    var downOnScrim = false;
    root.addEventListener('mousedown', function (e) { downOnScrim = e.target === root; });
    root.addEventListener('click', function (e) {
      if (e.target === root && downOnScrim) finishDialog(false);
      downOnScrim = false;
    });
  }

  function askConfirm(o, onOk, trigger) {
    var root = dlgEl('confirm');
    // No dialog on this page: fall back to the browser's own.
    if (!root) { if (window.confirm && window.confirm(o.body)) onOk(); return; }
    wireDialog();
    var a = document.activeElement;
    if (!a || a === document.body) a = trigger || null;
    dlg = { onOk: onOk, trigger: a };
    dlgEl('confirm-title').textContent = o.title;
    dlgEl('confirm-body').textContent = o.body;
    var ok = dlgEl('confirm-ok');
    ok.textContent = o.verb;
    ok.classList.toggle('btn-danger', !!o.danger);
    ok.classList.toggle('btn-primary', !o.danger);
    dlgEl('confirm-cancel').textContent = o.cancel || 'Cancel';
    // Which icon the card shows (CSS): a bin, the history arrow, or a mark.
    if (root.setAttribute) root.setAttribute('data-kind', o.danger ? 'danger' : o.verb === 'Restore' ? 'restore' : 'other');
    root.hidden = false;
    document.body.classList.add('dialog-open');
    syncInert();
    dlgEl('confirm-cancel').focus({ preventScroll: true });
  }

  function finishDialog(yes) {
    var d = dlg;
    if (!d) return;
    dlg = null;
    dlgEl('confirm').hidden = true;
    document.body.classList.remove('dialog-open');
    syncInert();
    var t = d.trigger;
    if (t && t.focus && document.body.contains && document.body.contains(t)) t.focus({ preventScroll: true });
    if (yes) d.onOk();
  }

  document.addEventListener('keydown', function (e) {
    if (!dlg) return;
    // A held key (Enter on a delete button) must not go on to press a
    // button in the dialog it just opened. Enter otherwise presses the
    // focused button, as buttons do; focus starts on Cancel.
    if (e.repeat) {
      e.preventDefault();
      return;
    }
    if (e.key === 'Escape') {
      e.preventDefault();
      if (e.stopPropagation) e.stopPropagation();
      finishDialog(false);
    } else if (e.key === 'Tab') {
      // Focus stays between Cancel and the confirm button.
      e.preventDefault();
      var ok = dlgEl('confirm-ok'), cancel = dlgEl('confirm-cancel');
      var a = document.activeElement;
      var next = a === cancel ? ok : a === ok ? cancel : (e.shiftKey ? ok : cancel);
      next.focus({ preventScroll: true });
    }
  }, true);

  // The drawer's Escape comes after the dialog's (capture, above), so an
  // Escape that cancels the dialog never also closes the drawer.
  document.addEventListener('keydown', function (e) {
    if (e.key !== 'Escape' || e.defaultPrevented || !panelOpen() || confirmOpen()) return;
    var t = e.target;
    // In a code editor Escape is the way out of Tab-indenting, not a close;
    // in a select or a suggestion list it closes the list.
    if (t && t.matches && t.matches('textarea[data-code], select, input[list]')) return;
    requestClose();
  });

  // Title and verb: data-confirm-title / data-confirm-verb, else from the message.
  function confirmText(elt, q) {
    var attr = function (n) { return (elt && elt.getAttribute && elt.getAttribute(n)) || ''; };
    var verb = attr('data-confirm-verb');
    var body = attr('data-confirm-body') || q;
    var title = attr('data-confirm-title');
    if (!verb) {
      if (/^Delete/.test(q)) verb = 'Delete';
      else if (/^(Restore|Replace)/.test(q)) verb = 'Restore';
      else verb = 'Continue';
    }
    if (!title) title = verb === 'Delete' ? 'Delete?' : verb === 'Restore' ? 'Restore?' : 'Are you sure?';
    return { title: title, body: body, verb: verb, danger: /^(Delete|Discard)/.test(verb) };
  }

  // Where a confirmed request's trigger sat: its row's list, the row's place
  // in it and which button it was. A delete swaps #board and takes the
  // trigger with it; focus then goes to the same button on the row that took
  // its place (or the one before, if it was last), else to the board.
  var afterConfirm = null;
  function slotOf(t) {
    var item = t && t.closest && t.closest('.item, .group');
    var list = item && item.parentElement;
    if (!list || !list.children) return null;
    var dp = list.getAttribute && list.getAttribute('data-parent');
    var cls = list.classList && list.classList.contains('conn-list') ? '.conn-list' : '';
    var sel = dp !== null && dp !== undefined ? list.tagName + '[data-parent="' + dp + '"]' : cls ? list.tagName + cls : '';
    var post = t.getAttribute && t.getAttribute('hx-post');
    if (!sel || !post) return null;
    var rows = Array.prototype.filter.call(list.children, function (c) { return c.matches && c.matches('.item, .group') && !(c.classList && c.classList.contains('hidden')); });
    return { list: sel, index: rows.indexOf(item), button: 'button.danger[hx-post="' + post + '"]' };
  }
  function focusAfterConfirm() {
    var a = afterConfirm;
    afterConfirm = null;
    if (!a || (document.body.contains && document.body.contains(a.trigger))) return;
    var b = document.getElementById('board');
    if (!b) return;
    var target = null;
    var list = a.slot && b.querySelector && b.querySelector(a.slot.list);
    if (list) {
      var rows = Array.prototype.filter.call(list.children || [], function (c) { return c.matches && c.matches('.item, .group') && !(c.classList && c.classList.contains('hidden')); });
      var row = rows[Math.min(a.slot.index, rows.length - 1)];
      target = row && row.querySelector && row.querySelector(a.slot.button);
    }
    if (!target) {
      target = b;
      if (b.setAttribute && !(b.hasAttribute && b.hasAttribute('tabindex'))) b.setAttribute('tabindex', '-1');
    }
    if (target.focus) target.focus({ preventScroll: true });
  }
  document.body.addEventListener('htmx:afterSettle', focusAfterConfirm);
  document.body.addEventListener('htmx:afterRequest', function (e) {
    var d = e.detail;
    if (afterConfirm && d && !d.successful) afterConfirm = null;
  });

  document.body.addEventListener('htmx:confirm', function (e) {
    var d = e.detail;
    if (!d || !d.question) return;
    e.preventDefault();
    askConfirm(confirmText(d.elt, d.question), function () {
      afterConfirm = { trigger: d.elt, slot: slotOf(d.elt) };
      d.issueRequest(true);
    }, d.elt);
  });

  // The board's endpoints live on #board as data-url-* attributes.
  function boardUrl(name) {
    var b = document.getElementById('board');
    return (b && b.dataset[name]) || '';
  }

  function refetchBoard() {
    closePanel();
    var url = boardUrl('urlRefresh');
    if (url) htmx.ajax('GET', url, { target: '#board', swap: 'outerHTML' });
    else window.location.reload();
  }

  var dragPost = false;

  document.body.addEventListener('htmx:responseError', function (e) {
    var xhr = e.detail.xhr;
    if (xhr && !xhr.getResponseHeader('HX-Trigger')) {
      showToast({ kind: 'error', msg: 'Request failed (' + xhr.status + ').' });
    }
    if (dragPost) { dragPost = false; refetchBoard(); }
  });
  document.body.addEventListener('htmx:sendError', function () {
    showToast({ kind: 'error', msg: 'Could not reach the server.' });
    if (dragPost) { dragPost = false; refetchBoard(); }
  });

  // ---- tabs ---------------------------------------------------------------
  // Homepage's tab slug; two names with the same slug are one tab to it.
  function slug(t) {
    return encodeURIComponent(String(t).replace(/\s+/g, '-').toLowerCase());
  }

  // "" is All (the default). A tab shows its own groups and the groups with
  // no tab, as Homepage does; the discovered section follows by group name.
  function applyTab() {
    var b = document.getElementById('board');
    if (!b || !b.querySelector) return;
    var nav = b.querySelector('nav.tabs');
    var groups = b.querySelectorAll('.groups > .group, .found-group');
    var active = window.activeTab || '';
    var btns = nav ? nav.querySelectorAll('button[data-tab]') : [];
    var known = Array.prototype.some.call(btns, function (x) { return x.dataset.tab === active; });
    if (!known) active = '';
    window.activeTab = active;
    Array.prototype.forEach.call(btns, function (x) {
      var on = x.dataset.tab === active;
      x.classList.toggle('active', on);
      x.setAttribute('aria-pressed', on ? 'true' : 'false');
    });
    var want = slug(active);
    var anyFound = false;
    Array.prototype.forEach.call(groups, function (g) {
      var t = g.dataset.tab || '';
      var hide = active !== '' && t !== '' && slug(t) !== want;
      g.classList.toggle('hidden', hide);
      if (!hide && g.classList.contains('found-group')) anyFound = true;
    });
    var found = b.querySelector('.found');
    if (found) found.classList.toggle('hidden', !anyFound);
    if (nav) {
      Array.prototype.forEach.call(nav.querySelectorAll('.tab-acts'), function (a) {
        a.hidden = active === '' || a.dataset.for !== active;
      });
    }
    if (b.classList) b.classList.toggle('tab-view', active !== '');
  }

  // A new or renamed tab: the server names it in HX-Trigger (htmx passes a
  // plain value as { value }) before the board is swapped, so the view stays on it.
  document.body.addEventListener('activeTab', function (e) {
    var d = e.detail;
    var t = d && typeof d === 'object' && 'value' in d ? d.value : d;
    if (typeof t === 'string') window.activeTab = t;
  });

  document.body.addEventListener('click', function (e) {
    var b = e.target.closest && e.target.closest('nav.tabs button[data-tab]');
    if (!b) return;
    window.activeTab = b.dataset.tab;
    applyTab();
    // On a narrow, scrolling bar keep the chosen tab clear of its actions.
    if (b.scrollIntoView) b.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  });

  // ---- add buttons ----------------------------------------------------------
  function post(url, values) {
    dragPost = true;
    htmx.ajax('POST', url, { values: values, target: '#board', swap: 'outerHTML' });
  }

  document.body.addEventListener('click', function (e) {
    var b = e.target.closest && e.target.closest('button[data-act]');
    if (!b) return;
    var act = b.dataset.act;
    // No endpoint on this board: do nothing, and don't ask for a name first.
    var url = boardUrl(act === 'new-service' ? 'urlNewItem' : 'urlNewGroup');
    if (!url) return;
    var name = window.prompt(b.dataset.prompt || (act === 'new-service' ? 'Service name' : 'Group name'));
    if (!name || !name.trim()) return;
    post(url, { parent: b.dataset.parent, name: name.trim() });
  });

  // ---- drag and drop ----------------------------------------------------------
  // Firefox reports (0,0) for the drop of a native drag, so remember where
  // the pointer last was while dragging.
  var lastDrag = null;
  var overTab = null;
  function markOver(btn) {
    if (overTab === btn) return;
    if (overTab) overTab.classList.remove('drop-over');
    overTab = btn;
    if (btn) btn.classList.add('drop-over');
  }
  document.addEventListener('dragover', function (e) {
    lastDrag = { x: e.clientX, y: e.clientY };
    // While a group is dragged, light up the tab it would land on.
    var t = e.target;
    var dragging = document.querySelector('#board.dragging-group');
    markOver(dragging && t && t.closest ? t.closest('nav.tabs button.tab') : null);
  });

  function dropPoint(evt) {
    var oe = evt.originalEvent;
    if (!oe) return null;
    var p = (oe.changedTouches && oe.changedTouches[0]) || oe;
    var x = p.clientX, y = p.clientY;
    if (typeof x !== 'number' || typeof y !== 'number' || (x === 0 && y === 0)) {
      if (!lastDrag) return null;
      x = lastDrag.x; y = lastDrag.y;
    }
    return document.elementFromPoint(x, y);
  }

  // Put a group Sortable moved back where it was.
  function putBack(container, evt) {
    if (evt.oldIndex === evt.newIndex || !container.children) return;
    container.removeChild(evt.item);
    container.insertBefore(evt.item, container.children[evt.oldIndex] || null);
  }

  function tabOrder(nav) {
    return Array.prototype.map.call(nav.querySelectorAll('button.tab'), function (b) { return b.dataset.tab; });
  }

  function initBoard() {
    if (typeof Sortable === 'undefined') return;
    var groups = document.querySelector('#board .groups');
    if (groups && !groups._sortable) {
      groups._sortable = Sortable.create(groups, {
        handle: '.handle',
        // Only top-level sections: nested groups (li.item.group) belong to item lists.
        draggable: 'section.group',
        animation: 120,
        onStart: function () {
          // A new drag never reuses where the last one ended.
          lastDrag = null;
          var b = document.getElementById('board');
          if (b.classList) b.classList.add('dragging-group');
        },
        onEnd: function (evt) {
          var b = document.getElementById('board');
          if (b.classList) b.classList.remove('dragging-group');
          markOver(null);
          var el = dropPoint(evt);
          var bar = el && el.closest ? el.closest('nav.tabs') : null;
          if (bar) {
            // Dropped on the tab bar: a tab other than the group's own moves
            // it there; anything else (All, its own tab, a gap) does nothing.
            var tabBtn = el.closest('button[data-tab]');
            var to = tabBtn ? tabBtn.dataset.tab : '';
            if (to && slug(to) !== slug(evt.item.dataset.tab || '') && boardUrl('urlTab')) {
              post(boardUrl('urlTab'), { path: evt.item.dataset.path, tab: to });
            } else {
              putBack(groups, evt);
            }
            return;
          }
          if (evt.oldIndex === evt.newIndex) return;
          // Every group, hidden ones included, in DOM order.
          var order = Array.prototype.map.call(groups.querySelectorAll(':scope > .group'), function (g) { return g.dataset.name; });
          post(boardUrl('urlReorder'), { order: order });
        }
      });
    }
    var nav = document.querySelector('#board nav.tabs');
    if (nav && !nav._sortable) {
      var before = null;
      nav._sortable = Sortable.create(nav, {
        draggable: 'button.tab',
        animation: 120,
        // Touch: a short hold starts a drag, so the bar still scrolls.
        delay: 200,
        delayOnTouchOnly: true,
        // Tabs only trade places with tabs, never with All or New tab.
        onMove: function (evt) {
          return !!(evt.related && evt.related.classList && evt.related.classList.contains('tab'));
        },
        onStart: function () { before = tabOrder(nav); },
        onEnd: function () {
          var order = tabOrder(nav);
          if (!before || JSON.stringify(order) === JSON.stringify(before)) return;
          post(boardUrl('urlTabReorder'), { board: boardUrl('board'), order: order });
        }
      });
    }
    document.querySelectorAll('#board ul.items').forEach(function (ul) {
      if (ul._sortable) return;
      ul._sortable = Sortable.create(ul, {
        group: 'items',
        handle: '.handle',
        draggable: '.item',
        fallbackOnBody: true,
        swapThreshold: 0.65,
        // Empty groups are small targets; accept drops near them.
        emptyInsertThreshold: 20,
        animation: 120,
        onEnd: function (evt) {
          if (evt.from === evt.to && evt.oldIndex === evt.newIndex) return;
          post(boardUrl('urlMove'), {
            from: evt.item.dataset.path,
            to_parent: evt.to.dataset.parent,
            to_index: String(evt.newIndex)
          });
        }
      });
    });
  }

  // ---- unsaved edits ------------------------------------------------------------
  // A form with data-dirty-save gets class `dirty` after its first edit. CSS shows
  // its sticky save bar only then, and leaving the page asks first. A successful
  // htmx submit clears it (the swap brings a clean form); a failed one keeps it.
  function markDirty(el) {
    if (!el || !el.closest) return;
    // Opted-in pages (Settings, Files), and the drawer's form, whose edits
    // "Discard changes?" guards.
    var f = el.closest('[data-dirty-save]') || el.closest('#panel form');
    if (f) f.classList.add('dirty');
  }
  document.body.addEventListener('input', function (e) { markDirty(e.target); });
  document.body.addEventListener('change', function (e) { markDirty(e.target); });
  // Belt and braces: after a successful save it is the swap, bringing a fresh
  // form without the class, that actually clears the flag; this only covers a
  // successful request that swaps nothing into the form.
  document.body.addEventListener('htmx:afterRequest', function (e) {
    var d = e.detail;
    if (d && d.successful && d.elt && d.elt.classList) d.elt.classList.remove('dirty');
  });
  if (typeof window.addEventListener === 'function') {
    window.addEventListener('beforeunload', function (e) {
      if (!document.querySelectorAll('[data-dirty-save].dirty').length) return;
      e.preventDefault();
      e.returnValue = '';
    });
  }

  // ---- edit panel -------------------------------------------------------------
  document.body.addEventListener('click', function (e) {
    var t = e.target;
    if (!t.closest) return;
    if (t.closest('.close-panel')) { requestClose(); return; }
    var add = t.closest('.kv-add');
    if (add) {
      var kv = add.closest('.kv');
      var tpl = kv.querySelector('template.kv-template');
      kv.querySelector('.kv-rows').appendChild(tpl.content.cloneNode(true));
      markDirty(add);
      return;
    }
    var del = t.closest('.kv-del');
    if (del) { del.closest('.kv-row').remove(); markDirty(del); }
  });

  // Same rules as src/web/icons.rs (Homepage's resolvedicon.jsx).
  function iconPreviewUrl(icon) {
    icon = (icon || '').trim();
    if (!icon) return '';
    if (icon.indexOf('http') === 0 || icon.charAt(0) === '/') return icon;
    var prefix = icon.split('-')[0];
    var cut = function (s, w) { return s.replace(w, ''); };
    var dash = 'https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons';
    if (prefix === 'sh') {
      var n = cut(cut(cut(cut(icon, 'sh-'), '.svg'), '.png'), '.webp');
      var ext = /\.svg$/.test(icon) ? 'svg' : /\.webp$/.test(icon) ? 'webp' : 'png';
      return 'https://cdn.jsdelivr.net/gh/selfhst/icons@main/' + ext + '/' + n + '.' + ext;
    }
    var sets = { mdi: 'https://cdn.jsdelivr.net/npm/@mdi/svg@latest/svg/', si: 'https://cdn.jsdelivr.net/npm/simple-icons@latest/icons/' };
    if (Object.prototype.hasOwnProperty.call(sets, prefix)) {
      var name = cut(cut(icon, prefix + '-'), '.svg');
      var m = icon.match(/#[a-f0-9]{6}$/i);
      if (m) name = cut(name, '-' + m[0]);
      return sets[prefix] + name + '.svg';
    }
    if (/\.svg$/.test(icon)) return dash + '/svg/' + cut(icon, '.svg') + '.svg';
    if (/\.webp$/.test(icon)) return dash + '/webp/' + cut(icon, '.webp') + '.webp';
    return dash + '/png/' + cut(icon, '.png') + '.png';
  }

  function updateIconPreview(input) {
    var img = input.closest('form').querySelector('img[data-icon-preview]');
    if (!img) return;
    var u = iconPreviewUrl(input.value);
    if (u === (img.getAttribute('src') || '')) return;
    // A new address starts over: the letter shows until it loads.
    img.classList.remove('loaded');
    img.hidden = false;
    if (u) img.setAttribute('src', u); else img.removeAttribute('src');
  }

  document.body.addEventListener('input', function (e) {
    var t = e.target;
    if (!t.matches || !t.matches('[data-icon-input]')) return;
    updateIconPreview(t);
  });

  // A freshly opened editor shows the icon it already has.
  document.body.addEventListener('htmx:afterSwap', function (e) {
    if (!e.detail.target || e.detail.target.id !== 'panel') return;
    e.detail.target.querySelectorAll('[data-icon-input]').forEach(updateIconPreview);
    // The page behind the drawer is inert, so focus must land inside it: the
    // name field, else the first usable field, else the close button.
    var p = e.detail.target;
    var first = p.querySelector('input[name=name]');
    if (first) { updateInitial(first); first.focus({ preventScroll: true }); return; }
    var fields = p.querySelectorAll('input:not([type=hidden]):not([type=checkbox]):not([type=radio]):not([type=submit]):not([type=button]):not([type=file]), select, textarea');
    var usable = Array.prototype.filter.call(fields || [], function (f) {
      return !f.disabled && !f.readOnly && !f.hidden && !(f.closest && f.closest('[hidden]'));
    })[0];
    var target = usable || p.querySelector('.close-panel');
    if (target) target.focus({ preventScroll: true });
  });

  // The editor's icon tile falls back to the first letter of the name.
  function updateInitial(nameInput) {
    var tile = nameInput.closest('form').querySelector('.drawer-head .tile');
    if (!tile) return;
    var span = tile.querySelector('.initial');
    if (!span) {
      span = document.createElement('span');
      span.className = 'initial';
      tile.insertBefore(span, tile.firstChild);
    }
    var m = (nameInput.value || '').match(/[\p{L}\p{N}]/u);
    span.textContent = m ? m[0].toUpperCase() : '?';
  }
  document.body.addEventListener('input', function (e) {
    if (e.target.matches && e.target.matches('#panel input[name=name]')) updateInitial(e.target);
  });

  // ---- group editor tab picker ------------------------------------------------
  // Typing a new tab name picks "New tab"; picking "New tab" moves to its name box.
  document.body.addEventListener('input', function (e) {
    var t = e.target;
    if (!t.matches || !t.matches('[data-tab-new]')) return;
    var li = t.closest('li');
    var r = li && li.querySelector('[data-tab-new-radio]');
    if (r && t.value.trim() && !r.checked) { r.checked = true; r.dispatchEvent(new Event('change', { bubbles: true })); }
  });
  document.body.addEventListener('change', function (e) {
    var t = e.target;
    if (!t.matches || !t.matches('[data-tab-new-radio]') || !t.checked) return;
    var li = t.closest('li');
    var box = li && li.querySelector('[data-tab-new]');
    if (box) box.focus({ preventScroll: true });
  });

  // ---- code editors: Tab inserts two spaces instead of moving focus -----------
  // Escape lets the next Tab move focus out, as usual.
  var escaped = false;
  document.body.addEventListener('keydown', function (e) {
    var t = e.target;
    if (!t || !t.matches || !t.matches('textarea[data-code]')) return;
    if (e.key === 'Escape') { escaped = true; return; }
    if (e.key !== 'Tab') { escaped = false; return; }
    if (escaped) { escaped = false; return; }
    if (e.shiftKey || e.ctrlKey || e.metaKey || e.altKey) return;
    e.preventDefault();
    // execCommand keeps the browser's undo stack (and fires `input` itself);
    // setRangeText is the fallback where it is missing or refuses.
    var done = false;
    if (typeof document.execCommand === 'function') {
      try { done = document.execCommand('insertText', false, '  '); } catch (_) { done = false; }
    }
    if (!done) {
      t.setRangeText('  ', t.selectionStart, t.selectionEnd, 'end');
      t.dispatchEvent(new Event('input', { bubbles: true }));
    }
  });

  document.body.addEventListener('htmx:afterRequest', function () { dragPost = false; });
  document.body.addEventListener('htmx:afterSwap', function () { applyTab(); initBoard(); });
  // ---- local times ----------------------------------------------------------------
  // <time datetime=… data-local> holds UTC text; show it in the reader's time zone.
  function localTimes(root) {
    if (typeof Intl === 'undefined' || !root || !root.querySelectorAll) return;
    var fmt = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' });
    root.querySelectorAll('time[data-local]').forEach(function (t) {
      var d = new Date(t.getAttribute('datetime'));
      if (!isNaN(d.getTime())) {
        t.title = t.textContent;
        t.textContent = fmt.format(d);
      }
    });
  }

  // ---- top bar ----------------------------------------------------------------------
  // The sticky bar lifts (class `scrolled`, a shadow in CSS) once the page scrolls.
  function markScrolled() {
    var bar = document.querySelector && document.querySelector('.topbar');
    if (bar && bar.classList) bar.classList.toggle('scrolled', (window.scrollY || 0) > 4);
  }
  if (typeof window.addEventListener === 'function') {
    window.addEventListener('scroll', markScrolled, { passive: true });
  }

  // ---- theme -----------------------------------------------------------------------
  // <html data-theme> comes from Homepage's `theme` setting. When it is unset
  // (no `data-theme-locked`) the top bar's toggle switches the scheme and the
  // choice is kept in localStorage; a set theme always wins.
  var THEME_KEY = 'hpa-theme';
  function themeStore() {
    try { return window.localStorage || null; } catch (e) { return null; }
  }
  function themeUnlocked() {
    var root = document.documentElement;
    return root && root.getAttribute && !root.hasAttribute('data-theme-locked') ? root : null;
  }
  function syncThemeToggle() {
    var root = themeUnlocked();
    var btn = root && document.querySelector && document.querySelector('[data-theme-toggle]');
    if (!btn) return;
    var label = 'Switch to ' + (root.getAttribute('data-theme') === 'light' ? 'dark' : 'light') + ' theme';
    btn.setAttribute('aria-label', label);
    btn.setAttribute('title', label);
  }
  function initTheme() {
    var root = themeUnlocked();
    if (!root) return;
    var ls = themeStore(), t = null;
    try { t = ls && ls.getItem(THEME_KEY); } catch (e) { t = null; }
    if (t === 'light' || t === 'dark') root.setAttribute('data-theme', t);
    syncThemeToggle();
  }
  document.body.addEventListener('click', function (e) {
    var btn = e.target && e.target.closest && e.target.closest('[data-theme-toggle]');
    var root = btn && themeUnlocked();
    if (!root) return;
    var next = root.getAttribute('data-theme') === 'light' ? 'dark' : 'light';
    root.setAttribute('data-theme', next);
    var ls = themeStore();
    try { if (ls) ls.setItem(THEME_KEY, next); } catch (err) { /* private mode: this page only */ }
    syncThemeToggle();
  });

  // ---- icon tiles -----------------------------------------------------------------
  // A tile shows its initial letter until its icon has loaded (class `loaded`,
  // see CSS); an icon that fails is hidden, so the letter stays.
  function markIcon(img) {
    if (!img || !img.classList) return;
    if (!img.complete || img.classList.contains('loaded')) return;
    if (img.naturalWidth > 0) img.classList.add('loaded');
    else img.hidden = true;
  }
  function markIcons() {
    if (typeof document.querySelectorAll !== 'function') return;
    Array.prototype.forEach.call(document.querySelectorAll('.tile img'), markIcon);
  }
  document.addEventListener('load', function (e) {
    var t = e.target;
    if (t && t.matches && t.matches('.tile img')) t.classList.add('loaded');
  }, true);
  document.addEventListener('error', function (e) {
    var t = e.target;
    if (t && t.matches && t.matches('.tile img')) t.hidden = true;
  }, true);
  document.body.addEventListener('htmx:afterSwap', markIcons);

  // ---- settings section index -------------------------------------------------------
  // Jump links to each section (≥1100px). The current section is the last one
  // whose top is in the top 30% of the window (at least the 120px under the
  // top bar); once the end of the form is on
  // screen it is the last one. A section jumped to stays current while it is
  // on screen, even if the page can't scroll it to the top. IntersectionObserver
  // says when to look again; without it, scrolling does.
  var spy = null;
  var spyIO = null;
  function initSettingsIndex() {
    if (typeof document.querySelector !== 'function') return;
    var nav = document.querySelector('.settings-index');
    if (!nav) { spy = null; return; }
    if (nav._spy) return;
    var items = [];
    Array.prototype.forEach.call(nav.querySelectorAll('a[href^="#"]'), function (a) {
      var sec = document.getElementById(a.getAttribute('href').slice(1));
      if (sec) items.push({ a: a, sec: sec });
    });
    if (!items.length) return;
    var end = document.querySelector('.settings-end');
    var pinned = null;
    function mark(cur) {
      items.forEach(function (i) {
        var on = i.a === cur.a;
        i.a.classList.toggle('active', on);
        if (on) i.a.setAttribute('aria-current', 'true'); else i.a.removeAttribute('aria-current');
      });
    }
    function run() {
      var h = window.innerHeight || 0;
      var line = Math.max(120, h * 0.3);
      if (pinned) {
        // Kept while the page scrolls to it (for up to 1.5s), then for as
        // long as it stays on screen.
        var r = pinned.sec.getBoundingClientRect();
        var shown = r.bottom > line && r.top < h;
        if (shown) pinned.seen = true;
        if (shown || (!pinned.seen && Date.now() - pinned.at < 1500)) { mark(pinned); return; }
        pinned = null;
      }
      var cur = items[0];
      items.forEach(function (i) { if (i.sec.getBoundingClientRect().top <= line) cur = i; });
      if (end && end.getBoundingClientRect().top <= h) cur = items[items.length - 1];
      mark(cur);
    }
    nav._spy = {
      run: run,
      jump: function (a) {
        var it = items.filter(function (i) { return i.a === a; })[0];
        if (!it) return false;
        var still = window.matchMedia && window.matchMedia('(prefers-reduced-motion: reduce)').matches;
        it.sec.scrollIntoView({ block: 'start', behavior: still ? 'auto' : 'smooth' });
        if (it.sec.focus) it.sec.focus({ preventScroll: true });
        if (window.history && window.history.replaceState) window.history.replaceState(null, '', '#' + it.sec.id);
        pinned = { a: it.a, sec: it.sec, at: Date.now(), seen: false };
        mark(it);
        return true;
      }
    };
    spy = nav._spy;
    if (spyIO) { spyIO.forEach(function (o) { o.disconnect(); }); spyIO = null; }
    if (typeof IntersectionObserver === 'function') {
      var again = function () { run(); };
      // Sections crossing the line at 30% of the window, and the end of the
      // form coming into view.
      var sections = new IntersectionObserver(again, { rootMargin: '0px 0px -70% 0px', threshold: [0, 1] });
      items.forEach(function (i) { sections.observe(i.sec); });
      spyIO = [sections];
      if (end) {
        var bottom = new IntersectionObserver(again, { threshold: [0] });
        bottom.observe(end);
        spyIO.push(bottom);
      }
    }
    run();
  }
  if (typeof window.addEventListener === 'function') {
    window.addEventListener('scroll', function () {
      if (!spy || spyIO) return;
      if (typeof requestAnimationFrame === 'function') requestAnimationFrame(function () { if (spy) spy.run(); });
      else spy.run();
    }, { passive: true });
  }
  document.body.addEventListener('click', function (e) {
    var a = e.target && e.target.closest && e.target.closest('.settings-index a');
    if (!a || !spy) return;
    // New tab or window: the browser's own.
    if (e.button || e.ctrlKey || e.metaKey || e.shiftKey || e.altKey) return;
    if (spy.jump(a)) e.preventDefault();
  });
  document.body.addEventListener('htmx:afterSwap', initSettingsIndex);

  document.addEventListener('DOMContentLoaded', function () {
    initTheme(); applyTab(); initBoard(); localTimes(document); markScrolled(); markIcons(); initSettingsIndex();
    var p = document.getElementById('panel');
    if (p && typeof MutationObserver === 'function') {
      new MutationObserver(syncDrawer).observe(p, { childList: true, subtree: false });
    }
    syncDrawer();
  });
})();
