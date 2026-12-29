// The top bar's menus: File, Edit, View and Help. Every item is one of the page's ACTIONS (so it shows the key you gave
// it) or a page of the app. Click opens one, moving along the bar changes it, arrows and Enter work too, Esc closes.
"use strict";
(() => {
  const act = (id, label, on = true) => ({ label: label || ACTIONS.find(a => a[0] === id)[1], key: keyOf(id), run: ACTIONS.find(a => a[0] === id)[3], on });
  const MENUS = {
    file: () => [
      act("new", "New timeline…"), act("menu", "Open…"), { label: "Duplicate…", run: () => Start.copy(S.name), on: !!S.norm }, null,
      { ...act("save"), on: !!S.dirty }, act("export", "Export video", !!S.norm), null, act("settings", "Settings…"),
    ],
    edit: () => {
      const here = editing(), some = here && !!S.range;
      return [
        { ...act("undo"), on: here && S.undo.length > 0 }, { ...act("redo"), on: here && S.redo.length > 0 }, null,
        act("addmove", "Add a move", here), act("faster", "Most speed", some), act("backline", "Back to my line", some), null,
        act("insert", "Insert ticks", here), act("deleteticks", "Delete the selected ticks", some), act("keyframe", "Yaw keyframe here", here), act("look", "Look…", here),
      ];
    },
    view: () => {
      const here = editing();
      return [
        { ...act("view3d", "3D", here), tick: !!VIS.v3d }, act("fit", "Fit the whole run", here), null,
        { label: "Large viewer", tick: LAYOUT.max, run: () => $("maxbtn").click(), on: here },
        { label: "Tick details", tick: LAYOUT.details, run: () => $("detailshead").click(), on: here },
      ];
    },
    help: () => [
      { label: "Help for this page", key: "F1", run: () => showHelp() }, { label: "Keyboard shortcuts…", run: () => { openSettings(); $("set_keys").scrollIntoView(); } },
    ],
  };
  const pop = $("barmenu"), heads = [...document.querySelectorAll("#topbar [data-menu]")];
  const editing = () => PAGE.cur === "edit" && !!S.norm;
  let open = null, items = [];

  function show(head) {
    open = head; items = MENUS[head.dataset.menu]();
    heads.forEach(h => h.classList.toggle("on", h === head));
    pop.innerHTML = items.map((it, i) => it === null ? "<hr>" : `<button data-i="${i}"${it.on === false ? " disabled" : ""}>` +
      `<span class="tick">${it.tick ? icon("check") : ""}</span><span>${esc(it.label)}</span><span class="key">${esc(it.key || "")}</span></button>`).join("");
    pop.hidden = false;
    pop.style.left = `${head.getBoundingClientRect().left}px`;
  }
  function close() { open = null; pop.hidden = true; heads.forEach(h => h.classList.remove("on")); }
  const step = (list, from, by) => list[(list.indexOf(from) + by + list.length) % list.length];

  heads.forEach(h => {
    h.addEventListener("mousedown", e => { e.preventDefault(); if (open === h) close(); else show(h); });
    h.addEventListener("mouseenter", () => { if (open && open !== h) show(h); });
  });
  pop.addEventListener("click", e => {
    const b = e.target.closest("button"); if (!b) return;
    const it = items[b.dataset.i]; close(); it.run();
  });
  document.addEventListener("mousedown", e => { if (open && !e.target.closest("#barmenu, #topbar [data-menu]")) close(); });
  window.addEventListener("blur", close);
  window.addEventListener("keydown", e => {  // before the page's shortcuts, which wait while a menu is open
    if (!open) return;
    e.preventDefault(); e.stopImmediatePropagation();
    const buttons = [...pop.querySelectorAll("button:not(:disabled)")], at = document.activeElement;
    if (e.key === "Escape") close();
    else if (e.key === "ArrowRight") show(step(heads, open, 1));
    else if (e.key === "ArrowLeft") show(step(heads, open, -1));
    else if (e.key === "ArrowDown") (buttons.includes(at) ? step(buttons, at, 1) : buttons[0])?.focus();
    else if (e.key === "ArrowUp") (buttons.includes(at) ? step(buttons, at, -1) : buttons[buttons.length - 1])?.focus();
    else if (e.key === "Enter" && buttons.includes(at)) at.click();
  }, true);
})();
