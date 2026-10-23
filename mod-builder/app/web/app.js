/* Fighter Builder -- the GUI. Vanilla JS, no build step: one state object, small render functions,
   and a JSON API (mod-builder/app/server.py). Every number shown comes from the Game Database. */
"use strict";

const S = {
  db: null, fighters: {}, slotById: {}, statType: {}, statRange: {},
  chars: [], rows: [], cur: null, tab: "identity",
  hist: [], fut: [], saveTimer: null, dirty: false,
  validation: { errors: [], warnings: [] }, validateTimer: null,
  jobs: {}, activeJob: {}, report: null,
  ui: {
    hostSearch: "", hostSort: "name", hostFilter: "all",
    statSearch: "", statChanged: false, statOther: false,
    moveFilter: "all",
    browser: { slot: null, sort: "fighter", asc: true, search: "", klass: "all", pick: null, sameScale: false, noArticles: false, order: [] },
    statSort: "group", compare: "",
  },
};

// ---- tiny DOM helpers ---------------------------------------------------------------------------
const $ = (sel, root = document) => root.querySelector(sel);
function h(tag, attrs, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v === false || v === null || v === undefined) continue;
    if (k === "class") el.className = v;
    else if (k === "style" && typeof v === "object") Object.assign(el.style, v);
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else if (k === "html") el.innerHTML = v;
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const kid of kids.flat(Infinity)) {
    if (kid === null || kid === undefined || kid === false) continue;
    el.appendChild(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  }
  return el;
}
const svgNS = "http://www.w3.org/2000/svg";
function s(tag, attrs, ...kids) {
  const el = document.createElementNS(svgNS, tag);
  for (const [k, v] of Object.entries(attrs || {})) if (v !== null && v !== undefined) el.setAttribute(k, v);
  for (const kid of kids.flat(Infinity)) if (kid !== null && kid !== undefined) el.appendChild(kid instanceof Node ? kid : document.createTextNode(String(kid)));
  return el;
}
const clone = (o) => JSON.parse(JSON.stringify(o));
const fmt = (v, d = 3) => {
  if (v === null || v === undefined || v === "") return "–";
  if (typeof v === "number") return Number.isInteger(v) ? String(v) : String(+v.toFixed(d));
  return String(v);
};
const esc = (t) => String(t).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));

async function api(path, opts = {}) {
  const headers = { "X-Fighter-Builder": "1" };
  if (opts.body) headers["Content-Type"] = "application/json";
  const r = await fetch(path, {
    method: opts.method || "GET",
    headers,
    body: opts.body ? JSON.stringify(opts.body) : undefined,
    keepalive: !!opts.keepalive,
  });
  const text = await r.text();
  let data;
  try { data = text ? JSON.parse(text) : {}; } catch { data = { error: text }; }
  if (!r.ok) throw new Error(data.error || ("HTTP " + r.status));
  return data;
}

function toast(msg, kind = "info", ms = 3200) {
  const t = h("div", { class: "toast " + kind }, msg);
  $("#toasts").appendChild(t);
  setTimeout(() => { t.style.opacity = "0"; t.style.transition = "opacity .3s"; setTimeout(() => t.remove(), 320); }, ms);
}

function modal(title, body, actions) {
  const card = $("#modal-card");
  card.innerHTML = "";
  card.appendChild(h("h2", {}, title));
  card.appendChild(typeof body === "string" ? h("p", { class: "muted" }, body) : body);
  const row = h("div", { class: "modal-actions" });
  const close = () => $("#modal").classList.add("hidden");
  for (const a of actions || [{ label: "Close" }]) {
    row.appendChild(h("button", { class: a.kind || "", onclick: () => { close(); a.run && a.run(); } }, a.label));
  }
  card.appendChild(row);
  $("#modal").classList.remove("hidden");
}
function confirmBox(title, body, label, run, kind = "primary") {
  modal(title, body, [{ label: "Cancel" }, { label, kind, run }]);
}

// ---- fighters: colour and avatar --------------------------------------------------------------
function hue(str) {
  let x = 0;
  for (const c of str) x = (x * 31 + c.charCodeAt(0)) >>> 0;
  return x % 360;
}
function fighterColour(id) {
  const f = S.fighters[id];
  return `hsl(${hue((f && f.series) || id)} 62% 48%)`;
}
function initials(name) {
  const parts = String(name).replace(/[^A-Za-z0-9 .&]/g, "").split(/[\s.&]+/).filter(Boolean);
  return ((parts[0] || "?")[0] + (parts[1] ? parts[1][0] : (parts[0] || "")[1] || "")).toUpperCase();
}
function avatar(id, size = "") {
  const f = S.fighters[id] || { name: id };
  return h("div", { class: "avatar " + size, style: { background: `linear-gradient(135deg, ${fighterColour(id)}, hsl(${(hue((f.series || id)) + 40) % 360} 60% 35%))` }, title: f.name }, initials(f.name));
}
function charAvatar(spec, size = "") {
  const c = spec.color || "#ff7a45";
  return h("div", { class: "avatar " + size, style: { background: `linear-gradient(135deg, ${c}, ${shade(c, -30)})` } }, initials(spec.name || "?"));
}
function shade(hex, pct) {
  const m = /^#?([0-9a-f]{6})$/i.exec(hex || "");
  if (!m) return hex;
  const n = parseInt(m[1], 16);
  const f = (v) => Math.max(0, Math.min(255, Math.round(v + (pct / 100) * 255)));
  return "#" + [f(n >> 16), f((n >> 8) & 255), f(n & 255)].map((v) => v.toString(16).padStart(2, "0")).join("");
}
const fname = (id) => (S.fighters[id] ? S.fighters[id].name : id || "–");

// ---- the Game Database --------------------------------------------------------------------------
// Rows the game has that no one picks (Giga Bowser, the enemy Miis, Nana beside Popo): left out of
// "the roster" a stat is measured against, so the heaviest fighter is Bowser, not Giga Bowser.
const NOT_PLAYABLE = new Set(["koopag", "miienemyf", "miienemyg", "miienemys", "nana", "element"]);
function playable(id) { return !NOT_PLAYABLE.has(id) && !!S.fighters[id]; }
// Each number field's spread over the playable roster: min, max, median, and who sits at each end.
function rangesOf(fields, rows) {
  const out = {};
  for (const f of fields) {
    if (f.type !== "float" && f.type !== "int") continue;
    const vals = Object.entries(rows).filter(([id, r]) => playable(id) && typeof r[f.name] === "number").map(([id, r]) => [r[f.name], id]).sort((a, b) => a[0] - b[0]);
    if (!vals.length) continue;
    const min = vals[0][0], max = vals[vals.length - 1][0];
    out[f.name] = { min, max, median: vals[Math.floor(vals.length / 2)][0], n: vals.length,
      minBy: vals.filter((v) => v[0] === min).map((v) => v[1]), maxBy: vals.filter((v) => v[0] === max).map((v) => v[1]) };
  }
  return out;
}
async function loadDb() {
  S.db = await api("/api/db");
  S.fighters = Object.fromEntries(S.db.fighters.map((f) => [f.id, f]));
  S.slotById = Object.fromEntries(S.db.slots.map((x) => [x.id, x]));
  S.statType = Object.fromEntries(S.db.stats.fields.map((f) => [f.name, f.type]));
  S.statRange = rangesOf(S.db.stats.fields, S.db.stats.rows);
  S.motionType = Object.fromEntries(((S.db.motion || {}).fields || []).map((f) => [f.name, f.type]));
  S.motionRange = rangesOf((S.db.motion || {}).fields || [], (S.db.motion || {}).rows || {});
  const nPlayable = S.db.fighters.filter((f) => playable(f.id)).length;
  $("#db-status").textContent = `Super Smash Bros. Ultimate ${S.db.game} · ${nPlayable} fighters`;
  $("#db-status").title = `Game Database built ${S.db.built}`;
  $("#side-foot").innerHTML = "";
  $("#side-foot").appendChild(h("div", { class: "row" }, h("span", {}, "Game Database"), h("span", { class: "spacer" }),
    h("button", { class: "small", onclick: rebuildDb, title: "Re-read the move index, fighter_param and skeletons" }, "Rebuild")));
}
async function rebuildDb() {
  const job = await api("/api/rebuild-db", { method: "POST" });
  toast("Rebuilding the Game Database…");
  followJob(job.id, async (j) => {
    if (j.state === "done") { await loadDb(); toast("Game Database rebuilt", "good"); render(); }
  });
}
// Every article file the native specials wait on, in one pull from the running game
// (fetch_articles.py): the move browser judges every special again when it is in.
async function fetchArticles() {
  let job;
  try { job = await api("/api/fetch-articles", { method: "POST" }); } catch (e) { toast(e.message, "bad"); return; }
  toast("Copying the projectile and effect files from your game. Smash must be running.", "info", 5000);
  followJob(job.id, async (j) => {
    if (j.state === "running") return;
    toast("Files from your game " + (j.state === "done" ? "copied" : "not all copied: see Jobs"), j.state === "done" ? "good" : "bad", 5000);
    S.ui.fits = {};
    try { S.fxDonors = new Set(await api("/api/effect-donors")); } catch { /* keep the old list */ }
    if (S.ui.drawerMode === "browser") drawBrowser();
    if (S.cur) renderTab();
  });
}
function hostStats(host) { return (S.db.stats.rows[host] || {}); }
function moveOf(fighter, slot) { return ((S.db.moves[fighter] || {})[slot]) || null; }

// ---- library -----------------------------------------------------------------------------------
async function loadLibrary() {
  S.chars = await api("/api/characters");
  renderLibrary();
}
function charMoves(spec) { return Object.entries(spec.moves || {}).filter(([k, v]) => v && v !== spec.host).length; }
function renderLibrary() {
  const q = $("#lib-search").value.trim().toLowerCase();
  const sort = $("#lib-sort").value;
  const hostFilter = S.ui.libHost || "";
  const tagFilter = S.ui.libTag || "";
  let list = S.chars.filter((c) => (!q || [c.name, c.name_id, fname(c.host), ...(c.tags || [])].join(" ").toLowerCase().includes(q))
    && (!hostFilter || c.host === hostFilter) && (!tagFilter || (tagFilter === "★" ? c.favourite : (c.tags || []).includes(tagFilter))));
  list.sort((a, b) => (b.favourite ? 1 : 0) - (a.favourite ? 1 : 0) || (sort === "name" ? (a.name || "").localeCompare(b.name || "")
    : sort === "host" ? fname(a.host).localeCompare(fname(b.host)) || (a.name || "").localeCompare(b.name || "")
    : sort === "moves" ? charMoves(b) - charMoves(a)
    : sort === "generated" ? (b._generated || 0) - (a._generated || 0)
    : (b._saved || 0) - (a._saved || 0)));
  const lib = $("#library");
  lib.innerHTML = "";
  const tags = [...new Set(S.chars.flatMap((c) => c.tags || []))].sort();
  if (tags.length || S.chars.some((c) => c.favourite)) {
    lib.appendChild(h("div", { class: "row", style: { padding: "0 4px 6px", gap: "4px" } },
      ["★", ...tags].map((t) => h("span", { class: "badge" + (tagFilter === t ? " ok" : ""), style: { cursor: "pointer" },
        title: t === "★" ? "favourites" : "tag", onclick: () => { S.ui.libTag = tagFilter === t ? "" : t; renderLibrary(); } }, t))));
  }
  const hosts = [...new Set(S.chars.map((c) => c.host))];
  if (hosts.length > 1) {
    lib.appendChild(h("div", { class: "row", style: { padding: "0 4px 8px", gap: "4px" } },
      h("span", { class: "badge" + (!hostFilter ? " ok" : ""), style: { cursor: "pointer" }, onclick: () => { S.ui.libHost = ""; renderLibrary(); } }, "all"),
      hosts.sort((a, b) => fname(a).localeCompare(fname(b))).map((x) => h("span", { class: "badge" + (hostFilter === x ? " ok" : ""), style: { cursor: "pointer" }, onclick: () => { S.ui.libHost = hostFilter === x ? "" : x; renderLibrary(); } }, fname(x)))));
  }
  if (!list.length) lib.appendChild(h("div", { class: "faint", style: { padding: "10px" } }, q ? "No fighter matches." : "No fighters yet."));
  list.forEach((c, i) => {
    const star = h("span", { class: "star" + (c.favourite ? " on" : ""), title: c.favourite ? "Unpin" : "Pin to the top",
      onclick: async (e) => {
        e.stopPropagation();
        const spec = await api("/api/characters/" + c.id);
        spec.favourite = !spec.favourite;
        await api("/api/characters/" + c.id, { method: "PUT", body: spec });
        if (S.cur && S.cur.id === c.id) S.cur.favourite = spec.favourite;
        await loadLibrary();
      } }, c.favourite ? "★" : "☆");
    const item = h("div", { class: "lib-item" + (S.cur && S.cur.id === c.id ? " active" : ""), style: { animationDelay: (i * 18) + "ms" }, onclick: () => openChar(c.id) },
      charAvatar(c),
      h("div", { class: "meta" },
        h("div", { class: "nm" }, c.name || c.id),
        h("div", { class: "sub" }, `${fname(c.host)}'s body · ${charMoves(c)} move${charMoves(c) === 1 ? "" : "s"}`),
        h("div", { class: "badges" },
          c._generated && !c._stale ? h("span", { class: "badge ok", title: "Made into a mod as it is now: Make mod packs it at once" }, "ready")
            : c._generated ? h("span", { class: "badge warn", title: "Changed since it was last made: Make mod makes it again first" }, "changed")
            : h("span", { class: "badge", title: "Not made into a mod yet" }, "new"),
          (c.tags || []).slice(0, 2).map((t) => h("span", { class: "badge" }, t)))), star);
    lib.appendChild(item);
  });
}

function freeBase(host, exceptId, n) {
  // The first eight-wide (or n-wide) range that fits under 127 and overlaps no row on this host:
  // the built-in rows on the card, then every other character in the library.
  const want = Math.max(1, n || (S.cur && S.cur.id === exceptId ? S.cur.colours : 8) || 8);
  const taken = [];
  for (const r of S.rows) if (r.host === host) taken.push([Math.min(...r.costumes), Math.max(...r.costumes)]);
  for (const c of S.chars) if (c.host === host && c.id !== exceptId) taken.push([c.base, c.base + (c.colours || 1) - 1]);
  const free = (b) => b >= 8 && b + want - 1 <= 127 && !taken.some(([lo, hi]) => !(b + want - 1 < lo || b > hi));
  for (const b of [120, 112, 104, 96, 88, 80, 72, 64, 56, 48, 40, 32, 24, 16, 8]) if (free(b)) return b;
  for (let b = 8; b + want - 1 <= 127; b++) if (free(b)) return b;
  return 120;
}

function slugify(s) { return (s || "").toLowerCase().replace(/[^a-z0-9]+/g, "").replace(/^[0-9]+/, "").slice(0, 24) || "custom"; }
function uniqueId(base) {
  // The server takes ids of at most 41 characters: room is left for a numeric suffix.
  base = (base || "fighter").slice(0, 36);
  let id = base, n = 2;
  while (S.chars.some((c) => c.id === id)) id = base + n++;
  return id;
}
// A new fighter gets every move the builder can carry over: specials that run their own fighter's
// code, the objects they throw, and their own effects. Each can be turned off under Advanced.
const DEFAULT_OPTIONS = { native_specials: true, remap_statuses: true, clone_articles: true, effects: "source" };
const PALETTE = ["#ff7a45", "#e84393", "#6c5ce7", "#0984e3", "#00b894", "#fdcb6e", "#d63031", "#2d3436", "#a29bfe", "#55efc4", "#fab1a0", "#74b9ff"];

async function newChar(preset) {
  let spec;
  if (preset) {
    spec = clone(preset);
    spec.id = uniqueId(slugify(spec.name_id || spec.name));
    spec.name_id = uniqueNameId(spec.name_id || spec.id);
    spec.base = freeBase(spec.host, spec.id);
  } else {
    const host = "mario";
    const name = "New fighter";
    const id = uniqueId("fighter");
    spec = { id, name, name_id: uniqueNameId("newfighter"), host, base: freeBase(host, id), colours: 8, moves: {}, stats: {},
             color: PALETTE[S.chars.length % PALETTE.length], tags: [], notes: "", options: clone(DEFAULT_OPTIONS) };
  }
  try {
    await api("/api/characters/" + spec.id, { method: "PUT", body: spec });
    await loadLibrary();
    await openChar(spec.id);
    toast(preset ? "Started from " + (preset.name || "the example") : "New fighter made", "good");
  } catch (e) { toast("Could not create it: " + e.message, "bad"); }
}
// exceptId: the character being renamed, whose own name id is free to keep. Every other caller
// (new, duplicate, import, preset) makes a NEW character, for which every existing one is taken.
function uniqueNameId(base, exceptId) {
  base = slugify(base).slice(0, 21);
  const vanilla = new Set(S.db.fighters.map((f) => f.id));
  const taken = new Set([...S.rows.map((r) => r.name_id), ...S.chars.filter((c) => c.id !== exceptId).map((c) => c.name_id)]);
  let id = base, n = 2;
  while (taken.has(id) || vanilla.has(id)) id = base + n++;
  return id;
}

async function openChar(id) {
  if (S.dirty) await saveNow();
  let spec;
  try { spec = await api("/api/characters/" + id); } catch (e) { toast("Could not open it: " + e.message, "bad"); return; }
  S.cur = spec;
  S.hist = []; S.fut = [];
  S.report = null;
  $("#empty").classList.add("hidden");
  $("#editor").classList.remove("hidden");
  try { S.report = await api("/api/report/" + id); } catch { S.report = null; }
  renderLibrary();
  render();
  validateSoon();
}

// Every edit goes through here: history for undo, autosave, live validation.
function edit(fn, opts = {}) {
  if (!S.cur) return;
  S.hist.push(clone(S.cur));
  if (S.hist.length > 200) S.hist.shift();
  S.fut = [];
  fn(S.cur);
  markDirty();
  if (!opts.quiet) render();
  else renderHeader();
}
function markDirty() {
  S.dirty = true;
  S.rev = (S.rev || 0) + 1;
  $("#save-state").textContent = "unsaved";
  $("#save-state").classList.add("dirty");
  clearTimeout(S.saveTimer);
  S.saveTimer = setTimeout(saveNow, 700);
  validateSoon();
}
// True when what is on screen is on disk. An edit made while the PUT was in flight bumps S.rev, so
// the save that finishes does not mark it saved: it is saved by the next round instead.
async function saveNow(opts = {}) {
  if (!S.cur) return true;
  if (!S.dirty) return true;
  clearTimeout(S.saveTimer);
  const spec = clone(S.cur), rev = S.rev;
  try {
    const meta = await api("/api/characters/" + spec.id, { method: "PUT", body: spec, keepalive: !!opts.unloading });
    const i = S.chars.findIndex((c) => c.id === spec.id);
    if (i >= 0) S.chars[i] = Object.assign({}, S.chars[i], spec, meta);
    if (S.rev === rev) {
      S.dirty = false;
      $("#save-state").textContent = "saved";
      $("#save-state").classList.remove("dirty");
    } else {
      S.saveTimer = setTimeout(saveNow, 300);
    }
    renderLibrary();
    if (S.tab === "build" && S.cur && S.cur.id === spec.id) renderTab();
    return S.rev === rev;
  } catch (e) { toast("Save failed: " + e.message, "bad"); return false; }
}
function undo() { if (!S.hist.length) return; S.fut.push(clone(S.cur)); S.cur = S.hist.pop(); markDirty(); render(); toast("Undone", "info", 1200); }
function redo() { if (!S.fut.length) return; S.hist.push(clone(S.cur)); S.cur = S.fut.pop(); markDirty(); render(); toast("Redone", "info", 1200); }

function validateSoon() {
  clearTimeout(S.validateTimer);
  S.validateTimer = setTimeout(async () => {
    if (!S.cur) return;
    try { S.validation = await api("/api/validate", { method: "POST", body: S.cur }); } catch (e) { S.validation = { errors: [e.message], warnings: [] }; }
    renderHeader();
    if (S.tab === "build" || S.tab === "identity") renderTab();
  }, 250);
}

// ---- header & tabs -----------------------------------------------------------------------------
function render() {
  if (!S.cur) return;
  renderHeader();
  renderTab();
}
function applyAccent(col) {
  const root = document.documentElement.style;
  if (!col) { root.removeProperty("--accent"); root.removeProperty("--accent2"); root.removeProperty("--accent-ink"); return; }
  const m = /^#?([0-9a-f]{6})$/i.exec(col);
  if (!m) return;
  const n = parseInt(m[1], 16), r = n >> 16, g = (n >> 8) & 255, b = n & 255;
  const lum = (0.2126 * r + 0.7152 * g + 0.0722 * b) / 255;
  root.setProperty("--accent", col);
  root.setProperty("--accent2", shade(col, lum > 0.6 ? -12 : 14));
  root.setProperty("--accent-ink", lum > 0.55 ? "#141414" : "#ffffff");
}
function renderHeader() {
  const c = S.cur;
  applyAccent(c.color);
  const av = $("#char-avatar");
  av.innerHTML = "";
  av.appendChild(charAvatar(c, "l"));
  const nameEl = $("#char-name");
  if (document.activeElement !== nameEl) nameEl.value = c.name || "";
  $("#char-sub").textContent = `${fname(c.host)}'s body · ${c.colours} colour${c.colours > 1 ? "s" : ""} · ${charMoves(c)} move${charMoves(c) === 1 ? "" : "s"} from other fighters`;
  $("#pill-moves").textContent = charMoves(c);
  $("#pill-moves").classList.toggle("on", charMoves(c) > 0);
  const nStats = Object.keys(c.stats || {}).length + Object.keys(c.motion || {}).length;
  $("#pill-stats").textContent = nStats;
  $("#pill-stats").classList.toggle("on", nStats > 0);
  const e = S.validation.errors.length, w = S.validation.warnings.length;
  $("#pill-build").textContent = e ? `${e} to fix` : "ready";
  $("#pill-build").className = "pill" + (e ? "" : " on");
  $("#btn-undo").disabled = !S.hist.length;
  $("#btn-redo").disabled = !S.fut.length;
  for (const b of document.querySelectorAll("#tabs button")) b.classList.toggle("active", b.dataset.tab === S.tab);
}
function setTab(t) { S.tab = t; renderHeader(); renderTab(); }
function focusSig(el) {
  return [el.tagName, el.type || "", el.getAttribute("placeholder") || "", el.getAttribute("aria-label") || "", el.getAttribute("title") || "", el.className || ""].join("|");
}
function renderTab() {
  const body = $("#tab-body");
  // The focused control, by its signature and its place among controls like it: found again after
  // the render, so typing in a field that re-renders the tab keeps the field, its text and the caret.
  const ae = document.activeElement;
  let keep = null;
  if (ae && body.contains(ae) && /^(INPUT|TEXTAREA|SELECT)$/.test(ae.tagName)) {
    const sig = focusSig(ae);
    const same = [...body.querySelectorAll(ae.tagName)].filter((x) => focusSig(x) === sig);
    keep = { sig, tag: ae.tagName, i: same.indexOf(ae), value: ae.value, a: ae.selectionStart, b: ae.selectionEnd, text: /^(text|search|textarea|)$/.test(ae.type || "") };
  }
  body.innerHTML = "";
  if (!keep) { body.style.animation = "none"; void body.offsetWidth; body.style.animation = ""; }
  const fn = { identity: tabIdentity, moves: tabMoves, stats: tabStats, overview: tabOverview, build: tabBuild }[S.tab];
  body.appendChild(fn());
  if (S.ui.drawerMode === "stats" && !$("#drawer").classList.contains("hidden")) drawAdvancedStats();
  if (keep) {
    const same = [...body.querySelectorAll(keep.tag)].filter((x) => focusSig(x) === keep.sig);
    const el = same[keep.i];
    if (el) {
      if (keep.text) el.value = keep.value;
      el.focus({ preventScroll: true });
      try { if (keep.text) el.setSelectionRange(keep.a, keep.b); } catch { /* not a text control */ }
    }
  }
}

// ---- Identity ----------------------------------------------------------------------------------
function tabIdentity() {
  const c = S.cur;
  const host = S.fighters[c.host] || {};
  const mine = S.validation.errors.filter((e) => /name|costume|colour|host/i.test(e));
  const left = h("div", {},
    h("div", { class: "panel" },
      h("h3", {}, "Name and colour"),
      field("Name", h("input", { value: c.name || "", maxlength: 40, oninput: (e) => edit((x) => { x.name = e.target.value; }, { quiet: true }) }),
        "Shown on the character select screen and the victory screen."),
      field("Colour", h("div", { class: "swatches" }, PALETTE.map((p) => h("div", { class: "swatch" + (c.color === p ? " on" : ""), style: { background: p }, title: p, onclick: () => edit((x) => { x.color = p; }) })),
        h("input", { type: "color", value: c.color || "#ff7a45", oninput: (e) => edit((x) => { x.color = e.target.value; }, { quiet: true }), title: "Any colour" })),
        "This app's colour for it: its card and its place in your list."),
      field("Colours to pick from", h("div", { class: "row" },
        h("input", { type: "range", min: 1, max: 8, value: c.colours,
          oninput: (e) => { edit((x) => { x.colours = +e.target.value; }, { quiet: true }); e.target.nextSibling.textContent = e.target.value; },
          onchange: () => { edit((x) => { x.base = freeBase(x.host, x.id, x.colours); }, { quiet: true }); renderTab(); } }),
        h("b", {}, c.colours)), "How many colours it has on the select screen, so this many players can pick it in one match. Each wears one of " + fname(c.host) + "'s outfits."),
      h("div", { class: "colour-strip" }, Array.from({ length: c.colours }, (_, k) =>
        h("span", { class: "colour-chip" }, h("b", {}, "Colour " + (k + 1)), " wears ", fname(c.host), "'s outfit " + (Math.min(k, (host.costumes || []).length - 1) + 1)))),
      field("Tags", h("input", { value: (c.tags || []).join(", "), placeholder: "e.g. heavy, zoner", oninput: (e) => edit((x) => { x.tags = e.target.value.split(",").map((t) => t.trim()).filter(Boolean); }, { quiet: true }) })),
      field("Notes", h("textarea", { rows: 3, style: { width: "100%" }, oninput: (e) => edit((x) => { x.notes = e.target.value; }, { quiet: true }) }, c.notes || ""))),
    h("details", { class: "panel advanced" },
      h("summary", {}, "Advanced"),
      field("Internal name", h("div", { class: "row" },
        h("input", { value: c.name_id, maxlength: 24, class: "mono", oninput: (e) => edit((x) => { x.name_id = e.target.value.toLowerCase().replace(/[^a-z0-9]/g, ""); }, { quiet: true }) }),
        h("button", { class: "small", onclick: () => edit((x) => { x.name_id = uniqueNameId(x.name, x.id); }) }, "From the name")),
        "The name its files use. Lowercase letters and digits; each fighter needs its own."),
      field("Costume slots", h("div", { class: "row" },
        h("input", { type: "number", min: 8, max: 127, value: c.base, style: { width: "90px" }, onchange: (e) => edit((x) => { x.base = Math.max(8, Math.min(127, +e.target.value || 120)); }) }),
        h("span", { class: "muted" }, "to " + (c.base + c.colours - 1)),
        h("button", { class: "small", onclick: () => edit((x) => { x.base = freeBase(x.host, x.id); }) }, "Find free slots")),
        "Its colours are added to " + fname(c.host) + " as new costume slots (c" + c.base + "–c" + (c.base + c.colours - 1) + "), past " + fname(c.host) + "'s own eight, so " + fname(c.host) + " is untouched. Two fighters on the same body need different slots.")));
  if (mine.length) left.insertBefore(h("div", {}, mine.map((e) => h("div", { class: "msg err" }, e))), left.firstChild);
  const right = h("div", {}, hostPicker(), hostPanel());
  return h("div", { class: "grid2" }, left, right);
}
function optionsPanel() {
  const c = S.cur;
  const o = c.options || {};
  const setOpt = (k, v) => edit((x) => { x.options = x.options || {}; if (v === undefined) delete x.options[k]; else x.options[k] = v; });
  const mul = (k, label, hint) => {
    const v = o[k] ?? 1.0;
    const out = h("b", { class: "mono" }, "×" + v.toFixed(2));
    return field(label, h("div", { class: "row" },
      h("input", { type: "range", min: 0.25, max: 2.5, step: 0.05, value: v, oninput: (e) => { out.textContent = "×" + (+e.target.value).toFixed(2); },
        onchange: (e) => setOpt(k, +e.target.value === 1 ? undefined : +e.target.value) }), out,
      v !== 1 ? h("button", { class: "small ghost", title: "Back to each move's own", onclick: () => setOpt(k, undefined) }, "↺") : null), hint);
  };
  const toggle = (k, label, hint, on = !!o[k]) => field(label, h("label", { class: "row" },
    h("input", { type: "checkbox", checked: on, onchange: (e) => setOpt(k, e.target.checked ? true : false) }), on ? "On" : "Off"), hint);
  return h("details", { class: "panel advanced", open: S.ui.optsOpen || false, ontoggle: (e) => { S.ui.optsOpen = e.target.open; } },
    h("summary", {}, "Advanced move options"),
    mul("damage_mul", "Damage", "Multiplies the damage of every move taken from another fighter. ×1 keeps each move's own."),
    mul("kbg_mul", "Knockback", "Multiplies how much harder those moves launch as damage builds up."),
    field("Effects", h("select", { onchange: (e) => setOpt("effects", e.target.value === "sys" ? "sys" : "source") },
      h("option", { value: "source", selected: o.effects === "source" }, "Each move's own effects"),
      h("option", { value: "sys", selected: o.effects !== "source" }, "Only the game's shared effects")),
      o.effects === "source"
        ? "The flames, sparks and trails each move has on its own fighter. Available for: " +
          ([...(S.fxDonors || [])].map(fname).join(", ") || "none yet: their effect files come from your copy of the game (Make mod → Advanced)") + ". Others use the game's shared hit sparks."
        : "Hit sparks, smoke and flashes only. Each move's own glows and trails are left out."),
    toggle("native_specials", "Specials", "On: a special runs exactly as it does on its own fighter, when its fighter's code can run on this body. Off: specials keep " + fname(c.host) + "'s.", o.native_specials !== false && !!o.native_specials),
    o.native_specials ? toggle("remap_statuses", "Specials that clash", "Some specials share the game's internal numbering with this body's own moves. On: they're given free numbers so both work. Off: those keep " + fname(c.host) + "'s.") : null,
    // needs.COMMANDS: the fighters whose specials have stick-motion versions the builder can bring.
    o.native_specials && (SPECIAL_SLOTS.some((s) => ["ryu", "ken", "dolly"].includes((c.moves || {})[s])) || S.db.slots.some((x) => isCommandSlot(x.id) && (c.moves || {})[x.id]))
      ? toggle("command_inputs", "Fighting-game inputs", "Experimental, not yet tried on a console. On: Ryu's, Ken's and Terry's specials also come out with their stick motions, as their stronger input versions (quarter circle for Hadoken, Z motion for Shoryuken, charge down then up for Rising Tackle), and the command attacks you added come out with theirs (Z motion and A for Wind God Fist). Off: the button versions only, and no command attacks.")
      : null,
    toggle("clone_articles", "Projectiles and props", "On: the fireballs, arrows and other objects moves throw come with them. Off: those moves are left without them."),
    field("Fit moves to this body", h("label", { class: "row" },
      h("input", { type: "checkbox", checked: o.scale_hitboxes !== false, onchange: (e) => setOpt("scale_hitboxes", e.target.checked ? undefined : false) }), o.scale_hitboxes !== false ? "On" : "Off"),
      "On: a move reaches as far, for this body's size, as it does on its own fighter. Off: it keeps its fighter's reach."));
}
function field(label, input, hint) {
  return h("div", { class: "field" }, h("label", {}, label), input, hint ? h("div", { class: "hint" }, hint) : null);
}
function hostPicker() {
  const c = S.cur, u = S.ui;
  const grid = h("div", { class: "fighter-grid" });
  const draw = () => {
    grid.innerHTML = "";
    let list = S.db.fighters.filter((f) => f.has_stats || f.host === "ok");
    const q = u.hostSearch.toLowerCase();
    if (q) list = list.filter((f) => (f.name + " " + f.id + " " + f.series).toLowerCase().includes(q));
    if (u.hostFilter === "ok") list = list.filter((f) => f.host === "ok");
    list.sort((a, b) => u.hostSort === "scale" ? (b.scale || 0) - (a.scale || 0)
      : u.hostSort === "weight" ? (b.weight || 0) - (a.weight || 0)
      : u.hostSort === "series" ? (a.series || "").localeCompare(b.series || "") || a.name.localeCompare(b.name)
      : a.name.localeCompare(b.name));
    for (const f of list) {
      grid.appendChild(h("div", {
        class: "fighter-card" + (f.id === c.host ? " on" : "") + (f.host === "refused" ? " refused" : ""),
        role: "button", tabindex: 0, "aria-pressed": f.id === c.host ? "true" : "false", "aria-label": f.name + (f.host === "refused" ? " (cannot host)" : ""),
        onkeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); e.currentTarget.click(); } },
        title: f.host_note || `${f.name}: size ${fmt(f.scale, 2)}×, weight ${fmt(f.weight)}`,
        onclick: () => {
          if (f.host === "refused") { toast(f.name + "'s body can't be used: " + f.host_note, "warn"); return; }
          if (f.id === c.host) return;
          const ported = charMoves(c);
          const go = () => edit((x) => { x.host = f.id; x.base = freeBase(f.id, x.id); });
          if (ported) confirmBox("Use " + f.name + "'s body?", "Your " + ported + " moves stay, fitted to " + f.name + "'s size.", "Use this body", go);
          else go();
        },
      }, avatar(f.id, "s"), h("div", {}, h("div", { class: "fn" }, f.name), h("div", { class: "fs" }, `${f.series || ""} · ${fmt(f.scale, 2)}× · ${fmt(f.weight, 0)}`))));
    }
  };
  const tb = h("div", { class: "toolbar" },
    h("input", { type: "search", placeholder: "Search fighters", value: u.hostSearch, oninput: (e) => { u.hostSearch = e.target.value; draw(); } }),
    h("select", { onchange: (e) => { u.hostSort = e.target.value; draw(); } },
      [["name", "name"], ["series", "series"], ["scale", "size"], ["weight", "weight"]].map(([v, l]) => h("option", { value: v, selected: u.hostSort === v }, "Sort: " + l))),
    h("select", { onchange: (e) => { u.hostFilter = e.target.value; draw(); } },
      h("option", { value: "all", selected: u.hostFilter === "all" }, "All bodies"),
      h("option", { value: "ok", selected: u.hostFilter === "ok" }, "No caveats only")));
  draw();
  return h("div", { class: "panel" }, h("h3", {}, "Body"), h("p", { class: "muted", style: { margin: "0 0 8px" } }, "Your fighter looks like this fighter, in its outfits."), tb, grid);
}
function hostPanel() {
  const f = S.fighters[S.cur.host];
  if (!f) return h("div");
  const st = hostStats(f.id);
  return h("div", { class: "panel" },
    h("h3", {}, "Its body"),
    h("div", { class: "row" }, avatar(f.id, "l"), h("div", {}, h("div", { style: { fontWeight: 700, fontSize: "17px" } }, f.name), h("div", { class: "muted" }, f.series))),
    f.host_note ? h("div", { class: "msg warn" }, f.host_note) : null,
    h("div", { class: "grid3", style: { marginTop: "10px" } },
      kv("Size", fmt(f.scale, 2) + "×"), kv("Weight", fmt(st.weight)), kv("Outfits", (f.costumes || []).length),
      kv("Run speed", fmt(st.run_speed_max)), kv("Air speed", fmt(st.air_speed_x_stable)), kv("Fall speed", fmt(st.air_speed_y_stable)),
      kv("Jump", fmt(st.jump_y)), kv("Gravity", fmt(st.air_accel_y)), kv("Jumps", fmt(st.jump_count_max))));
}
function kv(k, v) { return h("div", { class: "panel", style: { padding: "8px 10px" } }, h("div", { class: "faint", style: { fontSize: "11px" } }, k), h("div", { style: { fontWeight: 700, fontSize: "16px" } }, v)); }

/// ---- Moves -------------------------------------------------------------------------------------
const SPECIAL_SLOTS = ["neutralb", "sideb", "upb", "downb"];
// Moves entered by a stick motion that have no slot of their own (catalog.COMMAND_SLOTS: Kazuya's
// Wind God Fists). On another body each is ADDED beside that body's moves, so an empty one is
// "none", not the body's own; they run natively, like specials, and need "Fighting-game inputs".
const COMMAND_GROUP = "Command attacks";
const isCommandSlot = (id) => ((S.slotById || {})[id] || {}).group === COMMAND_GROUP;
const nativeSlot = (id) => SPECIAL_SLOTS.includes(id) || isCommandSlot(id);
// The server's verdict on every special of a slot for this body (/api/fits), fetched once per
// (body, slot) and kept: { fighter: {fit, plain, beta, why} }.
function fitsFor(slotId, host = S.cur.host) {
  const key = host + "/" + slotId;
  S.ui.fits = S.ui.fits || {};
  if (S.ui.fits[key] === undefined) {
    S.ui.fits[key] = null;
    api("/api/fits/" + key).then((f) => {
      S.ui.fits[key] = f;
      if (S.cur && S.cur.host === host) {
        if (S.ui.drawerMode === "browser") drawBrowser();
        if (S.tab === "moves" || S.tab === "overview") renderTab();
      }
    }).catch(() => { delete S.ui.fits[key]; });
  }
  return S.ui.fits[key];
}
// What a slot will do in the finished mod, in words: {kind: host|ok|new|no|wait, text, why}.
function slotState(slotId, c = S.cur) {
  const src = (c.moves || {})[slotId];
  if (!src || src === c.host) return isCommandSlot(slotId) ? { kind: "host", none: true, text: "none yet" } : { kind: "host", text: fname(c.host) + "'s own" };
  return moveVerdict(src, slotId, c);
}
// What fighter `src`'s move in a slot would do on this character.
function moveVerdict(src, slotId, c = S.cur) {
  if (src === c.host) return { kind: "host", text: fname(c.host) + "'s own" };
  const m = moveOf(src, slotId);
  const keep = (why) => ({ kind: "no", text: isCommandSlot(slotId) ? "not added" : "keeps " + fname(c.host) + "'s", why });
  if (!m) return keep(fname(src) + " has no such move");
  if (!m.anim_local) return keep(fname(src) + "'s animations aren't on this computer yet");
  const tr = troubleOf(src, slotId);
  if (m.klass !== 3) {
    if (tr && tr.lost > 0) return { kind: "part", text: "from " + fname(src), why: tr.text };
    return { kind: "ok", text: "from " + fname(src), why: tr ? tr.text : "" };
  }
  if (!nativeSlot(slotId)) return keep("This move isn't supported yet");
  const o = c.options || {};
  if (!o.native_specials) return keep("Specials are off (Moves, Advanced move options)");
  if (isCommandSlot(slotId) && !o.command_inputs) return keep("Fighting-game inputs are off (Moves, Advanced move options)");
  const fits = fitsFor(slotId, c.host);
  if (!fits) return { kind: "wait", text: "from " + fname(src), why: "checking whether it works on " + fname(c.host) + "…" };
  const f = fits[src];
  if (!f) return keep("Not supported yet");
  if (f.fit === "blocked") return keep(f.plain || "Not supported yet");
  if (f.fit === "remap" && !o.remap_statuses) return keep("It clashes with one of " + fname(c.host) + "'s moves (Advanced: Specials that clash)");
  if (/objects cloned|ItemModule/.test(f.why || "") && !o.clone_articles) return keep("Its projectile is off (Advanced: Projectiles and props)");
  // Runs, but a part its own fighter's engine code drives may never happen here (server.fits, `missing`).
  if (f.missing) return { kind: "part", text: "from " + fname(src), why: f.missing + (tr ? ". " + tr.text : "") };
  return { kind: f.beta ? "new" : "ok", text: "from " + fname(src), why: (f.beta ? "Works, using parts not yet tested on a console" : "Works") + (tr ? ". " + tr.text : "") };
}
// A move that leans on something only its own fighter has (trouble.py's scan and notes): null, or
// {short, text, lost} -- lost: how many of its hitboxes don't survive on another body.
function troubleOf(fid, slotId) {
  const t = (S.trouble || {})[fid];
  if (!t) return null;
  const rows = (t.moves || {})[slotId] || [];
  // Against the move as its fighter plays it with the system off (trouble.lost_slots): an Arsene or
  // ink version can't fire on another body, and isn't counted as lost.
  const boxes = rows.reduce((a, r) => a + ((r.boxes_off || r.boxes) || 0), 0), kept = rows.reduce((a, r) => a + (r.kept || 0), 0);
  const gone = rows.some((r) => r.script === null);
  const lost = gone ? boxes || 1 : boxes - kept;
  const sys = t.system;
  const special = SPECIAL_SLOTS.includes(slotId);
  if (!lost && !(sys && (rows.length || special))) return null;
  const parts = [];
  if (lost > 0) parts.push(gone ? "This move doesn't come over at all." : `${lost} of its ${boxes} hitboxes don't come over to another body.`);
  if (sys) parts.push(sys.name + ": " + sys.porting);
  return { short: sys ? sys.name.replace(/^.*?'s /, "") : "partly", text: parts.join(" "), lost: Math.max(0, lost), boxes };
}
function stateChip(st) {
  const label = st.none ? "—" : { host: "own", ok: "✓", new: "✓ new", part: "◐ partly", no: "✕", wait: "…" }[st.kind];
  return h("span", { class: "state " + st.kind, title: st.why || st.text || "" }, label);
}
function tabMoves() {
  const c = S.cur;
  const wrap = h("div", {});
  for (const sl of S.db.slots) {
    if (nativeSlot(sl.id)) fitsFor(sl.id);
  }
  const fill = h("select", { onchange: (e) => { const f = e.target.value; e.target.value = ""; if (f) fillFrom(f); } },
    h("option", { value: "" }, "Every move from…"),
    S.db.fighters.filter((f) => f.source === "ok" && playable(f.id)).sort((a, b) => a.name.localeCompare(b.name)).map((f) => h("option", { value: f.id }, f.name)));
  wrap.appendChild(h("div", { class: "toolbar" },
    fill,
    h("button", { onclick: () => edit((x) => { x.moves = {}; }) }, "All back to " + fname(c.host) + "'s"),
    h("button", { onclick: randomize, title: "A random move in every slot, from moves that work on " + fname(c.host) }, "Surprise me"),
    h("span", { class: "spacer" }),
    h("div", { class: "row", style: { gap: "0" } },
      ["cards", "table"].map((v) => h("button", { class: "small" + (S.ui.moveView === v || (!S.ui.moveView && v === "cards") ? " primary" : ""),
        onclick: () => { S.ui.moveView = v; renderTab(); } }, v === "cards" ? "Cards" : "Table"))),
    h("select", { onchange: (e) => { S.ui.moveFilter = e.target.value; renderTab(); } },
      [["all", "Every move"], ["ported", "From other fighters"], ["host", fname(c.host) + "'s own"], ["no", "Keeping " + fname(c.host) + "'s"]]
        .map(([v, l]) => h("option", { value: v, selected: S.ui.moveFilter === v }, l)))));
  const shownBy = (st) => S.ui.moveFilter === "ported" ? st.kind !== "host" : S.ui.moveFilter === "host" ? st.kind === "host"
    : S.ui.moveFilter === "no" ? st.kind === "no" : true;
  if (S.ui.moveView === "table") {
    wrap.appendChild(movesTable(shownBy));
    wrap.appendChild(optionsPanel());
    return wrap;
  }
  for (const group of S.db.slot_groups) {
    const slots = S.db.slots.filter((x) => x.group === group);
    const grid = h("div", { class: "slot-grid" });
    let shown = 0;
    slots.forEach((slot, i) => {
      const st = slotState(slot.id);
      if (!shownBy(st)) return;
      shown++;
      const src = (c.moves || {})[slot.id];
      const ported = src && src !== c.host;
      // What plays: the chosen move, or the host's where it is kept.
      const playsFrom = st.kind === "no" ? c.host : (ported ? src : c.host);
      const m = moveOf(playsFrom, slot.id);
      const notes = slotWarnings(slot.id);
      grid.appendChild(h("div", {
        class: "slot-card " + st.kind, style: { animationDelay: (i * 15) + "ms" },
        role: "button", tabindex: 0, "aria-label": slot.label + ": " + st.text,
        onclick: () => openBrowser(slot.id), onkeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); openBrowser(slot.id); } },
        title: "Pick any fighter's " + slot.label,
      },
        h("div", { class: "sl" }, h("span", {}, slot.label),
          h("span", { class: "row", style: { gap: "6px" } }, notes.length ? h("span", { class: "icon-warn", title: notes.join("\n") }, "ⓘ " + notes.length) : null, stateChip(st))),
        isCommandSlot(slot.id) && !ported
          ? h("div", { class: "src" }, h("span", { class: "muted" }, "Pick one to add it to " + fname(c.host)))
          : h("div", { class: "src" }, avatar(ported ? src : c.host, "s"), h("span", {}, fname(ported ? src : c.host))),
        st.kind === "no" ? h("div", { class: "why" }, st.why + (isCommandSlot(slot.id) ? ", so it isn't added" : ", so " + fname(c.host) + "'s plays")) : null,
        m ? h("div", { class: "stats-line" },
          h("span", { title: "The first frame it can hit" }, "hits ", h("b", {}, fmt(m.first_active))),
          h("span", { title: "The first frame you can act again" }, "ends ", h("b", {}, fmt(m.faf))),
          h("span", {}, "dmg ", h("b", {}, fmt(m.max_damage, 1))))
          : h("div", { class: "stats-line" }, h("span", {}, isCommandSlot(slot.id) ? "Entered with a stick motion" : fname(playsFrom) + " has no such move"))));
    });
    const groupFill = h("select", { class: "small", style: { padding: "2px 6px", fontSize: "12px" }, title: "Every move of this group from one fighter",
      onchange: (e) => { const f = e.target.value; e.target.value = ""; if (f) fillGroup(group, f); } },
      h("option", { value: "" }, "All from…"),
      S.db.fighters.filter((f) => f.source === "ok" && playable(f.id) && slots.some((x) => moveOf(f.id, x.id))).sort((a, b) => a.name.localeCompare(b.name))
        .map((f) => h("option", { value: f.id }, f.name)));
    if (shown) wrap.appendChild(h("div", { class: "slot-group" }, h("div", { class: "group-title" },
      h("h4", {}, group, h("span", { class: "pill" }, slots.filter((x) => slotState(x.id).kind !== "host").length + "/" + slots.length)),
      h("span", { class: "spacer" }), groupFill), grid));
  }
  wrap.appendChild(h("div", { class: "legend", style: { margin: "4px 0 14px" } },
    h("span", {}, stateChip({ kind: "ok" }), " works"),
    h("span", {}, stateChip({ kind: "new" }), " works, using parts not yet tested on a console"),
    h("span", {}, stateChip({ kind: "part" }), " some of it doesn't come over (hover for what)"),
    h("span", {}, stateChip({ kind: "no" }), " can't be carried over yet, so " + fname(c.host) + "'s plays"),
    h("span", {}, stateChip({ kind: "host" }), " " + fname(c.host) + "'s own")));
  wrap.appendChild(optionsPanel());
  return wrap;
}
function movesTable(shownBy) {
  const c = S.cur;
  const sort = S.ui.moveSort || { key: "order", asc: true };
  const rows = S.db.slots.map((slot, i) => {
    const src = (c.moves || {})[slot.id];
    const ported = src && src !== c.host;
    const st = slotState(slot.id);
    const m = moveOf(ported ? src : c.host, slot.id), hm = moveOf(c.host, slot.id);
    return { i, slot, src: ported ? src : c.host, ported, st, m, hm, notes: slotWarnings(slot.id) };
  }).filter((r) => shownBy(r.st));
  const val = { order: (r) => r.i, slot: (r) => r.slot.label, source: (r) => fname(r.src), start: (r) => r.m ? r.m.first_active : null,
    faf: (r) => r.m ? r.m.faf : null, dmg: (r) => r.m ? r.m.max_damage : null, works: (r) => ["ok", "new", "wait", "no", "host"].indexOf(r.st.kind) };
  rows.sort((a, b) => {
    const x = val[sort.key](a), y = val[sort.key](b);
    const r = typeof x === "string" ? x.localeCompare(y) : ((x ?? Infinity) - (y ?? Infinity));
    return sort.asc ? r : -r;
  });
  const cols = [["slot", "Move"], ["source", "From"], ["start", "Hits on"], ["faf", "Ends"], ["dmg", "Damage"], ["works", "Works"], ["order", "Notes"]];
  const delta = (v, hv, lower) => (typeof v !== "number" || typeof hv !== "number" || v === hv) ? null :
    h("span", { style: { color: (lower ? v < hv : v > hv) ? "var(--good)" : "var(--bad)", fontSize: "11px", marginLeft: "4px" } }, (v > hv ? "+" : "") + fmt(v - hv, 1));
  const t = h("table", { class: "data" });
  t.appendChild(h("thead", {}, h("tr", {}, cols.map(([k, l]) => h("th", { class: sort.key === k ? "sorted" + (sort.asc ? " asc" : "") : "",
    onclick: () => { S.ui.moveSort = { key: k, asc: sort.key === k ? !sort.asc : true }; renderTab(); } }, l)))));
  t.appendChild(h("tbody", {}, rows.map((r) => h("tr", { style: { cursor: "pointer" }, onclick: () => openBrowser(r.slot.id) },
    h("td", {}, r.slot.label, h("div", { class: "faint", style: { fontSize: "11px" } }, r.slot.group)),
    h("td", {}, h("div", { class: "row" }, avatar(r.src, "s"), fname(r.src))),
    h("td", { class: "num" }, r.m ? fmt(r.m.first_active) : "–", r.ported && r.m && r.hm ? delta(r.m.first_active, r.hm.first_active, true) : null),
    h("td", { class: "num" }, r.m ? fmt(r.m.faf) : "–", r.ported && r.m && r.hm ? delta(r.m.faf, r.hm.faf, true) : null),
    h("td", { class: "num" }, r.m ? fmt(r.m.max_damage, 1) : "–", r.ported && r.m && r.hm ? delta(r.m.max_damage, r.hm.max_damage, false) : null),
    h("td", {}, stateChip(r.st), r.st.kind === "no" ? h("div", { class: "faint", style: { fontSize: "11px" } }, r.st.why) : null),
    h("td", { style: { fontSize: "12px" } }, r.notes.map((w) => h("div", { class: "faint" }, "• " + w)))))));
  return h("div", { class: "panel", style: { padding: "4px 8px" } }, t);
}
// Things worth knowing about a slot's move on this body, in words (its state says whether it works).
function slotWarnings(slotId) {
  const c = S.cur, src = (c.moves || {})[slotId];
  if (!src || src === c.host) return [];
  const m = moveOf(src, slotId), w = [];
  if (!m) return [];
  const o = c.options || {};
  const tr = troubleOf(src, slotId);
  if (tr) w.push(tr.text);
  const objs = (m.articles || []).map((a) => a.split("_ARTICLE_").pop().toLowerCase().replace(/_/g, " "));
  if (objs.length && m.klass !== 3) w.push(o.clone_articles ? "Brings its " + objs.join(", ") + " where it can" : "Its " + objs.join(", ") + " is left out (Advanced: Projectiles and props)");
  if ((m.fx_own || []).length) {
    if (o.effects !== "source") w.push("Its own effects are left out: only the game's shared sparks (Advanced: Effects)");
    else if (!(S.fxDonors || new Set()).has(src)) w.push("Its own effects need " + fname(src) + "'s effect file from your game (Make mod, Advanced)");
  }
  const hb = new Set(((S.fighters[c.host] || {}).bones || []).map((b) => b.toLowerCase()));
  const miss = (m.bones || []).filter((b) => b !== "top" && !hb.has(b.toLowerCase()));
  if (miss.length) w.push("Part of it is anchored to a body part " + fname(c.host) + " doesn't have; the nearest one is used");
  return w;
}
// The moves a fill takes: every one that works on this body (a special only when it does).
function fillable(f, slotId) {
  const m = moveOf(f, slotId);
  if (!m || !m.anim_local) return false;
  if (m.klass !== 3) return !((troubleOf(f, slotId) || {}).lost >= ((troubleOf(f, slotId) || {}).boxes || Infinity));
  const fits = nativeSlot(slotId) ? fitsFor(slotId) : null;
  return !!(fits && fits[f] && fits[f].fit !== "blocked");
}
function fillGroup(group, f) {
  let n = 0, skipped = 0;
  edit((x) => {
    x.moves = x.moves || {};
    for (const slot of S.db.slots.filter((y) => y.group === group)) {
      if (!moveOf(f, slot.id)) continue;
      if (f !== x.host && !fillable(f, slot.id)) { skipped++; continue; }
      if (f === x.host) delete x.moves[slot.id]; else x.moves[slot.id] = f;
      n++;
    }
  });
  toast(`${group}: ${n} move(s) from ${fname(f)}` + (skipped ? `; ${skipped} that can't be carried over yet were left as they were` : ""), "good", 4000);
}
function fillFrom(f) {
  let skipped = 0;
  edit((x) => {
    x.moves = x.moves || {};
    for (const slot of S.db.slots) {
      if (!moveOf(f, slot.id)) continue;
      if (f !== x.host && !fillable(f, slot.id)) { skipped++; continue; }
      if (f === x.host) delete x.moves[slot.id]; else x.moves[slot.id] = f;
    }
  });
  toast("Every move from " + fname(f) + (skipped ? `, except ${skipped} that can't be carried over yet` : ""), "good", 4000);
}
function randomize() {
  edit((x) => {
    x.moves = {};
    for (const slot of S.db.slots) {
      const cands = S.db.fighters.filter((f) => f.source === "ok" && playable(f.id) && f.id !== x.host && fillable(f.id, slot.id) && moveOf(f.id, slot.id).anim_local);
      // Taunts are a joke, and command attacks are additions, not a slot to fill.
      if (cands.length && slot.group !== "Taunts" && slot.group !== COMMAND_GROUP) x.moves[slot.id] = cands[Math.floor(Math.random() * cands.length)].id;
    }
  });
  toast("A random moveset: undo with Ctrl+Z", "info");
}

// ---- the move browser (drawer) -----------------------------------------------------------------
function openBrowser(slotId) {
  const b = S.ui.browser;
  b.slot = slotId;
  b.pick = (S.cur.moves || {})[slotId] || S.cur.host;
  S.ui.drawerMode = "browser";
  $("#drawer-title").textContent = S.slotById[slotId].label + " — every fighter's";
  drawBrowser();
  $("#drawer").classList.remove("hidden");
  $("#scrim").classList.remove("hidden");
}
function closeDrawer() { $("#drawer").classList.add("hidden"); $("#scrim").classList.add("hidden"); S.ui.drawerMode = null; }
function drawBrowser() {
  const b = S.ui.browser, slotId = b.slot;
  const body = $("#drawer-body");
  body.innerHTML = "";
  const rows = S.db.fighters.filter((f) => moveOf(f.id, slotId) && playable(f.id) && (f.source === "ok" || f.id === S.cur.host)).map((f) => ({ f, m: moveOf(f.id, slotId) }));
  const special = SPECIAL_SLOTS.includes(slotId);
  const fits = special ? fitsFor(slotId) : null;
  const verdict = (r) => moveVerdict(r.f.id, slotId);
  const cols = [
    ["fighter", "Fighter", (r) => r.f.name],
    ["first_active", "Hits on", (r) => r.m.first_active],
    ["faf", "Ends", (r) => r.m.faf],
    ["max_damage", "Damage", (r) => r.m.max_damage],
    ["hitboxes", "Hitboxes", (r) => r.m.hitboxes],
    ["frames", "Length", (r) => r.m.frames],
    ["works", "Works on " + fname(S.cur.host), (r) => ["host", "ok", "new", "wait", "no"].indexOf(verdict(r).kind)],
    ["scale", "Size", (r) => r.f.scale],
  ];
  const q = b.search.toLowerCase();
  // The body's size as the character will have it: its own scale stat if set (the generator corrects by it too).
  const hostScale = typeof (S.cur.stats || {}).scale === "number" ? S.cur.stats.scale : (S.fighters[S.cur.host] || {}).scale;
  let list = rows.filter((r) => (!q || (r.f.name + " " + r.f.series).toLowerCase().includes(q))
    && (!b.sameScale || Math.abs((r.f.scale || 1) - (hostScale || 1)) < 1e-3) && (!b.noArticles || !r.m.articles.length)
    && (!b.nativeOnly || verdict(r).kind !== "no"));
  const col = cols.find((c) => c[0] === b.sort) || cols[0];
  list.sort((x, y) => {
    const a = col[2](x), z = col[2](y);
    const r = typeof a === "string" ? a.localeCompare(z) : ((a ?? Infinity) - (z ?? Infinity));
    return b.asc ? r : -r;
  });
  body.appendChild(h("div", { class: "toolbar" },
    h("input", { type: "search", placeholder: "Search fighters", value: b.search, oninput: (e) => { b.search = e.target.value; drawBrowser(); setTimeout(() => { const i = $("#drawer-body input[type=search]"); if (i) { i.focus(); i.setSelectionRange(i.value.length, i.value.length); } }, 0); } }),
    h("label", { class: "row", title: "Only moves that work on " + fname(S.cur.host) }, h("input", { type: "checkbox", checked: b.nativeOnly, onchange: (e) => { b.nativeOnly = e.target.checked; drawBrowser(); } }), "only ones that work"),
    h("label", { class: "row", title: "Fighters the same size as this body: their moves need no fitting" }, h("input", { type: "checkbox", checked: b.sameScale, onchange: (e) => { b.sameScale = e.target.checked; drawBrowser(); } }), "same size"),
    h("label", { class: "row", title: "Moves that throw or place nothing" }, h("input", { type: "checkbox", checked: b.noArticles, onchange: (e) => { b.noArticles = e.target.checked; drawBrowser(); } }), "no projectiles"),
    special && fits === null ? h("span", { class: "muted" }, h("span", { class: "spinner" }), " checking which ones work…") : null,
    (() => {
      const waiting = special ? Object.values(fits || {}).filter((x) => /not on disk/.test(x.why || "")).length : 0;
      return waiting ? h("button", { class: "small", onclick: fetchArticles,
        title: "With Smash running, copy the files these moves' projectiles need from your game, for every move at once" },
        "Get projectile files (" + waiting + " here need them)") : null;
    })(),
    h("span", { class: "muted", title: "Frames as frame data lists them. * marks a move that changes its own speed." }, list.length + " fighters · ↑↓ to move, Enter to use"),
    h("span", { class: "spacer" }),
    h("button", { onclick: () => { edit((x) => { delete x.moves[slotId]; }); closeDrawer(); } }, fname(S.cur.host) + "'s own"),
    h("button", { class: "primary", disabled: !b.pick, onclick: () => { assign(slotId, b.pick); closeDrawer(); } }, "Use " + fname(b.pick))));
  const table = h("table", { class: "data" });
  const thead = h("tr", {}, cols.map(([key, label]) => h("th", {
    class: (b.sort === key ? "sorted" + (b.asc ? " asc" : "") : ""),
    onclick: () => { if (b.sort === key) b.asc = !b.asc; else { b.sort = key; b.asc = key === "fighter"; } drawBrowser(); },
  }, label)));
  table.appendChild(h("thead", {}, thead));
  const tbody = h("tbody");
  const hm = moveOf(S.cur.host, slotId);
  // Lower startup and FAF are better, higher damage is: green for better than the host's, red worse.
  const delta = (v, hv, lowerBetter) => {
    if (typeof v !== "number" || typeof hv !== "number" || v === hv) return null;
    const better = lowerBetter ? v < hv : v > hv;
    return h("span", { style: { color: better ? "var(--good)" : "var(--bad)", fontSize: "11px", marginLeft: "4px" } }, (v > hv ? "+" : "") + fmt(v - hv, 1));
  };
  for (const r of list) {
    const isHost = r.f.id === S.cur.host;
    const v = verdict(r);
    const trouble = troubleOf(r.f.id, slotId);
    tbody.appendChild(h("tr", { class: (r.f.id === b.pick ? "selected" : "") + (v.kind === "no" ? " dim" : ""), style: { cursor: "pointer" }, onclick: () => { b.pick = r.f.id; drawBrowser(); }, ondblclick: () => { assign(slotId, r.f.id); closeDrawer(); } },
      h("td", {}, h("div", { class: "row" }, avatar(r.f.id, "s"), r.f.name, isHost ? h("span", { class: "badge" }, "this body") : null,
        trouble ? h("span", { class: "badge warn", title: trouble.text }, "⚠ " + trouble.short) : null)),
      h("td", { class: "num", title: r.m.rate_scaled ? "This move changes its own speed: frames as frame data counts them" : null }, fmt(r.m.first_active), r.m.rate_scaled ? h("span", { class: "faint" }, "*") : null,
        hm ? delta(r.m.first_active, hm.first_active, true) : null),
      h("td", { class: "num" }, fmt(r.m.faf), hm ? delta(r.m.faf, hm.faf, true) : null),
      h("td", { class: "num" }, fmt(r.m.max_damage, 1), hm ? delta(r.m.max_damage, hm.max_damage, false) : null),
      h("td", { class: "num" }, r.m.hitboxes), h("td", { class: "num" }, fmt(r.m.frames)),
      h("td", { title: v.why || "" }, stateChip(v), v.kind === "no" ? h("span", { class: "faint", style: { fontSize: "11px", marginLeft: "6px" } }, v.why) : null),
      h("td", { class: "num" }, fmt(r.f.scale, 2))));
  }
  table.appendChild(tbody);
  b.order = list.map((r) => r.f.id);
  const detail = h("div", { id: "move-detail", style: { marginTop: "14px" } });
  body.appendChild(h("div", { class: "table-wrap" }, table));
  body.appendChild(detail);
  if (b.pick) loadDetail(b.pick, slotId, detail);
  const sel = body.querySelector("tr.selected");
  if (sel) sel.scrollIntoView({ block: "nearest" });
}
function browserKey(e) {
  const b = S.ui.browser;
  if (S.ui.drawerMode !== "browser" || $("#drawer").classList.contains("hidden") || !b.slot || !b.order.length) return false;
  // Enter on a focused button is that button's, not "use the picked fighter".
  if (e.key === "Enter" && document.activeElement && document.activeElement.tagName === "BUTTON") return false;
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    const i = Math.max(0, b.order.indexOf(b.pick));
    const j = Math.max(0, Math.min(b.order.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)));
    b.pick = b.order[j];
    drawBrowser();
    return true;
  }
  if (e.key === "Enter" && b.pick) { assign(b.slot, b.pick); closeDrawer(); return true; }
  return false;
}
function assign(slotId, f) {
  edit((x) => { x.moves = x.moves || {}; if (!f || f === x.host) delete x.moves[slotId]; else x.moves[slotId] = f; });
  const st = f && f !== S.cur.host ? moveVerdict(f, slotId) : { kind: "host" };
  if (st.kind === "no") toast(fname(f) + "'s " + S.slotById[slotId].label + " can't come over yet (" + st.why + "), so " + fname(S.cur.host) + "'s plays", "warn", 6000);
  else if (st.kind === "part") toast(S.slotById[slotId].label + " ← " + fname(f) + ", partly: " + st.why, "warn", 6000);
  else toast(S.slotById[slotId].label + " ← " + fname(f), "good", 1600);
  if (slotId.startsWith("jab") && f !== S.cur.host) suggestCombo(f);
}
function suggestCombo(f) {
  const grp = S.db.stat_groups.find((g) => g.coupled === "combo");
  if (!grp) return;
  const src = hostStats(f);
  const differs = grp.fields.some((k) => src[k] !== undefined && src[k] !== ((S.cur.stats || {})[k] ?? hostStats(S.cur.host)[k]));
  if (!differs) return;
  confirmBox("Copy " + fname(f) + "'s jab combo stats too?",
    "The jab combo window is read by native code from the stats table, so a ported jab drops or loops unless these match: " + grp.fields.join(", ") + ".",
    "Copy the jab combo", () => copyGroup(grp, f));
}

const detailCache = {};
async function loadDetail(f, slotId, el) {
  const key = f + "/" + slotId;
  el.innerHTML = "";
  el.appendChild(h("div", { class: "muted" }, h("span", { class: "spinner" }), " reading ", fname(f), "'s move…"));
  try {
    detailCache[key] = detailCache[key] || await api("/api/move/" + f + "/" + slotId);
  } catch (e) { el.innerHTML = ""; el.appendChild(h("div", { class: "msg err" }, e.message)); return; }
  const d = detailCache[key];
  el.innerHTML = "";
  const m = d.summary;
  const warn = [];
  // The verdict, in words: does it work on this body, and what of it doesn't come over.
  if (f !== S.cur.host) {
    const st = moveVerdict(f, slotId);
    const cls = { ok: "ok", new: "info", part: "warn", no: "warn", wait: "info" }[st.kind] || "info";
    const head = { ok: "Works on " + fname(S.cur.host) + ".", new: "Works on " + fname(S.cur.host) + ", using parts not yet tested on a console.",
      part: "Partly comes over to " + fname(S.cur.host) + ".", no: "Can't come over to " + fname(S.cur.host) + " yet: " + fname(S.cur.host) + "'s own plays instead.",
      wait: "Checking whether it works on " + fname(S.cur.host) + "…" }[st.kind];
    warn.push(h("div", { class: "msg " + cls }, h("b", {}, head), st.why && st.kind !== "ok" && st.kind !== "wait" ? h("div", {}, st.why) : null));
  }
  if ((d.articles || []).length) {
    const clonable = d.articles.filter((a) => a.ok);
    const on = !!(S.cur.options || {}).clone_articles;
    warn.push(h("div", { class: "msg " + (on && clonable.length === d.articles.length ? "info" : "warn") },
      h("div", {}, "Throws or places: " + d.articles.map((a) => a.art.replace(/_/g, " ")).join(", ") + "."),
      d.articles.map((a) => h("div", {}, "• " + a.art.replace(/_/g, " ") + ": " + (!on ? "left out (Advanced: Projectiles and props)" : a.ok
        ? "comes along" + (a.fetch ? ", once its files are copied from your game (Get projectile files, with Smash running)" : "")
        : "can't come along yet")))));
  }
  const tech = h("details", { class: "panel", style: { marginTop: "12px" } }, h("summary", {}, "Technical details"));
  if (m.klass === 3 && f !== S.cur.host) {
    tech.appendChild(h("p", { class: "faint" }, "Its own statuses: " + (m.statuses || []).join(", ")));
    api("/api/needs/" + f + "/" + slotId + "/" + S.cur.host).then((n) => {
      if (!n.need) return;
      tech.appendChild(h("p", { class: "faint" }, `Tier: ${n.need.tier}. ${n.lines} status line(s) of ${fname(f)}'s, ${n.blank} of ${fname(S.cur.host)}'s blanked, ${n.params} param(s) answered, ${n.clone} object(s) cloned.`));
      for (const p of n.plan.problems) tech.appendChild(h("div", { class: "faint" }, "• " + p));
      for (const c of n.collisions.slice(0, 4)) tech.appendChild(h("div", { class: "faint" }, `• its ${c[3].split("_STATUS_KIND_").pop().toLowerCase()} lands on ${fname(S.cur.host)}'s ${c[0].split("_STATUS_KIND_").pop().toLowerCase()}: installed at a free number`));
      if (n.need.instance_work.length) tech.appendChild(h("div", { class: "faint" }, "Its own instance work: " + n.need.instance_work.map((w) => w.split("_INSTANCE_WORK_ID_").pop().toLowerCase()).slice(0, 8).join(", ")));
    }).catch(() => {});
  }
  if (d.source) tech.appendChild(h("pre", { class: "code" }, d.source));
  el.appendChild(h("div", { class: "grid2" },
    h("div", { class: "panel" }, h("h3", {}, fname(f) + " · " + S.slotById[slotId].label),
      warn,
      timeline(d),
      h("div", { class: "grid3", style: { marginTop: "10px" } },
        kv("Hits on frame", fmt(m.first_active)), kv("Can act again on", fmt(m.faf)), kv("Most damage", fmt(m.max_damage, 1)),
        kv("Hitboxes", m.hitboxes), kv("Length", fmt(m.frames) + " frames"), kv("Hits with", (m.bones || []).filter((b) => b !== "top").slice(0, 3).join(", ") || "body")),
      d.effects.length ? h("p", { class: "muted", style: { fontSize: "12px" } }, "Effects: ", d.effects.map((e) => h("span", { class: "badge" + (e.startsWith("sys_") || (S.cur.options || {}).effects === "source" ? " ok" : ""), title: e.startsWith("sys_") ? "the game's shared effect" : "its fighter's own effect" }, e))) : null,
      d.sounds.length ? h("p", { class: "muted", style: { fontSize: "12px" } }, "Sounds: ", d.sounds.map((e) => h("span", { class: "badge" }, e))) : null),
    h("div", { class: "panel" }, h("h3", {}, "Hitboxes"),
      m.rate_scaled ? h("p", { class: "faint", style: { fontSize: "12px", margin: "0 0 6px" } }, "This move changes its own speed, so the frames below are its script's; the ones above are as frame data counts them.") : null,
      d.hitboxes.length ? h("div", { class: "table-wrap", style: { maxHeight: "300px" } }, hitboxTable(d.hitboxes)) : h("p", { class: "muted" }, "No ATTACK calls in its game script."))));
  if (d.motions.length) el.appendChild(posePlayer(f, slotId, d));
  el.appendChild(tech);
}

// ---- the move in motion: its own skeleton, its own animation, its boxes on their bones ----------
const BOX_HUES = ["#ff3b4a", "#ff9f1c", "#ffd23f", "#3ccf8e", "#5aa9ff", "#b07cff", "#ff6fd8", "#3fe0d0"];
const poseCache = {};
async function getPose(f, kind) {
  const key = f + "/" + kind;
  if (poseCache[key]) return poseCache[key];
  const r = await api("/api/pose/" + f + "/" + kind);
  if (!r.error) poseCache[key] = r;
  return r;
}
function posePrefs(set) {
  let p = { speed: 1, mirror: false, trail: false, ghost: false, bones: true, hurt: true };
  try { p = Object.assign(p, JSON.parse(localStorage.getItem("fb-pose") || "{}")); } catch { /* private mode */ }
  if (set) {
    p = Object.assign(p, set);
    try { localStorage.setItem("fb-pose", JSON.stringify(p)); } catch { /* private mode */ }
  }
  return p;
}
function posePlayer(f, slotId, d, opts = {}) {
  const withBoxes = d.motions.filter((m) => d.hitboxes.some((b) => b.kind === m.kind));
  const st = { kind: (withBoxes[0] || d.motions[0]).kind, f: 0, playing: false, data: null, ghost: null, last: 0, acc: 0, ...posePrefs() };
  const stage = h("div", { class: "pose-stage", tabindex: "0", title: "← → step a frame · Space plays · Home/End jump" });
  const strip = h("div", { class: "pose-strip" });
  const label = h("span", { class: "mono", style: { minWidth: "190px" } });
  const status = h("span", { class: "muted", style: { fontSize: "12px" } });
  const slider = h("input", { type: "range", min: 0, max: 0, value: 0, style: { flex: "1" }, "aria-label": "frame",
    oninput: (e) => { st.f = +e.target.value; stop(); paint(); } });
  const playBtn = h("button", { class: "small primary", title: "Play / pause (Space)", onclick: () => toggle() }, "▶");
  const step = (n) => { if (!st.data) return; stop(); st.f = (st.f + n + st.data.frames) % st.data.frames; paint(); };
  const pref = (k, v) => { st[k] = v; posePrefs({ [k]: v }); paint(); };
  const hostMove = moveOf(S.cur.host, slotId);
  const controls = h("div", { class: "row", style: { flexWrap: "wrap", gap: "6px", marginTop: "8px" } },
    h("button", { class: "small", title: "First frame (Home)", onclick: () => { stop(); st.f = 0; paint(); } }, "⏮"),
    h("button", { class: "small", title: "Back a frame (←)", onclick: () => step(-1) }, "◀"),
    playBtn,
    h("button", { class: "small", title: "Forward a frame (→)", onclick: () => step(1) }, "▶|"),
    slider, label);
  const options = h("div", { class: "row", style: { flexWrap: "wrap", gap: "12px", marginTop: "6px", fontSize: "12px" } },
    d.motions.length > 1 ? h("select", { title: "Which of the move's motions", onchange: (e) => { st.kind = e.target.value; st.f = 0; load(); } },
      d.motions.map((m) => h("option", { value: m.kind, selected: m.kind === st.kind }, m.kind + (d.hitboxes.some((b) => b.kind === m.kind) ? "" : " (no boxes)")))) : null,
    h("select", { title: "Playback speed (the game runs at 60 frames a second)", onchange: (e) => pref("speed", +e.target.value) },
      [[0.1, "0.1×"], [0.25, "¼×"], [0.5, "½×"], [1, "1×"]].map(([v, l]) => h("option", { value: v, selected: st.speed === v }, l))),
    h("label", { class: "row", title: "Face left" }, h("input", { type: "checkbox", checked: st.mirror, onchange: (e) => pref("mirror", e.target.checked) }), "mirror"),
    h("label", { class: "row", title: "The boxes of the three frames before, faintly: the sweep of the move" }, h("input", { type: "checkbox", checked: st.trail, onchange: (e) => pref("trail", e.target.checked) }), "trail"),
    h("label", { class: "row", title: "Draw the skeleton" }, h("input", { type: "checkbox", checked: st.bones, onchange: (e) => pref("bones", e.target.checked) }), "skeleton"),
    h("label", { class: "row", title: "The body's hurtboxes (vl.prc hit_data): yellow, blue while intangible" }, h("input", { type: "checkbox", checked: st.hurt, onchange: (e) => pref("hurt", e.target.checked) }), "hurtboxes"),
    hostMove && f !== S.cur.host ? h("label", { class: "row", title: "Your host's own " + S.slotById[slotId].label + ", in grey, frame for frame: compare reach and timing" },
      h("input", { type: "checkbox", checked: st.ghost, onchange: (e) => { pref("ghost", e.target.checked); if (e.target.checked) loadGhost(); } }), "ghost of " + fname(S.cur.host) + "'s") : null,
    status);
  const wrap = h("div", { class: "panel pose-panel", style: { marginTop: opts.flush ? "0" : "12px" } },
    h("h3", {}, opts.title || "In motion", h("span", { class: "faint", style: { fontWeight: "400", fontSize: "12px", marginLeft: "8px" } },
      fname(f) + "'s own skeleton and animation, side view; boxes on the bones they ride")),
    stage, strip, controls, options);
  stage.addEventListener("keydown", (e) => {
    const k = { ArrowLeft: () => step(-1), ArrowRight: () => step(1), " ": () => toggle(), Home: () => { stop(); st.f = 0; paint(); },
      End: () => { stop(); st.f = st.data.frames - 1; paint(); } }[e.key];
    if (k && st.data) { e.preventDefault(); e.stopPropagation(); k(); }
  });
  function stop() { st.playing = false; playBtn.textContent = "▶"; }
  function toggle() {
    if (!st.data) return;
    st.playing = !st.playing;
    playBtn.textContent = st.playing ? "⏸" : "▶";
    st.last = 0; st.acc = 0;
    if (st.playing) requestAnimationFrame(tick);
  }
  function tick(t) {
    if (!wrap.isConnected || !st.playing) { st.playing = false; return; }
    if (st.last) st.acc += (t - st.last) / 1000 * 60 * st.speed;
    st.last = t;
    let moved = false;
    while (st.acc >= 1) {
      st.acc -= 1;
      st.f = (st.f + 1) % st.data.frames;
      moved = true;
      // The reel moves on when a move has played through once.
      if (st.f === 0 && opts.onLoop && opts.onLoop()) { st.playing = false; return; }
    }
    if (moved) paint();
    requestAnimationFrame(tick);
  }
  async function load() {
    stage.innerHTML = "";
    stage.appendChild(h("div", { class: "muted", style: { padding: "20px" } }, h("span", { class: "spinner" }), " posing ", fname(f), "…"));
    const want = st.kind;
    let got;
    try { got = await getPose(f, want); } catch (e) { got = { error: e.message }; }
    if (st.kind !== want || !wrap.isConnected) return;
    st.data = got;
    if (st.data.error) { stage.innerHTML = ""; stage.appendChild(h("div", { class: "msg warn" }, st.data.error)); st.data = null; return; }
    slider.max = st.data.frames - 1;
    st.f = Math.min(st.f, st.data.frames - 1);
    if (st.ghost) await loadGhost(); else paint();
    if (opts.autoplay && !st.playing) toggle();
  }
  async function loadGhost() {
    st.ghostData = null;
    for (const k of (hostMove || {}).motions || []) {
      try {
        const g = await getPose(S.cur.host, k);
        if (!g.error && g.boxes.length) { st.ghostData = g; break; }
      } catch { /* the next motion */ }
    }
    paint();
  }
  function xluAt(fr) {
    const m = d.motions.find((x) => x.kind === st.kind);
    return !!(m && m.xlu && m.xlu[0] != null && m.xlu[1] > m.xlu[0] && fr >= m.xlu[0] && fr < m.xlu[1]);
  }
  function paint() {
    const P = st.data;
    if (!P) return;
    slider.value = st.f;
    const ghost = st.ghost && st.ghostData ? st.ghostData : null;
    let [x0, y0, x1, y1] = P.bounds;
    if (ghost) { x0 = Math.min(x0, ghost.bounds[0]); y0 = Math.min(y0, ghost.bounds[1]); x1 = Math.max(x1, ghost.bounds[2]); y1 = Math.max(y1, ghost.bounds[3]); }
    y0 = Math.min(y0, 0);
    const pad = 2;
    const vb = [x0 - pad, -(y1 + pad), (x1 - x0) + 2 * pad, (y1 - y0) + 2 * pad];
    const svg = s("svg", { viewBox: vb.join(" "), class: "pose-svg", role: "img", "aria-label": fname(f) + " " + st.kind + " frame " + st.f });
    const g = s("g", { transform: st.mirror ? `translate(${2 * (vb[0] + vb[2] / 2)} 0) scale(-1 1)` : null });
    // The ground, and a 5-unit scale bar so sizes read as game units.
    svg.appendChild(s("line", { x1: vb[0], x2: vb[0] + vb[2], y1: 0, y2: 0, stroke: "var(--line2)", "stroke-width": 0.15 }));
    svg.appendChild(s("line", { x1: vb[0] + 1, x2: vb[0] + 6, y1: vb[1] + 1, y2: vb[1] + 1, stroke: "var(--faint)", "stroke-width": 0.2 }));
    svg.appendChild(s("text", { x: vb[0] + 1, y: vb[1] + 2.4, fill: "var(--faint)", "font-size": 1.1 }, "5 units"));
    const drawBody = (Q, fr, cls) => {
      const pts = Q.pos[Math.min(fr, Q.frames - 1)];
      if (!st.bones && cls !== "ghost") return;
      for (let i = 0; i < Q.bones.length; i++) {
        const par = Q.bones[i][1];
        if (par == null) continue;
        g.appendChild(s("line", { x1: pts[par][0], y1: -pts[par][1], x2: pts[i][0], y2: -pts[i][1], class: "pose-bone " + cls }));
      }
      if (cls !== "ghost") for (const pt of pts) g.appendChild(s("circle", { cx: pt[0], cy: -pt[1], r: 0.28, class: "pose-joint " + cls }));
    };
    const drawBoxes = (Q, fr, cls, alpha) => {
      for (const on of Q.live[Math.min(fr, Q.frames - 1)] || []) {
        const b = Q.boxes[on[0]];
        const hue = cls === "ghost" ? "var(--faint)" : BOX_HUES[(parseInt(b.id, 10) || 0) % BOX_HUES.length];
        const tip = `id ${b.id} · ${fmt(b.damage, 1)}% · angle ${b.angle} · BKB ${b.bkb} · KBG ${b.kbg} · size ${b.r} · on ${b.bone}${b.cond ? " · conditional" : ""}`;
        const el = on.length > 3
          // A capsule is one round-capped stroke as wide as the box; inline, so the class's hairline cannot thin it.
          ? s("line", { x1: on[1], y1: -on[2], x2: on[3], y2: -on[4], stroke: hue, style: "stroke-width:" + 2 * b.r, "stroke-linecap": "round", opacity: alpha, class: "pose-box capsule " + cls }, s("title", {}, tip))
          : s("circle", { cx: on[1], cy: -on[2], r: b.r, fill: hue, stroke: hue, opacity: alpha, class: "pose-box " + cls + (b.cond ? " cond" : "") }, s("title", {}, tip));
        g.appendChild(el);
        const a = parseFloat(b.angle);
        if (cls === "" && alpha > 0.3 && a >= 0 && a <= 360) {
          const r = a * Math.PI / 180;
          g.appendChild(s("line", { x1: on[1], y1: -on[2], x2: on[1] + Math.cos(r) * b.r * 0.9, y2: -on[2] - Math.sin(r) * b.r * 0.9, class: "pose-angle" }));
        }
      }
    };
    if (ghost) { drawBody(ghost, st.f, "ghost"); drawBoxes(ghost, st.f, "ghost", 0.35); }
    if (st.hurt && P.hurt_pos) {
      const xlu = xluAt(st.f);
      (P.hurt_pos[st.f] || []).forEach((c, i) => {
        const hb = P.hurt[i];
        g.appendChild(s("line", { x1: c[0], y1: -c[1], x2: c[2], y2: -c[3], class: "pose-hurt" + (xlu ? " xlu" : ""), style: "stroke-width:" + 2 * hb.r },
          s("title", {}, "hurtbox on " + hb.bone + " (" + hb.part + "), size " + hb.r)));
      });
    }
    drawBody(P, st.f, xluAt(st.f) ? "xlu" : "");
    if (st.trail) for (let k = 3; k >= 1; k--) if (st.f - k >= 0) drawBoxes(P, st.f - k, "trail", 0.1 + 0.05 * (3 - k));
    drawBoxes(P, st.f, "", 0.5);
    svg.appendChild(g);
    stage.innerHTML = "";
    stage.appendChild(svg);
    const live = P.live[st.f] || [];
    label.textContent = (P.rate.length ? "script frame " : "frame ") + `${st.f} / ${P.frames - 1}`;
    const dmg = live.length ? Math.max(...live.map((on) => P.boxes[on[0]].damage || 0)) : 0;
    status.textContent = (live.length ? `${live.length} box(es) out, up to ${fmt(dmg, 1)}%` : "no boxes out") + (xluAt(st.f) ? " · intangible" : "")
      + (P.missing_bones.length ? " · not on the skeleton: " + P.missing_bones.join(", ") : "") + (P.rate.length ? " · FT_MOTION_RATE in the script: timing differs in game" : "")
      + (ghost ? " · grey: " + fname(S.cur.host) + "'s " + ghost.kind : "");
    paintStrip();
    // The Hitboxes table above lights the rows whose boxes are out on this frame.
    const out = new Set(live.map((on) => st.kind + "|" + P.boxes[on[0]].frame + "|" + P.boxes[on[0]].id));
    const holder = wrap.parentElement;
    if (holder) for (const tr of holder.querySelectorAll("tr[data-box]")) tr.classList.toggle("live", out.has(tr.dataset.box));
  }
  function paintStrip() {
    const P = st.data;
    const W = 1000, H = 12, w = W / P.frames;
    const svg = s("svg", { viewBox: `0 0 ${W} ${H}`, preserveAspectRatio: "none", class: "pose-strip-svg" });
    for (let fr = 0; fr < P.frames; fr++) {
      const on = (P.live[fr] || []).length;
      const fill = on ? "var(--bad)" : xluAt(fr) ? "var(--info)" : "var(--bg2)";
      svg.appendChild(s("rect", { x: fr * w, y: 0, width: Math.max(w - 0.6, 0.6), height: H, fill, opacity: on ? 0.85 : 1 }));
    }
    svg.appendChild(s("rect", { x: st.f * w, y: 0, width: Math.max(w, 2), height: H, fill: "var(--accent)" }));
    strip.innerHTML = "";
    strip.appendChild(svg);
  }
  S.posePlayer = {
    seek: async (kind, fr) => {
      if (!wrap.isConnected) return;
      stop();
      if (kind !== st.kind && d.motions.some((m) => m.kind === kind)) {
        st.kind = kind;
        const sel = options.querySelector("select");
        if (sel && d.motions.length > 1) sel.value = kind;
        await load();
      }
      if (!st.data) return;
      st.f = Math.max(0, Math.min(st.data.frames - 1, Math.round(fr)));
      paint();
      stage.scrollIntoView({ block: "nearest", behavior: "smooth" });
    },
  };
  strip.addEventListener("click", (e) => {
    if (!st.data) return;
    const r = strip.getBoundingClientRect();
    st.f = Math.max(0, Math.min(st.data.frames - 1, Math.floor((e.clientX - r.left) / r.width * st.data.frames)));
    stop(); paint();
  });
  load();
  return wrap;
}
function hitboxTable(boxes) {
  const t = h("table", { class: "data" });
  t.appendChild(h("thead", {}, h("tr", {}, ["Frames", "ID", "Bone", "Dmg", "Angle", "BKB", "KBG", "Size", "Motion"].map((x) => h("th", {}, x)))));
  const tb = h("tbody");
  for (const b of boxes) tb.appendChild(h("tr", { "data-box": b.kind + "|" + b.frame + "|" + b.id, style: { cursor: "pointer" }, title: "Show this box in motion",
    onclick: () => { if (S.posePlayer) S.posePlayer.seek(b.kind, b.frame); } },
    h("td", { class: "num" }, fmt(b.frame) + (b.until ? "–" + fmt(b.until) : "+")), h("td", { class: "num" }, b.id), h("td", {}, b.bone),
    h("td", { class: "num" }, b.damage), h("td", { class: "num" }, b.angle), h("td", { class: "num" }, b.bkb), h("td", { class: "num" }, b.kbg),
    h("td", { class: "num" }, b.size), h("td", { class: "faint" }, b.kind)));
  t.appendChild(tb);
  return t;
}
function timeline(d) {
  const m = d.summary;
  const total = Math.max(m.frames || 0, m.faf || 0, ...d.hitboxes.map((b) => b.until || b.frame || 0), 10);
  const W = 520, H = 70, x = (f) => 10 + (f / total) * (W - 20);
  const svg = s("svg", { class: "timeline", viewBox: `0 0 ${W} ${H}`, role: "img", "aria-label": "frame timeline" });
  svg.appendChild(s("rect", { x: 10, y: 28, width: W - 20, height: 14, rx: 7, fill: "var(--bg2)", stroke: "var(--line)" }));
  if (m.xlu) svg.appendChild(s("rect", { x: x(m.xlu[0]), y: 24, width: Math.max(2, x(m.xlu[1]) - x(m.xlu[0])), height: 22, rx: 4, fill: "color-mix(in srgb, var(--info) 35%, transparent)" }, s("title", {}, "intangible " + m.xlu[0] + "–" + m.xlu[1])));
  const seen = new Set();
  for (const b of d.hitboxes) {
    const k = b.frame + "-" + b.until;
    if (seen.has(k)) continue;
    seen.add(k);
    const end = b.until || (b.frame + 1);
    svg.appendChild(s("rect", { x: x(b.frame), y: 28, width: Math.max(3, x(end) - x(b.frame)), height: 14, rx: 3, fill: "var(--bad)", opacity: .85 }, s("title", {}, `active ${b.frame}–${end}: ${b.damage}%`)));
  }
  if (m.faf) {
    svg.appendChild(s("line", { x1: x(m.faf), x2: x(m.faf), y1: 18, y2: 52, stroke: "var(--good)", "stroke-width": 2 }));
    svg.appendChild(s("text", { x: x(m.faf), y: 14, fill: "var(--good)", "font-size": 10, "text-anchor": "middle" }, "FAF " + m.faf));
  }
  for (let f = 0; f <= total; f += total > 60 ? 10 : 5) {
    svg.appendChild(s("text", { x: x(f), y: 64, fill: "var(--faint)", "font-size": 9, "text-anchor": "middle" }, f));
  }
  return h("div", {}, h("div", { class: "legend" }, h("span", {}, h("i", { style: { background: "var(--bad)" } }), "hitbox active"),
    h("span", {}, h("i", { style: { background: "var(--good)" } }), "first actionable"), h("span", {}, h("i", { style: { background: "var(--info)" } }), "intangible")), svg);
}

// ---- Stats -------------------------------------------------------------------------------------
// ---- Stats: traits, each like a fighter you pick ------------------------------------------------
// A trait is a handful of fields that only make sense together (a fighter's whole air drift, its
// whole fall), so it is copied from one fighter as a set. `rep` is the field its bar shows.
function statGroup(name) { return ((S.db.stat_groups || []).find((g) => g.name === name) || { fields: [] }).fields; }
function traits() {
  if (S.traits) return S.traits;
  const pick = (names) => names.filter((n) => S.statType[n]);
  S.traits = [
    { id: "weight", label: "Weight", fields: pick(["weight"]), rep: "weight", hint: "How hard it is to launch. Heavier survives longer." },
    // The game's size value is each model's own multiplier (Bowser's is 0.82), so "like Bowser" would
    // shrink the body: size is a slider over this body's own size instead.
    { id: "size", label: "Size", fields: pick(["scale"]), rep: null, slider: true, hint: "How big it is, against its body's own size. Its moves are fitted to the new size." },
    { id: "walk", label: "Walking", fields: pick(statGroup("Walk")), rep: "walk_speed_max", hint: "Top walking speed and how fast it gets there." },
    { id: "run", label: "Running", fields: pick(statGroup("Dash & run")), rep: "run_speed_max", hint: "Dash, run speed, and how quickly it stops (traction)." },
    { id: "jump", label: "Jumps", fields: pick(statGroup("Jumps")), rep: "jump_y", hint: "Jump heights, how many jumps, and the take-off." },
    { id: "air", label: "Air speed", fields: pick(["air_accel_x_mul", "air_accel_x_add", "air_speed_x_stable", "air_brake_x"]), rep: "air_speed_x_stable", hint: "How fast it drifts sideways in the air." },
    { id: "fall", label: "Falling", fields: pick(["air_accel_y", "air_speed_y_stable", "dive_speed_y", "air_brake_y"]), rep: "air_speed_y_stable", hint: "Gravity, fall speed and fast-fall speed. Also changes how high its jumps go." },
    { id: "landing", label: "Landing lag", fields: pick(statGroup("Landing lag")), rep: "landing_frame", hint: "How long it's stuck after landing, from a jump or from each aerial.", lowerBetter: true },
    { id: "shield", label: "Shield", fields: pick([...statGroup("Shield & guard"), "shield_radius"]), rep: "shield_radius", hint: "Shield size and how fast it can act out of shield." },
    { id: "jab", label: "Jab", fields: pick(statGroup("Jab combo")), rep: "attack_combo_max", hint: "How many hits the jab chains, and whether it ends in a rapid jab." },
    { id: "smash", label: "Smash charge", fields: pick(statGroup("Smash charge")), rep: "attack_4_hold_scale", hint: "How much stronger a fully charged smash attack is." },
    { id: "dodge", label: "Dodges and rolls", table: "motion", fields: ((S.db.motion || {}).fields || []).map((f) => f.name).filter((n) => !n.startsWith("0x") && (S.motionType[n] === "float" || S.motionType[n] === "int")), rep: null, hint: "Spot dodge, rolls and air dodges: how long they're safe and how soon they end." },
  ].filter((t) => t.fields.length);
  return S.traits;
}
function traitValue(c, t, f) {
  const T = TBL(t.table || "stats");
  const mine = (c[T.key] || {})[f];
  return mine !== undefined ? mine : (T.rows[c.host] || {})[f];
}
// Whose values the trait has now: the fighter it was last set like, else any fighter that matches
// every field, else null (changed by hand).
function traitLike(c, t) {
  const T = TBL(t.table || "stats");
  const same = (id) => t.fields.every((f) => { const a = traitValue(c, t, f), b = (T.rows[id] || {})[f]; return a === b || (typeof a === "number" && typeof b === "number" && Math.abs(a - b) < 1e-6); });
  const said = (c.stat_like || {})[t.id];
  if (said && T.rows[said] && same(said)) return said;
  if (same(c.host)) return c.host;
  return S.db.fighters.find((x) => playable(x.id) && T.rows[x.id] && same(x.id))?.id || null;
}
function setTraitLike(t, fid, x) {
  if (t.slider) return;
  const T = TBL(t.table || "stats");
  const src = T.rows[fid] || {}, hv = T.rows[x.host] || {};
  x[T.key] = x[T.key] || {};
  for (const f of t.fields) {
    if (!(f in src)) continue;
    if (src[f] === hv[f]) delete x[T.key][f]; else x[T.key][f] = src[f];
  }
  x.stat_like = x.stat_like || {};
  if (fid === x.host) delete x.stat_like[t.id]; else x.stat_like[t.id] = fid;
}
function fighterSelect(value, onpick, extra) {
  return h("select", { class: "like", onchange: (e) => { if (e.target.value) onpick(e.target.value); } },
    extra || null,
    S.db.fighters.filter((f) => f.has_stats && playable(f.id)).sort((a, b) => a.name.localeCompare(b.name))
      .map((f) => h("option", { value: f.id, selected: f.id === value }, f.name + (f.id === S.cur.host ? " (its body)" : ""))));
}
// A bar from the lowest fighter to the highest, named at both ends, with this body and yours on it.
function refBar(field, mine, hostV, opts = {}) {
  const r = (opts.motion ? S.motionRange : S.statRange)[field];
  if (!r || typeof mine !== "number") return h("span", { class: "faint" }, "–");
  const span = (r.max - r.min) || 1;
  const pos = (v) => Math.max(0, Math.min(100, ((v - r.min) / span) * 100));
  const ends = (ids) => ids.slice(0, 2).map(fname).join(", ") + (ids.length > 2 ? " +" + (ids.length - 2) : "");
  const bar = h("div", { class: "ref-bar", title: "Click for every fighter's value", onclick: () => statPicker(field, opts.motion ? "motion" : "stats") },
    h("div", { class: "ref-track" },
      typeof hostV === "number" ? h("div", { class: "tick host", style: { left: pos(hostV) + "%" }, title: fname(S.cur.host) + ": " + fmt(hostV) }) : null,
      h("div", { class: "tick mine", style: { left: pos(mine) + "%" }, title: (S.cur.name || "yours") + ": " + fmt(mine) })),
    h("div", { class: "ref-ends" },
      h("span", {}, (opts.lowerBetter ? "least: " : "lowest: ") + ends(r.minBy) + " " + fmt(r.min)),
      h("span", {}, (opts.lowerBetter ? "most: " : "highest: ") + ends(r.maxBy) + " " + fmt(r.max))));
  return bar;
}
function tabStats() {
  const c = S.cur;
  const wrap = h("div", {});
  const base = (() => {
    const likes = traits().filter((t) => !t.slider).map((t) => traitLike(c, t));
    return likes.every((x) => x && x === likes[0]) ? likes[0] : null;
  })();
  wrap.appendChild(h("div", { class: "panel stats-base" },
    h("div", {}, h("h3", { style: { margin: "0 0 4px" } }, "Stats"),
      h("p", { class: "muted", style: { margin: 0 } }, "Each of your fighter's traits works like a fighter you pick. Start from one fighter for everything, then change any trait.")),
    h("span", { class: "spacer" }),
    h("label", { class: "row" }, "Everything like ",
      fighterSelect(base || "", (fid) => edit((x) => { for (const t of traits()) setTraitLike(t, fid, x); }),
        base ? null : h("option", { value: "", selected: true }, "a mix"))),
    h("button", { onclick: () => openAdvancedStats() }, "Advanced stats…")));
  const list = h("div", { class: "panel" });
  for (const t of traits()) {
    if (t.slider) { list.appendChild(sizeRow(c, t)); continue; }
    const like = traitLike(c, t);
    const T = TBL(t.table || "stats");
    const mine = t.rep ? traitValue(c, t, t.rep) : null;
    const hostV = t.rep ? (T.rows[c.host] || {})[t.rep] : null;
    list.appendChild(h("div", { class: "trait" },
      h("div", { class: "trait-name" }, h("b", {}, t.label), h("div", { class: "faint" }, t.hint)),
      h("div", { class: "trait-like" }, "like ",
        fighterSelect(like || "", (fid) => edit((x) => setTraitLike(t, fid, x)), like ? null : h("option", { value: "", selected: true }, "changed by hand")),
        like && like !== c.host ? h("button", { class: "small ghost", title: "Back to " + fname(c.host) + "'s", onclick: () => edit((x) => setTraitLike(t, x.host, x)) }, "↺") : null),
      h("div", { class: "trait-bar" }, t.rep ? refBar(t.rep, mine, hostV, { lowerBetter: t.lowerBetter }) : h("span", { class: "faint" }, t.fields.length + " values, set together"))));
  }
  wrap.appendChild(list);
  const jumpLike = traitLike(c, traits().find((t) => t.id === "jump") || { fields: [] });
  const fallLike = traitLike(c, traits().find((t) => t.id === "fall") || { fields: [] });
  if (jumpLike && fallLike && jumpLike !== fallLike)
    wrap.appendChild(h("div", { class: "msg info" }, "Jumps like " + fname(jumpLike) + " and falling like " + fname(fallLike) + ": jump height depends on falling too, so the jumps won't be exactly " + fname(jumpLike) + "'s. Overview, Jumps and falls, draws them."));
  wrap.appendChild(h("div", { class: "legend" },
    h("span", {}, h("i", { style: { background: "var(--accent)" } }), c.name || "yours"),
    h("span", {}, h("i", { style: { background: "var(--muted)" } }), fname(c.host) + "'s body")));
  return wrap;
}
function sizeRow(c, t) {
  const hostScale = (S.db.stats.rows[c.host] || {}).scale || 1;
  const k = ((c.stats || {}).scale ?? hostScale) / hostScale;
  const out = h("b", { class: "mono" }, "×" + k.toFixed(2));
  return h("div", { class: "trait" },
    h("div", { class: "trait-name" }, h("b", {}, t.label), h("div", { class: "faint" }, t.hint)),
    h("div", { class: "trait-like" }, out, k !== 1 ? h("button", { class: "small ghost", title: "Back to " + fname(c.host) + "'s size", onclick: () => edit((x) => { delete x.stats.scale; }) }, "↺") : null),
    h("div", { class: "trait-bar" }, h("input", { type: "range", min: 0.6, max: 1.6, step: 0.02, value: k, style: { width: "100%" },
      oninput: (e) => { out.textContent = "×" + (+e.target.value).toFixed(2); },
      onchange: (e) => edit((x) => { const v = +(+e.target.value * hostScale).toFixed(4); x.stats = x.stats || {}; if (Math.abs(+e.target.value - 1) < 1e-9) delete x.stats.scale; else x.stats.scale = v; }) }),
      h("div", { class: "ref-ends" }, h("span", {}, "smaller"), h("span", {}, fname(c.host) + "'s size at ×1"), h("span", {}, "bigger"))));
}
function openAdvancedStats() {
  S.ui.drawerMode = "stats";
  $("#drawer-title").textContent = "Advanced stats: every value";
  drawAdvancedStats();
  $("#drawer").classList.remove("hidden");
  $("#scrim").classList.remove("hidden");
}
function drawAdvancedStats() {
  const body = $("#drawer-body");
  const keep = body.scrollTop;
  body.innerHTML = "";
  body.appendChild(statsAdvanced());
  body.scrollTop = keep;
}

// The full table, every field of the fighter's params (Stats, Advanced stats).
function statsAdvanced() {
  const c = S.cur, u = S.ui;
  const tn = u.statTable === "motion" && S.db.motion ? "motion" : "stats";
  const T = TBL(tn);
  const host = T.rows[c.host] || {};
  const wrap = h("div", {});
  const nMotion = ((S.db.motion || {}).fields || []).length;
  wrap.appendChild(h("div", { class: "row", style: { marginBottom: "10px", gap: "0" } },
    [["stats", "Fighter params (" + S.db.stats.fields.length + ")", "weight, speeds, jumps, gravity, jab combo… (fighter_param)"],
     ["motion", "Dodges & rolls (" + nMotion + ")", "spot dodge, rolls and air dodges: their intangibility, cancel and stiff frames (fighter_param_motion)"]].map(([k, l, tip]) =>
      h("button", { class: (tn === k ? "primary" : ""), title: tip, disabled: k === "motion" && !nMotion, onclick: () => { u.statTable = k; renderTab(); } }, l))));
  if (tn === "motion") { wrap.appendChild(motionStats(host)); return wrap; }
  const copyAll = h("select", { onchange: (e) => { const f = e.target.value; e.target.value = ""; if (f) copyAllFrom(f); } },
    h("option", { value: "" }, "Copy every stat from…"), S.db.fighters.filter((f) => f.has_stats).sort((a, b) => a.name.localeCompare(b.name)).map((f) => h("option", { value: f.id }, f.name)));
  const list = h("div", {});
  const tb = h("div", { class: "toolbar" },
    h("input", { type: "search", placeholder: "Search " + S.db.stats.fields.length + " stats", value: u.statSearch, oninput: (e) => { u.statSearch = e.target.value; drawStats(); } }),
    h("label", { class: "row" }, h("input", { type: "checkbox", checked: u.statChanged, onchange: (e) => { u.statChanged = e.target.checked; drawStats(); } }), "Changed only"),
    h("label", { class: "row" }, h("input", { type: "checkbox", checked: u.statOther, onchange: (e) => { u.statOther = e.target.checked; drawStats(); } }), "Show the other " + (S.db.stats.fields.length - groupedFields().size) + " fields"),
    h("select", { title: "Order within each group", onchange: (e) => { u.statSort = e.target.value; drawStats(); } },
      [["group", "Order: as grouped"], ["name", "Order: name"], ["diff", "Order: most changed"], ["rank", "Order: roster rank"]].map(([v, l]) => h("option", { value: v, selected: u.statSort === v }, l))),
    h("select", { title: "Scale the key stats toward an archetype", onchange: (e) => { const a = e.target.value; e.target.value = ""; if (a) applyArchetype(a); } },
      h("option", { value: "" }, "Archetype…"), Object.keys(ARCHETYPES).map((a) => h("option", { value: a }, a))),
    h("span", { class: "spacer" }), copyAll,
    h("button", { class: "danger", onclick: () => edit((x) => { x.stats = {}; }) }, "Reset all"));
  wrap.appendChild(tb);
  wrap.appendChild(h("div", { class: "legend" }, h("span", {}, h("i", { style: { background: "var(--muted)" } }), fname(c.host) + " (host)"),
    h("span", {}, h("i", { style: { background: "var(--accent)" } }), c.name || "yours"), h("span", {}, h("i", { style: { background: "color-mix(in srgb, var(--info) 30%, transparent)" } }), "the roster's range")));
  wrap.appendChild(list);
  function drawStats() {
    list.innerHTML = "";
    const q = u.statSearch.toLowerCase();
    const groups = S.db.stat_groups.map((g) => ({ name: g.name, fields: g.fields.filter((f) => S.statType[f]), coupled: g.coupled }));
    if (u.statOther || q) {
      const used = groupedFields();
      groups.push({ name: "Other", fields: S.db.stats.fields.map((f) => f.name).filter((n) => !used.has(n) && !n.startsWith("0x")), coupled: null });
    }
    let any = false;
    for (const g of groups) {
      const fields = g.fields.filter((f) => (!q || f.toLowerCase().includes(q)) && (!u.statChanged || (f in (c.stats || {}))));
      sortFields(fields, host);
      if (!fields.length) continue;
      any = true;
      const sel = h("select", { onchange: (e) => { const f = e.target.value; e.target.value = ""; if (f) copyGroup(g, f); } },
        h("option", { value: "" }, "Copy group from…"), S.db.fighters.filter((f) => f.has_stats).sort((a, b) => a.name.localeCompare(b.name)).map((f) => h("option", { value: f.id }, f.name)));
      list.appendChild(h("div", { class: "group-head" }, h("h4", {}, g.name), h("span", { class: "pill" }, fields.filter((f) => f in (c.stats || {})).length + "/" + fields.length),
        h("span", { class: "spacer" }), sel, h("button", { class: "small", onclick: () => edit((x) => { for (const f of g.fields) delete x.stats[f]; }) }, "Reset group")));
      if (g.coupled && g.fields.some((f) => f in (c.stats || {}))) list.appendChild(h("div", { class: "group-note" }, S.db.coupled[g.coupled]));
      const t = h("table", { class: "data" });
      t.appendChild(h("thead", {}, h("tr", {}, ["Stat", fname(c.host), "Yours", "Against the roster", ""].map((x) => h("th", {}, x)))));
      const body = h("tbody");
      for (const f of fields.slice(0, g.name === "Other" && !q ? 400 : 1000)) body.appendChild(statRow(f, host));
      t.appendChild(body);
      list.appendChild(h("div", { class: "panel", style: { padding: "4px 8px" } }, t));
    }
    if (!any) list.appendChild(h("p", { class: "muted" }, "No stat matches."));
  }
  drawStats();
  return wrap;
}
// Each archetype multiplies key stats of the HOST'S row; the result is clamped into the roster's
// own range, so no archetype produces a value no fighter in the game has.
const ARCHETYPES = {
  "Heavyweight": { weight: 1.3, run_speed_max: 0.88, dash_speed: 0.9, air_speed_x_stable: 0.92, air_accel_y: 1.08, air_speed_y_stable: 1.08, jump_y: 0.92 },
  "Featherweight": { weight: 0.78, run_speed_max: 1.12, dash_speed: 1.1, air_speed_x_stable: 1.08, air_accel_y: 0.9, air_speed_y_stable: 0.92, jump_y: 1.1 },
  "Speedster": { run_speed_max: 1.25, dash_speed: 1.22, walk_speed_max: 1.2, air_speed_x_stable: 1.1, weight: 0.94 },
  "Floaty": { air_accel_y: 0.75, air_speed_y_stable: 0.8, air_speed_x_stable: 1.1, jump_y: 1.05, weight: 0.92 },
  "Fast faller": { air_accel_y: 1.25, air_speed_y_stable: 1.22, dive_speed_y: 1.15, jump_y: 1.05 },
  "Aerial ace": { air_speed_x_stable: 1.2, air_accel_x_mul: 1.25, jump_aerial_y: 1.15, jump_y: 1.08 },
};
function applyArchetype(name) {
  const mul = ARCHETYPES[name];
  edit((x) => {
    x.stats = x.stats || {};
    const hv = hostStats(x.host);
    for (const [k, m] of Object.entries(mul)) {
      if (typeof hv[k] !== "number" || !S.statRange[k]) continue;
      const r = S.statRange[k];
      let v = (x.stats[k] !== undefined ? x.stats[k] : hv[k]) * m;
      v = Math.max(r.min, Math.min(r.max, v));
      v = S.statType[k] === "int" ? Math.round(v) : +v.toFixed(4);
      if (v === hv[k]) delete x.stats[k]; else x.stats[k] = v;
    }
  });
  toast(name + " applied to the key stats (within the roster's range) — undo with Ctrl+Z", "good", 4000);
}
function sortFields(fields, host) {
  const c = S.cur, how = S.ui.statSort;
  const val = (f) => ((c.stats || {})[f] !== undefined ? c.stats[f] : host[f]);
  const rank = (f) => { const r = S.statRange[f]; const v = val(f); return r && typeof v === "number" ? (v - r.min) / ((r.max - r.min) || 1) : -1; };
  const diff = (f) => { const r = S.statRange[f]; const v = val(f), hv = host[f]; return r && typeof v === "number" && typeof hv === "number" ? Math.abs(v - hv) / ((r.max - r.min) || 1) : (v !== hv ? 1 : 0); };
  if (how === "name") fields.sort();
  else if (how === "diff") fields.sort((a, b) => diff(b) - diff(a));
  else if (how === "rank") fields.sort((a, b) => rank(b) - rank(a));
}
const STAT_HELP = {
  weight: "How hard the fighter is to launch. Higher survives longer.",
  scale: "The model's size multiplier. Hitbox reach of ported moves is corrected for it.",
  walk_speed_max: "Top walking speed.",
  dash_speed: "Initial dash speed.",
  run_speed_max: "Top running speed.",
  ground_brake: "How fast the fighter stops on the ground (traction).",
  jump_squat_frame: "Frames before leaving the ground on a jump.",
  jump_y: "Full hop height, as an initial velocity at this fighter's gravity.",
  mini_jump_y: "Short hop height.",
  jump_aerial_y: "Double jump height.",
  jump_count_max: "Jumps available, counting the ground jump.",
  air_speed_x_stable: "Top horizontal air speed (air drift).",
  air_accel_x_mul: "Air acceleration.",
  air_accel_y: "Gravity.",
  air_speed_y_stable: "Fall speed.",
  dive_speed_y: "Fast-fall speed.",
  landing_frame: "Landing lag after a jump.",
  attack_combo_max: "How many jab hits the combo chains (2 or 3).",
  combo_attack_12_end: "Frames jab 1 keeps the window open for jab 2.",
  combo_attack_13_end: "Frames jab 2 keeps the window open for jab 3.",
  attack100_type: "Whether the jab ends in a rapid jab, and how it is entered.",
  attack_4_hold_scale: "How much a smash attack grows while charged.",
  shield_radius: "Shield size.",
};
function motionStats(host) {
  const c = S.cur, u = S.ui;
  const T = TBL("motion");
  const fields = S.db.motion.fields.map((f) => f.name).filter((n) => !n.startsWith("0x") && (T.type[n] === "float" || T.type[n] === "int"));
  const groups = (S.db.motion_groups || []).map((g) => ({ name: g.name, prefix: g.prefix, fields: [] }));
  const byLen = groups.slice().sort((a, b) => b.prefix.length - a.prefix.length);
  const other = { name: "Other", fields: [] };
  for (const f of fields) (byLen.find((g) => f.startsWith(g.prefix)) || other).fields.push(f);
  if (other.fields.length) groups.push(other);
  const wrap = h("div", {});
  wrap.appendChild(h("div", { class: "group-note", style: { color: "var(--muted)", borderColor: "var(--line)", background: "var(--bg2)" } },
    "These live in a table with no per-fighter copy, so the roster owner answers them for this character when its status scripts ask (as it does Rat of Doom's air dodges). Frames are game frames."));
  const q = (u.statSearch || "").toLowerCase();
  wrap.appendChild(h("div", { class: "toolbar" },
    h("input", { type: "search", placeholder: "Search " + fields.length + " dodge stats", value: u.statSearch, oninput: (e) => { u.statSearch = e.target.value; renderTab(); } }),
    h("span", { class: "spacer" }),
    h("select", { onchange: (e) => { const f = e.target.value; e.target.value = ""; if (f) copyGroup({ name: "Every dodge stat", fields }, f, "motion"); } },
      h("option", { value: "" }, "Copy every dodge stat from…"), S.db.fighters.filter((f) => T.rows[f.id]).sort((a, b) => a.name.localeCompare(b.name)).map((f) => h("option", { value: f.id }, f.name))),
    h("button", { class: "danger", onclick: () => edit((x) => { x.motion = {}; }) }, "Reset all")));
  for (const g of groups) {
    const fs = g.fields.filter((f) => !q || f.includes(q));
    if (!fs.length) continue;
    const sel = h("select", { onchange: (e) => { const f = e.target.value; e.target.value = ""; if (f) copyGroup(g, f, "motion"); } },
      h("option", { value: "" }, "Copy group from…"), S.db.fighters.filter((f) => T.rows[f.id]).sort((a, b) => a.name.localeCompare(b.name)).map((f) => h("option", { value: f.id }, f.name)));
    wrap.appendChild(h("div", { class: "group-head" }, h("h4", {}, g.name), h("span", { class: "pill" }, fs.filter((f) => f in (c.motion || {})).length + "/" + fs.length),
      h("span", { class: "spacer" }), sel, h("button", { class: "small", onclick: () => edit((x) => { for (const f of g.fields) if (x.motion) delete x.motion[f]; }) }, "Reset group")));
    const t = h("table", { class: "data" });
    t.appendChild(h("thead", {}, h("tr", {}, ["Stat", fname(c.host), "Yours", "Against the roster", ""].map((x) => h("th", {}, x)))));
    t.appendChild(h("tbody", {}, fs.map((f) => statRow(f, host, "motion"))));
    wrap.appendChild(h("div", { class: "panel", style: { padding: "4px 8px" } }, t));
  }
  return wrap;
}
function TBL(name) {
  return name === "motion"
    ? { name, key: "motion", rows: (S.db.motion || {}).rows || {}, type: S.motionType || {}, range: S.motionRange || {}, label: "dodge stat" }
    : { name: "stats", key: "stats", rows: S.db.stats.rows, type: S.statType, range: S.statRange, label: "stat" };
}
function groupedFields() { return new Set(S.db.stat_groups.flatMap((g) => g.fields)); }
function statRow(f, host, tn = "stats") {
  const T = TBL(tn);
  const c = S.cur, t = T.type[f];
  const hv = host[f];
  const mine = (c[T.key] || {})[f];
  const val = mine !== undefined ? mine : hv;
  const changed = mine !== undefined && mine !== hv;
  let input;
  if (t === "bool") {
    input = h("input", { type: "checkbox", checked: !!val, disabled: tn === "motion", onchange: (e) => setStat(f, e.target.checked, tn) });
  } else if (t === "hash40") {
    const opts = [...new Set(Object.values(T.rows).map((r) => r[f]).filter((v) => typeof v === "string"))].sort();
    input = h("select", { disabled: tn === "motion", onchange: (e) => setStat(f, e.target.value, tn) }, opts.map((o) => h("option", { value: o, selected: o === val }, o)));
  } else {
    input = h("input", { type: "number", step: t === "int" ? 1 : "any", value: val ?? "", onchange: (e) => {
      const raw = e.target.value;
      if (raw === "") { setStat(f, undefined, tn); return; }
      const n = t === "int" ? Math.round(+raw) : +raw;
      if (!Number.isFinite(n)) { toast(f + " needs a number", "warn"); return; }
      setStat(f, n, tn);
    } });
  }
  const range = T.range[f];
  let bar = h("span", { class: "faint" }, t === "hash40" ? "enum" : t === "bool" ? "" : "–");
  if (range && typeof val === "number") {
    const span = (range.max - range.min) || 1;
    const pos = (v) => Math.max(0, Math.min(100, ((v - range.min) / span) * 100)) + "%";
    bar = h("div", { class: "range-bar", title: `roster ${fmt(range.min)} – ${fmt(range.max)}, median ${fmt(range.median)} · click for every fighter's` },
      h("div", { class: "fill", style: { left: "0%", right: "0%" } }),
      typeof hv === "number" ? h("div", { class: "tick host", style: { left: pos(hv) } }) : null,
      h("div", { class: "tick mine", style: { left: pos(val) } }));
  }
  return h("tr", { class: "stat-row" + (changed ? " changed" : "") },
    h("td", { class: "name mono", title: STAT_HELP[f] ? f + ": " + STAT_HELP[f] : f }, f, STAT_HELP[f] ? h("div", { class: "faint", style: { fontFamily: "var(--sans)", fontSize: "11px", fontWeight: 400 } }, STAT_HELP[f]) : null),
    h("td", { class: "num" }, fmt(hv)),
    h("td", { class: "val" }, input),
    h("td", range && typeof val === "number" ? { class: "bar-cell", title: "Click for every fighter's " + f, onclick: () => statPicker(f, tn) } : {}, bar),
    h("td", {}, mine !== undefined ? h("button", { class: "small ghost", title: "Back to the host's", onclick: () => setStat(f, undefined, tn) }, "↺") : null));
}
function statPicker(f, tn = "stats") {
  const T = TBL(tn);
  const rows = S.db.fighters.filter((x) => typeof (T.rows[x.id] || {})[f] === "number").map((x) => ({ x, v: T.rows[x.id][f] }));
  rows.sort((a, b) => b.v - a.v);
  const r = T.range[f];
  const mine = (S.cur[T.key] || {})[f] ?? (T.rows[S.cur.host] || {})[f];
  const list = h("div", { style: { maxHeight: "55vh", overflow: "auto" } }, rows.map(({ x, v }) => h("div", {
    class: "lib-item" + (x.id === S.cur.host ? " active" : ""), style: { animation: "none" },
    onclick: () => { $("#modal").classList.add("hidden"); setStat(f, v, tn); toast(f + " = " + fmt(v) + " (" + x.name + "'s)", "good", 1800); },
  }, avatar(x.id, "s"), h("div", { class: "meta" }, h("div", { class: "nm" }, x.name), h("div", { class: "sub" }, x.id === S.cur.host ? "the host" : x.series)),
    h("div", { style: { width: "120px" } }, h("div", { class: "bar-track" }, h("div", { class: "b mine", style: { width: Math.max(2, ((v - r.min) / ((r.max - r.min) || 1)) * 100) + "%" } }))),
    h("b", { class: "mono", style: { width: "70px", textAlign: "right", color: v === mine ? "var(--accent)" : "" } }, fmt(v)))));
  modal(f, h("div", {}, STAT_HELP[f] ? h("p", { class: "muted" }, STAT_HELP[f]) : null, h("p", { class: "faint" }, "Every fighter's value, highest first. Click one to use it."), list), [{ label: "Close" }]);
}
function setStat(f, v, tn = "stats") {
  const T = TBL(tn);
  edit((x) => {
    x[T.key] = x[T.key] || {};
    const hv = (T.rows[x.host] || {})[f];
    if (v === undefined || v === hv) delete x[T.key][f]; else x[T.key][f] = v;
  }, { quiet: true });
  renderTab();
}
function copyGroup(g, f, tn = "stats") {
  const T = TBL(tn);
  const src = T.rows[f] || {};
  edit((x) => {
    x[T.key] = x[T.key] || {};
    const hv = T.rows[x.host] || {};
    for (const k of g.fields) if (k in src && (tn !== "motion" || typeof src[k] === "number")) {
      if (src[k] === hv[k]) delete x[T.key][k]; else x[T.key][k] = src[k];
    }
  });
  toast(g.name + " copied from " + fname(f), "good");
}
function copyAllFrom(f) {
  const src = hostStats(f);
  confirmBox("Copy every stat from " + fname(f) + "?", "All " + Object.keys(src).length + " fields, including size-dependent ones. Hitbox reach is not a stat: it comes with each move's animation.", "Copy all", () => {
    edit((x) => {
      const hv = hostStats(x.host);
      x.stats = {};
      for (const [k, v] of Object.entries(src)) if (v !== hv[k] && S.statType[k] && !k.startsWith("0x")) x.stats[k] = v;
    });
    toast("Every stat copied from " + fname(f), "good");
  });
}

// ---- Overview ----------------------------------------------------------------------------------
const KEY_STATS = [
  ["weight", "Weight"], ["run_speed_max", "Run speed"], ["dash_speed", "Dash"], ["air_speed_x_stable", "Air speed"],
  ["air_speed_y_stable", "Fall speed"], ["jump_y", "Jump"], ["air_accel_y", "Gravity"], ["walk_speed_max", "Walk"],
];
// ---- jumps: the arc a spec's stats give, frame by frame ------------------------------------------
// THE MODEL, fitted against Ultimate Frame Data's measured jump durations (ultimateframedata.com/
// stats) for all 89 fighters: 352 of the 356 numbers (98.9%) within one frame, mean error 0.3.
//   * a full hop first rises to jump_initial_y over four frames (SmashWiki, "Jump": the first
//     frames of a full hop are sped up), then rises ballistically through the rest of jump_y;
//     a short hop is ballistic all the way to mini_jump_y
//   * each frame the speed changes first, then the position (semi-implicit), gravity air_accel_y
//   * the fall accelerates to air_speed_y_stable; a fast fall drops at dive_speed_y from the
//     frame after the one whose speed crossed zero (the apex frame moves at that last small speed)
function jumpArc(st, full, ff) {
  const g = +st.air_accel_y, vmax = +st.air_speed_y_stable, dive = +st.dive_speed_y;
  const h0 = +(full ? st.jump_y : st.mini_jump_y), boost = full ? +st.jump_initial_y || 0 : 0;
  if (!(g > 0) || !(h0 > 0) || !(vmax > 0)) return null;
  const pts = [[0, 0]];
  let y = 0, n = 0, v, falling = false;
  for (let k = 0; k < 4 && boost; k++) { n++; y += boost / 4; pts.push([n, y]); }
  v = Math.sqrt(2 * g * Math.max(h0 - boost, 0));
  while (n < 900) {
    n++;
    if (!falling) { v -= g; if (v <= 0) falling = true; }
    else v = ff ? -dive : Math.max(v - g, -vmax);
    y += v;
    pts.push([n, Math.max(y, 0)]);
    if (y <= 0) break;
  }
  return { pts, frames: n, apex: Math.max(...pts.map((p) => p[1])), apexAt: pts.reduce((a, p) => (p[1] > a[1] ? p : a))[0] };
}
function jumpsPanel(c) {
  const mine = {}, host = hostStats(c.host);
  for (const k of ["jump_y", "mini_jump_y", "jump_initial_y", "air_accel_y", "air_speed_y_stable", "dive_speed_y", "jump_squat_frame", "jump_aerial_y"]) mine[k] = statOf(c, k);
  const showFF = !!S.ui.jumpFF;
  const curves = [];
  const add = (st, who, full, ff) => { const a = jumpArc(st, full, ff); if (a) curves.push({ a, who, full, ff }); };
  for (const [st, who] of [[host, "host"], [mine, "you"]]) {
    add(st, who, true, false); add(st, who, false, false);
    if (showFF) { add(st, who, true, true); add(st, who, false, true); }
  }
  if (!curves.length) return h("p", { class: "muted" }, "These stats give no jump to draw.");
  const W = 900, H = 260, L = 44, B = 30, T = 12, R = 12;
  const fx = Math.max(...curves.map((x) => x.a.frames)) * 1.04, fy = Math.max(...curves.map((x) => x.a.apex)) * 1.12;
  const X = (f) => L + (f / fx) * (W - L - R), Y = (v) => H - B - (v / fy) * (H - B - T);
  const svg = s("svg", { viewBox: `0 0 ${W} ${H}`, width: "100%", role: "img", "aria-label": "jump arcs" });
  for (let f = 0; f <= fx; f += 10) {
    svg.appendChild(s("line", { x1: X(f), x2: X(f), y1: T, y2: H - B, stroke: "var(--line)", "stroke-width": 1 }));
    svg.appendChild(s("text", { x: X(f), y: H - B + 16, fill: "var(--faint)", "font-size": 11, "text-anchor": "middle" }, f));
  }
  for (let v = 0; v <= fy; v += 10) {
    svg.appendChild(s("line", { x1: L, x2: W - R, y1: Y(v), y2: Y(v), stroke: "var(--line)", "stroke-width": v ? 1 : 1.5 }));
    svg.appendChild(s("text", { x: L - 6, y: Y(v) + 4, fill: "var(--faint)", "font-size": 11, "text-anchor": "end" }, v));
  }
  svg.appendChild(s("text", { x: W - R, y: H - 4, fill: "var(--faint)", "font-size": 11, "text-anchor": "end" }, "frames airborne"));
  for (const cv of curves) {
    const d = cv.a.pts.map((p, i) => (i ? "L" : "M") + X(p[0]).toFixed(1) + " " + Y(p[1]).toFixed(1)).join(" ");
    const col = cv.who === "you" ? (c.color || "var(--accent)") : "var(--muted)";
    const label = (cv.who === "you" ? (c.name || "yours") : fname(c.host)) + " · " + (cv.full ? "full hop" : "short hop") + (cv.ff ? ", fast fall" : "");
    const path = s("path", { d, fill: "none", stroke: col, "stroke-width": cv.full ? 2.6 : 1.8, "stroke-dasharray": cv.who === "host" ? "6 5" : cv.ff ? "2 4" : null,
      opacity: cv.ff ? 0.75 : 1, class: "jump-arc" }, s("title", {}, `${label}: ${cv.a.frames} frames, apex ${fmt(cv.a.apex, 1)} on frame ${cv.a.apexAt}`));
    svg.appendChild(path);
    // The arc draws itself in.
    requestAnimationFrame(() => {
      const len = path.getTotalLength ? path.getTotalLength() : 0;
      if (!len) return;
      path.style.strokeDasharray = path.getAttribute("stroke-dasharray") || len;
      if (!path.getAttribute("stroke-dasharray")) { path.style.strokeDashoffset = len; path.getBoundingClientRect(); path.style.transition = "stroke-dashoffset .9s ease"; path.style.strokeDashoffset = 0; }
    });
  }
  const row = (who, st) => {
    const a = (full, ff) => { const r = jumpArc(st, full, ff); return r ? r.frames : "–"; };
    const fh = jumpArc(st, true, false);
    return h("tr", {}, h("td", {}, who), h("td", { class: "num" }, fmt(st.jump_squat_frame)), h("td", { class: "num" }, a(false, false)), h("td", { class: "num" }, a(true, false)),
      h("td", { class: "num" }, a(false, true)), h("td", { class: "num" }, a(true, true)), h("td", { class: "num" }, fh ? fmt(fh.apex, 1) : "–"), h("td", { class: "num" }, fh ? fh.apexAt : "–"));
  };
  const t = h("table", { class: "data" }, h("thead", {}, h("tr", {}, ["", "Jump squat", "Short hop", "Full hop", "SH fast fall", "FH fast fall", "Apex", "Apex frame"].map((x) => h("th", {}, x)))),
    h("tbody", {}, row(c.name || "Yours", mine), row(fname(c.host), host)));
  return h("div", {},
    h("div", { class: "row", style: { marginBottom: "6px" } },
      h("span", { class: "muted", style: { fontSize: "12px" } }, "Airborne frames from the jump, gravity and fall stats; checked against Ultimate Frame Data's measured durations for every fighter (within a frame for 99% of them)."),
      h("span", { class: "spacer" }),
      h("label", { class: "row" }, h("input", { type: "checkbox", checked: showFF, onchange: (e) => { S.ui.jumpFF = e.target.checked; renderTab(); } }), "fast falls")),
    svg, h("div", { class: "table-wrap", style: { marginTop: "6px" } }, t));
}
function statOf(spec, k) { return (spec.stats || {})[k] !== undefined ? spec.stats[k] : hostStats(spec.host)[k]; }
function tabOverview() {
  const c = S.cur;
  const col = c.color || "#ff7a45";
  const hero = h("div", { class: "hero-card", style: { background: `radial-gradient(circle at 20% 0%, ${shade(col, 18)}, ${col} 45%, ${shade(col, -38)})` } },
    h("div", { class: "glyph" }, initials(c.name || "?")),
    h("div", { class: "on" }, "on ", fname(c.host), "'s body"),
    h("div", { class: "bigname" }, c.name || "Unnamed"),
    h("div", { class: "on", style: { marginTop: "6px" } }, `${c.colours} colour${c.colours > 1 ? "s" : ""} · ${charMoves(c)} moves from other fighters · ${Object.keys(c.stats || {}).length} stats changed`),
    (c.tags || []).length ? h("div", { class: "row", style: { marginTop: "10px" } }, c.tags.map((t) => h("span", { class: "badge", style: { color: "#fff", borderColor: "rgba(255,255,255,.5)" } }, t))) : null,
    h("div", { class: "row", style: { marginTop: "10px", gap: "6px" } }, optionBadges(c).map((t) => h("span", { class: "badge", style: { color: "#fff", borderColor: "rgba(255,255,255,.5)" } }, t))),
    c.notes ? h("p", { style: { maxWidth: "420px", opacity: .9 } }, c.notes) : null);
  const bars = h("div", { class: "bars" });
  for (const [k, label] of KEY_STATS) {
    const r = S.statRange[k];
    if (!r) continue;
    const mine = statOf(c, k), hv = hostStats(c.host)[k];
    // Yours and the body's on the roster's own scale, the lightest/slowest and heaviest/fastest named.
    bars.appendChild(h("div", { class: "bar-row ref" }, h("span", {}, label), refBar(k, mine, hv), h("span", { class: "mono" }, fmt(mine, 2))));
  }
  const moves = h("div", { class: "movelist" }, S.db.slots.map((slot) => {
    const src = (c.moves || {})[slot.id];
    const ported = src && src !== c.host;
    const m = moveOf(ported ? src : c.host, slot.id);
    const st = slotState(slot.id);
    return h("div", {}, h("span", {}, slot.label), h("span", { class: ported && st.kind !== "no" ? "" : "faint", title: st.why || "" },
      !ported ? fname(c.host) + "'s" : st.kind === "no" ? fname(c.host) + "'s (" + fname(src) + "'s can't come over yet)" : fname(src) + (st.kind === "part" ? " (partly)" : "")));
  }));
  return h("div", {},
    h("div", { class: "row", style: { justifyContent: "flex-end", marginBottom: "8px" } },
      h("button", { onclick: () => { const cv = cardPng(c); cv.style.width = "100%"; cv.style.borderRadius = "14px";
        modal("The character card", h("div", {}, cv), [{ label: "Close" }, { label: "Save as PNG", kind: "primary", run: () => downloadCard(c) }]); } }, "Card preview"),
      h("button", { class: "primary", onclick: () => downloadCard(c) }, "Save the card as PNG")),
    h("div", { class: "hero" }, hero, h("div", { class: "panel" },
      h("div", { class: "row" }, h("h3", { style: { margin: 0 } }, "Its shape, against the roster"), h("span", { class: "spacer" }),
        h("select", { onchange: (e) => { S.ui.compare = e.target.value; renderTab(); } },
          h("option", { value: "" }, "Compare with…"), S.db.fighters.filter((f) => f.has_stats).sort((a, b) => a.name.localeCompare(b.name)).map((f) => h("option", { value: f.id, selected: S.ui.compare === f.id }, f.name)))),
      radar(c, S.ui.compare))),
    h("div", { class: "panel", style: { marginTop: "16px" } }, h("h3", {}, "Speed against power, slot by slot"), scatter(c)),
    h("div", { class: "panel", style: { marginTop: "16px" } }, h("h3", {}, "Jumps and falls"), jumpsPanel(c)),
    h("div", { class: "panel", style: { marginTop: "16px" } }, h("h3", {}, "Moveset reel"), moveReel(c)),
    h("div", { class: "grid2", style: { marginTop: "16px" } },
      h("div", { class: "panel" }, h("h3", {}, "Against the whole roster"), h("div", { class: "legend" }, h("span", {}, h("i", { style: { background: "var(--accent)" } }), c.name || "yours"), h("span", {}, h("i", { style: { background: "var(--muted)" } }), fname(c.host) + "'s body"), h("span", {}, "each bar runs from the lowest fighter to the highest")), bars),
      h("div", { class: "panel" }, h("h3", {}, "Moveset"), moves)));
}
function moveReel(c) {
  // What ships in each slot: the chosen move, or the body's own where that one can't come over.
  const shipped = (slot) => {
    const src = (c.moves || {})[slot.id];
    return src && src !== c.host && slotState(slot.id, c).kind !== "no" ? src : c.host;
  };
  const slots = S.db.slots.filter((slot) => moveOf(shipped(slot), slot.id) && (moveOf(shipped(slot), slot.id).hitboxes || 0) > 0);
  if (!slots.length) return h("p", { class: "muted" }, "No move with hitboxes to play.");
  const st = { i: 0, auto: false };
  const holder = h("div", { style: { marginTop: "10px" } });
  const chips = h("div", { class: "reel-chips" }, slots.map((slot, i) => {
    const src = shipped(slot);
    return h("button", { class: "small reel-chip" + (src !== c.host ? " ported" : ""), title: slot.label + ": " + fname(src) + "'s", onclick: () => { st.auto = false; autoBox.checked = false; show(i, false); } },
      avatar(src, "s"), slot.label);
  }));
  const autoBox = h("input", { type: "checkbox", onchange: (e) => { st.auto = e.target.checked; if (st.auto) show(st.i, true); } });
  async function show(i, autoplay) {
    st.i = i;
    [...chips.children].forEach((b, k) => b.classList.toggle("active", k === i));
    const slot = slots[i], src = shipped(slot);
    const key = src + "/" + slot.id;
    holder.innerHTML = "";
    holder.appendChild(h("div", { class: "muted" }, h("span", { class: "spinner" }), " reading ", fname(src), "'s ", slot.label, "…"));
    try { detailCache[key] = detailCache[key] || await api("/api/move/" + src + "/" + slot.id); } catch (e) { holder.innerHTML = ""; holder.appendChild(h("div", { class: "msg err" }, e.message)); return; }
    if (st.i !== i) return;
    holder.innerHTML = "";
    holder.appendChild(posePlayer(src, slot.id, detailCache[key], { flush: true, autoplay,
      title: slot.label + " · " + fname(src) + "'s" + (src === c.host ? " (the host's own)" : ""),
      onLoop: () => { if (!st.auto) return false; show((st.i + 1) % slots.length, true); return true; } }));
  }
  const wrap = h("div", {},
    h("div", { class: "row", style: { flexWrap: "wrap", gap: "10px" } },
      h("span", { class: "muted", style: { fontSize: "12px" } }, "Every slot that ships a hitbox, on the fighter whose animation it plays."),
      h("span", { class: "spacer" }),
      h("button", { class: "small", title: "Previous slot", onclick: () => show((st.i - 1 + slots.length) % slots.length, st.auto) }, "◀ prev"),
      h("button", { class: "small", title: "Next slot", onclick: () => show((st.i + 1) % slots.length, st.auto) }, "next ▶"),
      h("label", { class: "row", title: "Play each move once, then the next" }, autoBox, "play through")),
    chips, holder);
  show(0, false);
  return wrap;
}
function scatter(c) {
  const pts = [];
  for (const slot of S.db.slots) {
    const src = (c.moves || {})[slot.id];
    const ported = src && src !== c.host;
    const hm = moveOf(c.host, slot.id), m = moveOf(ported ? src : c.host, slot.id);
    if (m && typeof m.first_active === "number" && typeof m.max_damage === "number")
      pts.push({ slot, m, hm, ported, src });
  }
  if (!pts.length) return h("p", { class: "muted" }, "No move with both a startup and a damage to plot.");
  const xs = pts.flatMap((p) => [p.m.first_active, p.hm && typeof p.hm.first_active === "number" ? p.hm.first_active : p.m.first_active]);
  const ys = pts.flatMap((p) => [p.m.max_damage, p.hm && typeof p.hm.max_damage === "number" ? p.hm.max_damage : p.m.max_damage]);
  const W = 900, H = 300, L = 46, B = 34, T = 10, R = 14;
  const x0 = 0, x1 = Math.max(10, ...xs) * 1.08, y0 = 0, y1 = Math.max(10, ...ys) * 1.1;
  const X = (v) => L + ((v - x0) / (x1 - x0)) * (W - L - R), Y = (v) => H - B - ((v - y0) / (y1 - y0)) * (H - B - T);
  const svg = s("svg", { viewBox: `0 0 ${W} ${H}`, width: "100%", role: "img", "aria-label": "startup against damage" });
  for (let v = 0; v <= x1; v += x1 > 40 ? 10 : 5) {
    svg.appendChild(s("line", { x1: X(v), x2: X(v), y1: T, y2: H - B, stroke: "var(--line)" }));
    svg.appendChild(s("text", { x: X(v), y: H - B + 16, fill: "var(--faint)", "font-size": 11, "text-anchor": "middle" }, v));
  }
  for (let v = 0; v <= y1; v += y1 > 30 ? 10 : 5) {
    svg.appendChild(s("line", { x1: L, x2: W - R, y1: Y(v), y2: Y(v), stroke: "var(--line)" }));
    svg.appendChild(s("text", { x: L - 8, y: Y(v) + 4, fill: "var(--faint)", "font-size": 11, "text-anchor": "end" }, v + "%"));
  }
  svg.appendChild(s("text", { x: W - R, y: H - 4, fill: "var(--muted)", "font-size": 11, "text-anchor": "end" }, "startup frame → (left is faster)"));
  svg.appendChild(s("text", { x: L, y: T + 2, fill: "var(--muted)", "font-size": 11 }, "↑ damage"));
  for (const p of pts) {
    if (p.ported && p.hm && typeof p.hm.first_active === "number" && typeof p.hm.max_damage === "number") {
      svg.appendChild(s("line", { x1: X(p.hm.first_active), y1: Y(p.hm.max_damage), x2: X(p.m.first_active), y2: Y(p.m.max_damage),
        stroke: "var(--accent)", "stroke-dasharray": "3 3", opacity: .55 }));
      svg.appendChild(s("circle", { cx: X(p.hm.first_active), cy: Y(p.hm.max_damage), r: 4, fill: "none", stroke: "var(--muted)" },
        s("title", {}, `${p.slot.label}, ${fname(c.host)}'s: frame ${p.hm.first_active}, ${p.hm.max_damage}%`)));
    }
    const dot = s("circle", { cx: X(p.m.first_active), cy: Y(p.m.max_damage), r: p.ported ? 6 : 4, fill: p.ported ? "var(--accent)" : "var(--line2)",
      stroke: "var(--bg)", "stroke-width": 1.5, style: "cursor:pointer" },
      s("title", {}, `${p.slot.label}: ${fname(p.src)}'s, frame ${p.m.first_active}, ${p.m.max_damage}%`));
    dot.addEventListener("click", () => { setTab("moves"); openBrowser(p.slot.id); });
    svg.appendChild(dot);
  }
  return h("div", {}, h("div", { class: "legend" },
    h("span", {}, h("i", { style: { background: "var(--accent)" } }), "ported (yours)"),
    h("span", {}, h("i", { style: { background: "transparent", border: "1px solid var(--muted)" } }), fname(c.host) + "'s, where replaced"),
    h("span", {}, h("i", { style: { background: "var(--line2)" } }), "kept from the host"), h("span", { class: "faint" }, "click a dot to browse that slot")), svg);
}
// ---- the character card, as a PNG ------------------------------------------------------------------
function cardPng(c) {
  const W = 1200, H = 675, cv = document.createElement("canvas");
  cv.width = W; cv.height = H;
  const g = cv.getContext("2d");
  const col = c.color || "#ff7a45";
  const grad = g.createLinearGradient(0, 0, W, H);
  grad.addColorStop(0, shade(col, 18)); grad.addColorStop(0.5, col); grad.addColorStop(1, shade(col, -40));
  g.fillStyle = grad; g.fillRect(0, 0, W, H);
  g.globalAlpha = 0.1; g.fillStyle = "#fff"; g.font = "900 420px Segoe UI, sans-serif"; g.fillText(initials(c.name || "?"), 640, 600); g.globalAlpha = 1;
  g.fillStyle = "rgba(0,0,0,.28)"; g.fillRect(0, H - 228, W, 228);
  g.fillStyle = "#fff"; g.font = "600 26px Segoe UI, sans-serif"; g.fillText("on " + fname(c.host) + "'s body", 56, 82);
  g.font = "800 84px Segoe UI, sans-serif"; g.fillText(c.name || "Unnamed", 50, 170);
  g.font = "500 24px Segoe UI, sans-serif"; g.globalAlpha = 0.9;
  g.fillText(`${c.colours} colour${c.colours > 1 ? "s" : ""} · c${c.base}–c${c.base + c.colours - 1} · ${charMoves(c)} moves ported · ${Object.keys(c.stats || {}).length + Object.keys(c.motion || {}).length} stats changed`, 56, 214);
  g.globalAlpha = 1;
  // Key stats, as bars on the roster's own scale; the host's value as a white tick.
  let y = 244;
  for (const [k, label] of KEY_STATS.slice(0, 6)) {
    const r = S.statRange[k]; if (!r) continue;
    const v = statOf(c, k), hv = hostStats(c.host)[k];
    const pct = (x) => Math.max(0.02, Math.min(1, (x - r.min) / ((r.max - r.min) || 1)));
    g.font = "600 20px Segoe UI, sans-serif"; g.fillStyle = "#fff"; g.fillText(label, 56, y + 15);
    g.fillStyle = "rgba(255,255,255,.22)"; g.fillRect(200, y, 380, 18);
    g.fillStyle = "#fff"; g.fillRect(200, y, 380 * pct(v), 18);
    if (typeof hv === "number") { g.fillStyle = "rgba(0,0,0,.6)"; g.fillRect(200 + 380 * pct(hv) - 2, y - 4, 4, 26); }
    g.font = "600 18px Consolas, monospace"; g.fillStyle = "#fff"; g.fillText(fmt(v, 2), 596, y + 15);
    y += 30;
  }
  // The moveset: what is ported, two columns.
  const ported = S.db.slots.filter((x) => (c.moves || {})[x.id] && c.moves[x.id] !== c.host);
  g.font = "700 22px Segoe UI, sans-serif"; g.fillStyle = "#fff"; g.fillText("Moveset", 56, H - 196);
  g.font = "500 18px Segoe UI, sans-serif";
  ported.slice(0, 24).forEach((x, i) => {
    const colx = 56 + Math.floor(i / 6) * 280, rowy = H - 162 + (i % 6) * 26;
    g.globalAlpha = slotState(x.id, c).kind === "no" ? 0.55 : 1;
    g.fillText(`${x.label}: ${fname(c.moves[x.id])}`, colx, rowy);
  });
  g.globalAlpha = 1;
  if (ported.length > 24) { g.font = "600 18px Segoe UI, sans-serif"; g.fillText(`+ ${ported.length - 24} more`, 56 + 3 * 280, H - 12); }
  g.font = "500 16px Segoe UI, sans-serif"; g.globalAlpha = 0.75; g.textAlign = "right"; g.fillText("Fighter Builder · SSBU 13.0.5", W - 40, 44); g.textAlign = "left"; g.globalAlpha = 1;
  return cv;
}
function downloadCard(c) {
  const cv = cardPng(c);
  cv.toBlob((blob) => {
    const a = h("a", { href: URL.createObjectURL(blob), download: (c.name_id || c.id) + "-card.png" });
    document.body.appendChild(a); a.click(); a.remove();
    toast("Card saved", "good", 1500);
  });
}
function optionBadges(c) {
  const o = c.options || {}, out = [];
  out.push(o.effects === "source" ? "source effects" : "engine effects");
  if ((o.damage_mul ?? 1) !== 1) out.push("damage ×" + o.damage_mul);
  if ((o.kbg_mul ?? 1) !== 1) out.push("knockback ×" + o.kbg_mul);
  if (o.scale_hitboxes === false) out.push("no size correction");
  return out;
}
function radar(c, other) {
  const axes = KEY_STATS.slice(0, 6).filter(([k]) => S.statRange[k]);
  const W = 320, R = 110, cx = W / 2, cy = W / 2 - 6;
  const svg = s("svg", { viewBox: `0 0 ${W} ${W - 10}`, width: "100%", style: "max-width:360px" });
  const pt = (i, v) => { const a = -Math.PI / 2 + (i / axes.length) * Math.PI * 2; return [cx + Math.cos(a) * R * v, cy + Math.sin(a) * R * v]; };
  for (const lvl of [0.25, 0.5, 0.75, 1]) svg.appendChild(s("polygon", { points: axes.map((_, i) => pt(i, lvl).join(",")).join(" "), fill: "none", stroke: "var(--line)" }));
  axes.forEach(([k, label], i) => {
    const [x, y] = pt(i, 1.18);
    svg.appendChild(s("line", { x1: cx, y1: cy, x2: pt(i, 1)[0], y2: pt(i, 1)[1], stroke: "var(--line)" }));
    svg.appendChild(s("text", { x, y: y - 5, fill: "var(--muted)", "font-size": 11, "text-anchor": "middle", "dominant-baseline": "middle" }, label));
    // The edge of the chart is the roster's top fighter for that stat.
    const top = (S.statRange[k] || {}).maxBy || [];
    if (top.length) svg.appendChild(s("text", { x, y: y + 8, fill: "var(--faint)", "font-size": 9, "text-anchor": "middle", "dominant-baseline": "middle" }, "edge: " + fname(top[0])));
  });
  const norm = (spec, k) => { const r = S.statRange[k]; return Math.max(0.04, Math.min(1, (statOf(spec, k) - r.min) / ((r.max - r.min) || 1))); };
  const host = { host: c.host, stats: {} };
  svg.appendChild(s("polygon", { points: axes.map(([k], i) => pt(i, norm(host, k)).join(",")).join(" "), fill: "color-mix(in srgb, var(--muted) 18%, transparent)", stroke: "var(--muted)", "stroke-dasharray": "4 3" }));
  if (other && S.db.stats.rows[other]) {
    svg.appendChild(s("polygon", { points: axes.map(([k], i) => pt(i, norm({ host: other, stats: {} }, k)).join(",")).join(" "), fill: "color-mix(in srgb, var(--info) 18%, transparent)", stroke: "var(--info)", "stroke-width": 1.5 }));
  }
  const poly = s("polygon", { points: axes.map(([k], i) => pt(i, norm(c, k)).join(",")).join(" "), fill: "color-mix(in srgb, var(--accent) 28%, transparent)", stroke: "var(--accent)", "stroke-width": 2 });
  poly.style.transformOrigin = `${cx}px ${cy}px`;
  poly.animate([{ transform: "scale(.2)", opacity: 0 }, { transform: "scale(1)", opacity: 1 }], { duration: 450, easing: "cubic-bezier(.2,.8,.2,1)" });
  svg.appendChild(poly);
  return h("div", {}, h("div", { class: "legend", style: { justifyContent: "center" } },
    h("span", {}, h("i", { style: { background: "var(--accent)" } }), c.name || "yours"),
    h("span", {}, h("i", { style: { background: "var(--muted)" } }), fname(c.host) + " (host)"),
    other ? h("span", {}, h("i", { style: { background: "var(--info)" } }), fname(other)) : null), h("div", { class: "radar-wrap" }, svg));
}

// ---- Make mod: the finished mod as a folder to drop onto the SD card (export.py) -----------------
const INSTALL_STEPS = [
  "Put your Switch's SD card in your computer.",
  "Drag the \"atmosphere\" and \"ultimate\" folders from the mod's folder onto the top level of the card, where its own \"atmosphere\" folder is. If Windows asks to merge folders or replace files, say yes. (On a Mac, hold Option while dropping and choose Merge.)",
  "Put the card back and start Smash: your fighters are on the character select screen.",
];
function installSteps() {
  return h("ol", { class: "how", style: { margin: "6px 0 0" } }, INSTALL_STEPS.map((t) => h("li", {}, t)));
}
function makeMod(preselect) {
  if (S.dirty) saveNow();
  const pick = new Set(preselect || (S.cur ? [S.cur.id] : []));
  const card = $("#modal-card");
  card.innerHTML = "";
  const close = () => $("#modal").classList.add("hidden");
  const nameIn = h("input", { style: { width: "100%" }, maxlength: 60 });
  const autoName = () => (pick.size === 1 ? (S.chars.find((c) => pick.has(c.id)) || {}).name : "Fighter Builder mods") || "Fighter Builder mods";
  let nameTouched = false;
  nameIn.value = autoName();
  nameIn.oninput = () => { nameTouched = true; };
  const list = h("div", { class: "make-list" });
  const go = h("button", { class: "primary big" }, "Make mod");
  const drawList = () => {
    list.innerHTML = "";
    for (const c of S.chars.slice().sort((a, b) => a.name.localeCompare(b.name))) {
      const on = pick.has(c.id);
      list.appendChild(h("label", { class: "make-item" + (on ? " on" : "") },
        h("input", { type: "checkbox", checked: on, onchange: (e) => {
          if (e.target.checked) pick.add(c.id); else pick.delete(c.id);
          if (!nameTouched) nameIn.value = autoName();
          drawList();
        } }),
        charAvatar(c, "s"), h("div", { class: "meta" }, h("div", { class: "nm" }, c.name), h("div", { class: "sub" }, fname(c.host) + "'s body · " + charMoves(c) + " moves"))));
    }
    go.disabled = !pick.size;
    go.textContent = pick.size > 1 ? "Make mod (" + pick.size + " fighters)" : "Make mod";
  };
  drawList();
  const body = h("div", {},
    h("p", { class: "muted" }, "Pick the fighters to put in the mod. You get one folder, laid out like your SD card, to drag onto the card in one go."),
    h("div", { class: "row", style: { marginBottom: "6px" } },
      h("button", { class: "small", onclick: () => { S.chars.forEach((c) => pick.add(c.id)); if (!nameTouched) nameIn.value = autoName(); drawList(); } }, "All"),
      h("button", { class: "small", onclick: () => { pick.clear(); if (!nameTouched) nameIn.value = autoName(); drawList(); } }, "None")),
    list,
    field("Mod name", nameIn, "The folder's name."));
  const status = h("div", {});
  const actions = h("div", { class: "modal-actions" }, h("button", { onclick: close }, "Close"), go);
  card.appendChild(h("h2", {}, "Make mod"));
  card.appendChild(body);
  card.appendChild(status);
  card.appendChild(actions);
  $("#modal").classList.remove("hidden");
  go.onclick = async () => {
    go.disabled = true;
    body.style.display = "none";
    status.innerHTML = "";
    const prog = h("div", { class: "progress" }, h("div"));
    const log = h("div", { class: "log", style: { maxHeight: "180px" } });
    status.appendChild(h("p", {}, h("span", { class: "spinner" }), " Making your mod. Fighters that changed since they were last made are built first, which takes a minute or two each."));
    status.appendChild(prog);
    status.appendChild(log);
    let job;
    try { job = await api("/api/export", { method: "POST", body: { ids: [...pick], name: nameIn.value.trim() } }); }
    catch (e) { status.innerHTML = ""; status.appendChild(h("div", { class: "msg err" }, e.message)); body.style.display = ""; go.disabled = false; return; }
    followJob(job.id, async (j) => {
      log.innerHTML = "";
      for (const l of (j.lines || []).slice(-40)) log.appendChild(logLine(l));
      log.scrollTop = log.scrollHeight;
      if (j.state === "running") return;
      status.innerHTML = "";
      const r = j.result || {};
      if (j.state === "done" && r.ok) {
        S.lastExport = r;
        status.appendChild(h("div", { class: "msg ok" }, h("b", {}, "Your mod is ready. "), r.characters.length + " fighter" + (r.characters.length > 1 ? "s" : "") + " in it."));
        for (const e of r.errors || []) status.appendChild(h("div", { class: "msg warn" }, "Left out: " + e));
        status.appendChild(h("div", { class: "row", style: { margin: "10px 0" } },
          h("button", { class: "primary", onclick: async () => { try { await api("/api/reveal-export", { method: "POST", body: { path: r.folder } }); } catch (e) { toast(e.message, "bad"); } } }, "Open the folder"),
          h("a", { class: "button-link", href: "/api/export-zip?path=" + encodeURIComponent(r.zip), download: "" }, "Download as a zip")));
        status.appendChild(h("b", {}, "To install it"));
        status.appendChild(installSteps());
        await loadLibrary();
        if (S.cur && S.tab === "build") renderTab();
      } else {
        status.appendChild(h("div", { class: "msg err" }, "The mod wasn't made: " + ((r.errors || []).join("; ") || "see Jobs for the details")));
        body.style.display = "";
        go.disabled = false;
      }
    });
  };
}
// The Make mod tab: the button, what to know first, and the advanced tools.
function tabBuild() {
  const c = S.cur, v = S.validation;
  const wrap = h("div", {});
  const states = S.db.slots.map((slot) => ({ slot, st: slotState(slot.id) }));
  const kept = states.filter((x) => x.st.kind === "no"), part = states.filter((x) => x.st.kind === "part"), fresh = states.filter((x) => x.st.kind === "new");
  wrap.appendChild(h("div", { class: "panel make-hero" },
    h("div", {},
      h("h3", { style: { margin: "0 0 4px" } }, "Make " + (c.name || "your fighter") + " into a mod"),
      h("p", { class: "muted", style: { margin: 0 } }, "One folder, laid out like your SD card. You can put other fighters from your list in the same mod.")),
    h("span", { class: "spacer" }),
    h("button", { class: "primary big", disabled: v.errors.length > 0, onclick: () => makeMod() }, "Make mod")));
  for (const e of v.errors) wrap.appendChild(h("div", { class: "msg err" }, e));
  const notes = h("div", { class: "panel" }, h("h3", {}, "Good to know before you make it"));
  if (!kept.length && !part.length && !fresh.length) notes.appendChild(h("div", { class: "msg ok" }, "Every move you picked comes over."));
  if (kept.length) notes.appendChild(h("div", { class: "msg warn" }, h("b", {}, kept.length + " move(s) keep " + fname(c.host) + "'s: "),
    kept.map((x) => x.slot.label + " (" + x.st.why + ")").join("; ")));
  if (part.length) notes.appendChild(h("div", { class: "msg warn" }, h("b", {}, part.length + " move(s) only partly come over: "),
    part.map((x) => x.slot.label).join(", "), h("div", { class: "faint" }, "Hover a move on the Moves tab for what's missing.")));
  if (fresh.length) notes.appendChild(h("div", { class: "msg info" }, h("b", {}, fresh.length + " move(s) use parts not yet tested on a console: "),
    fresh.map((x) => x.slot.label).join(", ")));
  wrap.appendChild(notes);
  wrap.appendChild(hostFilesPanel(c));
  wrap.appendChild(h("div", { class: "panel" }, h("h3", {}, "Projectile and effect files"),
    h("div", { class: "row", style: { flexWrap: "wrap", gap: "10px" } },
      h("span", { class: "muted" }, "Some moves' projectiles, and each fighter's own effects, need files from your copy of the game. " +
        "Effect files are on this computer for " + (S.fxDonors || new Set()).size + " fighters. Copying the rest needs Smash running on the console."),
      h("button", { class: "small", onclick: fetchArticles, title: "Smash must be running on the console, with the file-sharing plugin (libarc_network) installed, on the same network" }, "Get them from your game"))));
  wrap.appendChild(h("div", { class: "panel" }, h("h3", {}, "To install it"), installSteps(),
    h("p", { class: "faint", style: { fontSize: "12px", marginBottom: 0 } }, "Needed on the console once, as for any moveset mod: Atmosphere (custom firmware), Skyline, ARCropolis (with its own \"ultimate\" folder, from 4.1 on), NRO Hook, and Smashline 2. Made for Smash Ultimate 13.0.5.")));
  wrap.appendChild(h("details", { class: "panel advanced", open: S.ui.buildOpen || false, ontoggle: (e) => { S.ui.buildOpen = e.target.open; } },
    h("summary", {}, "Advanced: step by step, sending to a console over Wi-Fi, and the files"),
    buildAdvanced()));
  return wrap;
}

// ---- Build, step by step (Make mod, Advanced) ---------------------------------------------------
function buildAdvanced() {
  const c = S.cur, v = S.validation;
  const wrap = h("div", {});
  const rep = S.report;
  const meta = S.chars.find((x) => x.id === c.id) || {};
  const built = meta._built, genAt = meta._generated;
  // The server's word on whether the outputs can ship (deploy.staleness): the tree must be what
  // the spec says NOW, and the plugin must be built from that tree.
  const why = meta._stale || null;
  const changed = !!(why && /changed since it was generated/.test(why));
  const stale = !!(built && genAt && built < genAt - 1);
  const shippable = !why;
  const steps = h("div", { class: "steps" },
    stepCard("1", "Check", v.errors.length ? "failed" : "done", v.errors.length ? v.errors.length + " to fix" : (v.warnings.length + " note(s)"), null),
    stepCard("2", "Generate", changed ? "failed" : genAt ? "done" : "", changed ? "changed since it was generated " + ago(genAt) + ": generate again"
      : genAt ? "generated " + ago(genAt) : "mod tree, plugin source, roster row",
      h("button", { class: "primary", disabled: v.errors.length > 0, onclick: () => runJob("generate") }, "Generate")),
    stepCard("3", "Compile", stale ? "failed" : built ? "done" : "", stale ? "out of date: generated since it was built — build again"
      : built ? "built " + ago(built) : "cargo skyline build (scripts that do not compile are quarantined)",
      h("div", { class: "row" }, h("button", { class: stale ? "primary" : "", disabled: !genAt, onclick: () => runJob("build") }, "Build plugin"),
        rep && quarantinedIn(rep) ? h("button", { class: "small", title: "Give every quarantined script another try at the next build",
          onclick: async () => { try { const r = await api("/api/quarantine-clear/" + c.id, { method: "POST" }); toast(r.cleared + " script(s) will be tried again: generate, then build", "info", 4000); } catch (e) { toast(e.message, "bad"); } } },
          "Retry quarantined") : null)),
    stepCard("4", "Deploy", shippable ? "" : "", shippable ? "to the console over FTP; a dry run first" : why,
      h("div", { class: "row" }, h("button", { disabled: !shippable, onclick: () => runJob("deploy-dry") }, "Dry run"),
        h("button", { class: "primary", disabled: !shippable, onclick: () => confirmBox("Send " + c.name + " to the console?",
          "Uploads the mod folder, the plugin and the roster row. Anything already there under the same names is moved to /ultimate/disabled/, never deleted. Restart Smash afterwards.",
          "Deploy", () => runJob("deploy")) }, "Deploy"))));
  wrap.appendChild(steps);
  for (const e of v.errors) wrap.appendChild(h("div", { class: "msg err" }, e));
  for (const w of v.warnings) wrap.appendChild(h("div", { class: "msg warn" }, w));
  if (!v.errors.length && !v.warnings.length) wrap.appendChild(h("div", { class: "msg ok" }, "Nothing to fix. Generate when ready."));
  const job = S.activeJob[c.id];
  const log = h("div", { class: "log", id: "job-log" }, job ? job.lines.map(logLine) : h("span", { class: "faint" }, "No job yet for this character."));
  wrap.appendChild(h("div", { class: "panel", style: { marginTop: "14px" } },
    h("h3", {}, job ? `${job.kind} — ${job.state}${job.state === "running" ? "" : " in " + job.elapsed + "s"}` : "Log", job && job.state === "running" ? h("span", { class: "spinner", style: { marginLeft: "8px" } }) : null),
    job && job.state === "running" ? h("div", { class: "progress" }, h("div")) : null, log));
  setTimeout(() => { const l = $("#job-log"); if (l) l.scrollTop = l.scrollHeight; }, 0);
  if (rep && rep.ok) wrap.appendChild(reportPanel(rep));
  if (genAt && c.host === "pikachu") wrap.appendChild(parityPanel(c.id));
  if (genAt) wrap.appendChild(h("div", { class: "row", style: { margin: "4px 0 12px" } },
    h("button", { onclick: () => showOutput(c.id, "plugin/src/moves.rs") }, "View the generated moveset code"),
    h("button", { onclick: () => showOutput(c.id, "roster/" + c.name_id + ".row") }, "View the roster row"),
    h("button", { onclick: () => showOutput(c.id, "") }, "Browse every generated file"),
    h("button", { onclick: async () => { try { await api("/api/reveal/" + c.id, { method: "POST" }); } catch (e) { toast(e.message, "bad"); } } }, "Open the folder"),
    null));
  wrap.appendChild(h("div", { class: "panel" }, h("h3", {}, "Where it goes"),
    h("p", { class: "muted" }, "Output: ", h("span", { class: "mono" }, "work/builder/out/" + c.id + "/"), " — ",
      h("span", { class: "mono" }, "mod/"), " (the ARCropolis folder), ", h("span", { class: "mono" }, "plugin/"), " (the moveset crate), ",
      h("span", { class: "mono" }, "roster/" + c.name_id + ".row"), " (the row and its stats, read at boot by the roster owner: Rat of Doom's plugin)."),
    h("p", { class: "muted" }, "On the card: ", h("span", { class: "mono" }, "/ultimate/mods/" + (c.name || "").replace(/[^A-Za-z0-9 ._()&'-]+/g, "")), ", ",
      h("span", { class: "mono" }, "skyline/plugins/libcustom_" + c.name_id + ".nro"), ", ", h("span", { class: "mono" }, "/ultimate/rat-roster/" + c.name_id + ".row"), ".")));
  return wrap;
}
function hostFilesPanel(c) {
  // The game's own model files for the costumes this character wears: shipped as its own, so no skin
  // over the host on the card can break it (generate.body_files). Pulled once per host from Smash.
  const body = h("div", { class: "muted" }, h("span", { class: "spinner" }), " counting…");
  api("/api/vanilla/" + c.id).then((v) => {
    body.innerHTML = "";
    const ok = v.total && !v.missing;
    const articleMissing = (v.missing || 0) - (v.body_missing || 0);
    body.appendChild(h("div", { class: "row", style: { flexWrap: "wrap", gap: "10px" } },
      h("span", { class: "badge " + (ok ? "ok" : "warn") }, ok ? "its own copy" : "borrowed"),
      h("span", {}, ok ? `All of ${fname(c.host)}'s outfit files for these colours are on this computer, so the mod carries its own copy: a skin mod that changes ${fname(c.host)} can't change your fighter.`
        : (v.body_missing ? `${fname(c.host)}'s outfit files aren't on this computer yet, so the mod borrows them from the console's ${fname(c.host)}. It works, but a skin mod that changes ${fname(c.host)}'s outfits would change your fighter too. ` : "")
          + (articleMissing > 0 ? `The files for ${articleMissing === 1 ? "one projectile" : articleMissing + " projectile files"} aren't here yet either.` : "")),
      ok ? null : h("button", { class: "primary small", title: "Copies the files from your copy of the game. Smash must be running on the console, with the file-sharing plugin (libarc_network) installed, on the same network.",
        onclick: () => runJob("fetch") }, "Get them from your game")));
  }).catch((e) => { body.innerHTML = ""; body.appendChild(h("div", { class: "msg warn" }, e.message)); });
  return h("div", { class: "panel", style: { marginTop: "14px" } }, h("h3", {}, "Your fighter's outfits"), body);
}
function parityPanel(id) {
  const body = h("div", {}, h("button", { onclick: async () => {
    body.innerHTML = "";
    body.appendChild(h("span", { class: "muted" }, h("span", { class: "spinner" }), " comparing…"));
    const r = await api("/api/parity/" + id);
    body.innerHTML = "";
    if (!r.ok) { body.appendChild(h("div", { class: "msg warn" }, r.error)); return; }
    const cmp = r.rows.filter((x) => x.match !== null), bad = cmp.filter((x) => !x.match);
    body.appendChild(h("div", { class: "msg " + (bad.length ? "warn" : "ok") },
      `${cmp.length} game script(s) compared box by box with Rat of Doom's hand-built port: ${bad.length ? bad.length + " differ" : "all match"}.` +
      (r.rows.length - cmp.length ? ` ${r.rows.length - cmp.length} have no hand-built counterpart.` : "")));
    const t = h("table", { class: "data" });
    t.appendChild(h("thead", {}, h("tr", {}, ["Slot", "Source", "Script", "Result"].map((x) => h("th", {}, x)))));
    t.appendChild(h("tbody", {}, r.rows.map((x) => h("tr", {}, h("td", {}, (S.slotById[x.slot] || {}).label || x.slot), h("td", {}, fname(x.source)),
      h("td", { class: "mono" }, x.script), h("td", { style: { color: x.match ? "var(--good)" : x.match === false ? "var(--bad)" : "var(--faint)" } }, x.what)))));
    body.appendChild(h("div", { class: "table-wrap", style: { maxHeight: "320px" } }, t));
  } }, "Compare with Rat of Doom"),
    h("span", { class: "muted", style: { marginLeft: "8px" } }, "Every generated game script against the hand-built, hardware-measured port, box by box."));
  return h("div", { class: "panel" }, h("h3", {}, "Parity with Rat of Doom"), body);
}
async function showOutput(id, path) {
  S.ui.drawerMode = "files";
  $("#drawer-title").textContent = path ? path : "Generated files";
  const body = $("#drawer-body");
  body.innerHTML = "";
  body.appendChild(h("div", { class: "muted" }, h("span", { class: "spinner" }), " reading…"));
  $("#drawer").classList.remove("hidden");
  $("#scrim").classList.remove("hidden");
  try {
    if (!path) {
      const files = await api("/api/output/" + id);
      body.innerHTML = "";
      const total = files.reduce((a, f) => a + f.bytes, 0);
      body.appendChild(h("p", { class: "muted" }, files.length + " files, " + (total / 1024).toFixed(0) + " KiB. Click a text file to read it."));
      const t = h("table", { class: "data" });
      t.appendChild(h("thead", {}, h("tr", {}, h("th", {}, "File"), h("th", {}, "Size"))));
      const tb = h("tbody");
      const fill = (q) => {
        tb.innerHTML = "";
        for (const f of files.filter((x) => !q || x.path.toLowerCase().includes(q))) tb.appendChild(h("tr", { style: { cursor: "pointer" }, onclick: () => showOutput(id, f.path) },
          h("td", { class: "mono" }, f.path), h("td", { class: "num" }, f.bytes > 2048 ? (f.bytes / 1024).toFixed(1) + " KiB" : f.bytes + " B")));
      };
      fill("");
      body.appendChild(h("input", { type: "search", placeholder: "Filter files (e.g. scaffold, .rs, motion_list)", style: { width: "100%", marginBottom: "8px" },
        oninput: (e) => fill(e.target.value.toLowerCase()) }));
      t.appendChild(tb);
      body.appendChild(h("div", { class: "table-wrap", style: { maxHeight: "75vh" } }, t));
      return;
    }
    const f = await api("/api/output/" + id + "?path=" + encodeURIComponent(path));
    body.innerHTML = "";
    body.appendChild(h("div", { class: "row", style: { marginBottom: "8px" } }, h("button", { class: "small", onclick: () => showOutput(id, "") }, "← all files"),
      h("span", { class: "muted" }, (f.bytes / 1024).toFixed(1) + " KiB"), f.text ? h("button", { class: "small", onclick: () => { navigator.clipboard.writeText(f.text); toast("Copied", "good", 1200); } }, "Copy") : null));
    if (path.startsWith("scaffold/")) {
      // A scaffold is a folder read together: its README and one file per status, a click apart.
      const dir = path.split("/").slice(0, 2).join("/") + "/";
      const sibs = (await api("/api/output/" + id)).filter((x) => x.path.startsWith(dir));
      body.appendChild(h("div", { class: "row", style: { marginBottom: "8px", flexWrap: "wrap" } },
        sibs.map((x) => h("button", { class: "small" + (x.path === path ? " primary" : ""), onclick: () => showOutput(id, x.path) }, x.path.slice(dir.length)))));
    }
    body.appendChild(f.binary ? h("p", { class: "muted" }, "A binary file (" + f.bytes + " bytes): an animation or motion list, written by ssbh / motion_lib.") : h("pre", { class: "code", style: { maxHeight: "78vh", whiteSpace: path.endsWith(".md") ? "pre-wrap" : "pre" } }, f.text));
  } catch (e) { body.innerHTML = ""; body.appendChild(h("div", { class: "msg err" }, e.message)); }
}
function stepCard(n, t, state, sub, action) {
  return h("div", { class: "step " + (state || "") }, h("div", { class: "n" }, "Step " + n), h("div", { class: "t" }, t), h("div", { class: "muted", style: { fontSize: "12px", minHeight: "34px" } }, sub), action);
}
function ago(ts) {
  const d = Date.now() / 1000 - ts;
  return d < 90 ? "just now" : d < 3600 ? Math.round(d / 60) + " min ago" : d < 86400 ? Math.round(d / 3600) + " h ago" : new Date(ts * 1000).toLocaleDateString();
}
function logLine(l) {
  const cls = /error|REFUS|failed|FAIL/i.test(l) ? "err" : /^\s*(ok|done|verified|Finished)/i.test(l) ? "ok" : "";
  return h("div", { class: cls }, l);
}
function quarantinedIn(rep) {
  return Object.values(rep.slots || {}).some((r) => (r.warnings || []).some((w) => /did not compile last time/.test(w)));
}
function reportPanel(rep) {
  const t = h("table", { class: "data" });
  t.appendChild(h("thead", {}, h("tr", {}, ["Slot", "Result", "Source", "Motions", "Notes"].map((x) => h("th", {}, x)))));
  const tb = h("tbody");
  for (const slot of S.db.slots) {
    const r = rep.slots[slot.id];
    if (!r || r.status === "host") continue;
    const res = { ported: h("span", { class: "state ok" }, "✓"), "kept-host": h("span", { class: "state no" }, "✕ " + fname(S.cur.host) + "'s"), missing: h("span", { class: "state host" }, "missing") }[r.status] || r.status;
    tb.appendChild(h("tr", {}, h("td", {}, slot.label), h("td", {}, res), h("td", {}, fname(r.source)),
      h("td", { class: "mono", style: { fontSize: "12px" } }, (r.motions || []).join(", ")),
      h("td", { style: { fontSize: "12px" } }, r.reason ? h("div", {}, r.reason) : null, (r.warnings || []).map((w) => h("div", { class: "faint" }, "• " + w)),
        r.scaffold ? h("button", { class: "small", style: { marginTop: "4px" }, title: "One function per status line, the game's decompiled code inline",
          onclick: () => showOutput(S.cur.id, r.scaffold + "/README.md") }, "Open the transcription scaffold") : null)));
  }
  t.appendChild(tb);
  const cnt = rep.counts || {};
  // Warnings that belong to no slot (the effects transplant, the stats) and the run's own notes.
  const slotIds = new Set(S.db.slots.map((x) => x.id));
  const other = Object.entries(rep.slots || {}).filter(([k]) => !slotIds.has(k)).flatMap(([k, r]) => (r.warnings || []).map((w) => k + ": " + w));
  // The experimental parts in play, each with its own hardware test (mod-builder/ANY-MOVE.md).
  const f = rep.features || {}, parts = [];
  if ((f.native_moves || []).length) parts.push(f.native_moves.length + " special(s) run their source's own code (" + f.native_moves.map((x) => (S.slotById[x] || {}).label || x).join(", ") + ")");
  if ((f.overrides || []).length) parts.push("a source's own " + f.overrides.join(", ") + " status code");
  if (f.remapped) parts.push(f.remapped + " status(es) remapped to free numbers");
  if (f.context_shims) parts.push(f.context_shims + " instance-work id(s) kept apart in the source's context");
  if (f.resets) parts.push("a source's resets made on " + f.resets + " common status line(s)");
  if ((f.clones || []).length) parts.push("cloned: " + f.clones.join(", "));
  if ((f.donor_params || []).length) parts.push("donor param objects made for " + f.donor_params.map(fname).join(", "));
  return h("div", { class: "panel" }, h("h3", {}, "Last generation"),
    h("div", { class: "grid3", style: { marginBottom: "10px" } }, kv("Slots ported", cnt.ported), kv("Scripts", cnt.scripts), kv("Animations", cnt.animations), kv("Files", cnt.files), kv("Stats", cnt.stats), kv("Seconds", rep.seconds)),
    parts.length ? h("div", { class: "msg info" }, h("b", {}, "Experimental parts in this build: "), parts.join("; "), ".") : null,
    other.map((w) => h("div", { class: "msg warn" }, w)),
    h("div", { class: "table-wrap" }, t),
    (rep.notes || []).filter(Boolean).length ? h("details", { style: { marginTop: "8px" } }, h("summary", { class: "muted" }, "The run's notes (" + rep.notes.filter(Boolean).length + ")"),
      h("pre", { class: "code", style: { maxHeight: "240px" } }, rep.notes.filter(Boolean).join("\n"))) : null);
}
async function runJob(kind) {
  const c = S.cur;
  if (S.dirty && !(await saveNow())) { toast("The character did not save, so nothing was run", "bad"); return; }
  let job;
  try {
    if (kind === "generate") job = await api("/api/generate/" + c.id, { method: "POST" });
    else if (kind === "build") job = await api("/api/build/" + c.id, { method: "POST" });
    else if (kind === "fetch") job = await api("/api/fetch-vanilla/" + c.id, { method: "POST" });
    else job = await api("/api/deploy/" + c.id, { method: "POST", body: { go: kind === "deploy" } });
  } catch (e) { toast(e.message, "bad"); return; }
  S.activeJob[c.id] = job;
  S.ui.buildOpen = true;
  if (S.tab !== "build") setTab("build"); else renderTab();
  followJob(job.id, async (j) => {
    S.activeJob[c.id] = Object.assign(S.activeJob[c.id] || {}, j);
    if (j.state !== "running") {
      const ok = j.state === "done";
      toast(`${kind} ${ok ? "finished" : "failed"} for ${c.name}`, ok ? "good" : "bad", 4500);
      if (kind === "generate" && ok) { try { S.report = await api("/api/report/" + c.id); } catch { /* none */ } }
      if (kind === "build" && j.result && (j.result.quarantined || []).length) toast((j.result.quarantined.length) + " script(s) quarantined: the host's play for those", "warn", 6000);
      await loadLibrary();
    }
    if (S.cur && S.cur.id === c.id && S.tab === "build") renderTab();
  });
}
function followJob(id, onUpdate) {
  let since = 0, lines = [], misses = 0;
  const tick = async () => {
    let j;
    try { j = await api("/api/jobs/" + id + "?since=" + since); misses = 0; } catch (e) {
      // A server restart forgets its jobs: after a few misses the job is reported lost, not polled forever.
      if (++misses >= 5) {
        const lost = Object.assign({}, S.jobs[id] || { id, kind: "job", target: "" }, { state: "lost", lines: lines.concat(["(the server no longer knows this job: " + e.message + ")"]) });
        S.jobs[id] = lost;
        updateJobsCount();
        await onUpdate(lost);
        return;
      }
      setTimeout(tick, 1500);
      return;
    }
    lines = lines.concat(j.lines);
    since = j.next;
    S.jobs[id] = Object.assign({}, j, { lines });
    updateJobsCount();
    await onUpdate(Object.assign({}, j, { lines }));
    if (j.state === "running") setTimeout(tick, 700);
  };
  tick();
}
function updateJobsCount() {
  const running = Object.values(S.jobs).filter((j) => j.state === "running").length;
  $("#jobs-count").textContent = running;
  $("#jobs-count").classList.toggle("on", running > 0);
}
function showJobs() {
  S.ui.drawerMode = "jobs";
  $("#drawer-title").textContent = "Jobs";
  const body = $("#drawer-body");
  body.innerHTML = "";
  const list = Object.values(S.jobs).sort((a, b) => b.id.localeCompare(a.id));
  if (!list.length) body.appendChild(h("p", { class: "muted" }, "No jobs this session."));
  for (const j of list) body.appendChild(h("div", { class: "panel" }, h("h3", {}, `${j.kind} · ${j.target} · ${j.state} · ${j.elapsed}s`), h("div", { class: "log" }, j.lines.slice(-200).map(logLine))));
  $("#drawer").classList.remove("hidden");
  $("#scrim").classList.remove("hidden");
}

// ---- library actions ---------------------------------------------------------------------------
async function dupChar() {
  const spec = clone(S.cur);
  spec.id = uniqueId(spec.id.replace(/(-copy\d*)+$/, "") + "-copy");
  spec.name = (spec.name.replace(/( \(copy\))+$/, "") + " (copy)").slice(0, 40);
  spec.name_id = uniqueNameId(spec.name_id.replace(/(copy\d*)+$/, "") + "copy");
  spec.base = freeBase(spec.host, spec.id);
  try {
    await api("/api/characters/" + spec.id, { method: "PUT", body: spec });
    await loadLibrary();
    await openChar(spec.id);
    toast("Duplicated", "good");
  } catch (e) { toast("Duplicate failed: " + e.message, "bad"); }
}
function delChar() {
  const c = S.cur;
  confirmBox("Delete " + c.name + "?", "The spec moves to work/builder/characters/.trash and its generated output to work/builder/out/.trash: nothing is erased.", "Delete", async () => {
    try { await api("/api/characters/" + c.id, { method: "DELETE" }); } catch (e) { toast("Delete failed: " + e.message, "bad"); return; }
    S.cur = null; S.dirty = false;
    applyAccent(null);
    $("#editor").classList.add("hidden");
    $("#empty").classList.remove("hidden");
    await loadLibrary();
    toast(c.name + " moved to the trash", "info");
  }, "danger");
}
function exportChar() {
  const blob = new Blob([JSON.stringify(S.cur, null, 2)], { type: "application/json" });
  const a = h("a", { href: URL.createObjectURL(blob), download: (S.cur.name_id || S.cur.id) + ".json" });
  document.body.appendChild(a); a.click(); a.remove();
}
async function importChar(file) {
  try {
    const spec = JSON.parse(await file.text());
    if (!spec.host || !S.fighters[spec.host]) throw new Error("that file has no known host fighter");
    spec.id = uniqueId(slugify(spec.id || spec.name));
    spec.name_id = uniqueNameId(spec.name_id || spec.name);
    spec.base = freeBase(spec.host, spec.id);
    spec.moves = spec.moves || {}; spec.stats = spec.stats || {}; spec.colours = spec.colours || 8;
    await api("/api/characters/" + spec.id, { method: "PUT", body: spec });
    await loadLibrary();
    await openChar(spec.id);
    toast("Imported " + spec.name, "good");
  } catch (e) { toast("Import failed: " + e.message, "bad"); }
}
async function fromPreset() {
  const presets = await api("/api/presets");
  if (presets.length) newChar(presets[0]);
}
function palette() {
  const items = [];
  for (const c of S.chars) items.push({ label: c.name, hint: "your fighter · " + fname(c.host) + "'s body", run: () => openChar(c.id) });
  if (S.cur) {
    for (const slot of S.db.slots) items.push({ label: slot.label, hint: "browse every fighter's", run: () => { setTab("moves"); openBrowser(slot.id); } });
    for (const [t, l] of [["identity", "Look"], ["moves", "Moves"], ["stats", "Stats"], ["overview", "Overview"], ["build", "Make mod"]]) items.push({ label: "Go to " + l, hint: "tab", run: () => setTab(t) });
  }
  for (const f of S.db.fighters.filter((x) => playable(x.id))) items.push({ label: f.name, hint: "fighter · " + f.series, run: () => compendium(f.id) });
  if (S.cur) {
    for (const f of S.db.stats.fields.filter((x) => !x.name.startsWith("0x"))) items.push({ label: f.name, hint: "advanced stat" + (STAT_HELP[f.name] ? " · " + STAT_HELP[f.name] : ""), run: () => { S.ui.statSearch = f.name; setTab("stats"); openAdvancedStats(); } });
    for (const f of S.db.fighters.filter((x) => x.source === "ok")) items.push({ label: "Fill every slot from " + f.name, hint: "moves", run: () => fillFrom(f.id) });
    items.push({ label: "Make mod", hint: "a folder for your SD card", run: () => makeMod() });
  }
  items.push({ label: "New fighter", hint: "your fighters", run: () => newChar() }, { label: "Toggle theme", hint: "view", run: () => $("#btn-theme").click() });
  const input = h("input", { type: "search", placeholder: "Jump to a fighter, move, stat or action…", style: { width: "100%", fontSize: "15px", padding: "9px 12px" } });
  const list = h("div", { style: { maxHeight: "50vh", overflow: "auto", marginTop: "10px" } });
  let sel = 0, shown = [];
  const draw = () => {
    const q = input.value.toLowerCase().trim();
    shown = (q ? items.filter((i) => (i.label + " " + i.hint).toLowerCase().includes(q)) : items).slice(0, 60);
    sel = Math.min(sel, Math.max(0, shown.length - 1));
    list.innerHTML = "";
    shown.forEach((i, n) => list.appendChild(h("div", {
      class: "lib-item" + (n === sel ? " active" : ""), style: { animation: "none" }, onclick: () => { close(); i.run(); },
    }, h("div", { class: "meta" }, h("div", { class: "nm" }, i.label), h("div", { class: "sub" }, i.hint)))));
  };
  const card = $("#modal-card");
  card.innerHTML = "";
  card.appendChild(input);
  card.appendChild(list);
  const close = () => $("#modal").classList.add("hidden");
  input.oninput = () => { sel = 0; draw(); };
  input.onkeydown = (e) => {
    if (e.key === "ArrowDown") { sel = Math.min(shown.length - 1, sel + 1); draw(); e.preventDefault(); }
    else if (e.key === "ArrowUp") { sel = Math.max(0, sel - 1); draw(); e.preventDefault(); }
    else if (e.key === "Enter" && shown[sel]) { close(); shown[sel].run(); }
    else if (e.key === "Escape") close();
  };
  draw();
  $("#modal").classList.remove("hidden");
  setTimeout(() => input.focus(), 0);
}
// ---- the compendium: any fighter, no character needed -------------------------------------------
function compendium(fid) {
  fid = fid || S.ui.compendium || (S.cur && S.cur.host) || "mario";
  S.ui.compendium = fid;
  const f = S.fighters[fid];
  $("#drawer-title").textContent = "Fighters";
  const body = $("#drawer-body");
  body.innerHTML = "";
  const pick = h("select", { onchange: (e) => compendium(e.target.value) },
    S.db.fighters.slice().sort((a, b) => a.name.localeCompare(b.name)).map((x) => h("option", { value: x.id, selected: x.id === fid }, x.name)));
  const st = hostStats(fid);
  body.appendChild(h("div", { class: "row", style: { marginBottom: "12px" } }, avatar(fid, "l"),
    h("div", {}, h("div", { style: { fontSize: "20px", fontWeight: 800 } }, f.name), h("div", { class: "muted" }, `${f.series} · size ${fmt(f.scale, 2)}× · ${(f.costumes || []).length} outfits`)),
    h("span", { class: "spacer" }), pick,
    S.cur ? h("button", { class: "primary", onclick: () => { fillFrom(fid); closeDrawer(); setTab("moves"); }, title: "Every move of " + f.name + "'s that works on your fighter" }, "Use this whole moveset") : null,
    S.cur ? h("button", { onclick: () => { edit((x) => { for (const t of traits()) setTraitLike(t, fid, x); }); toast("Every stat like " + f.name + "'s", "good"); } }, "Use these stats") : null));
  if (f.host_note) body.appendChild(h("div", { class: "msg warn" }, f.host_note));
  body.appendChild(h("div", { class: "grid3", style: { marginBottom: "14px" } },
    KEY_STATS.map(([k, label]) => kv(label, fmt(st[k], 3)))));
  for (const group of S.db.slot_groups) {
    const slots = S.db.slots.filter((x) => x.group === group && moveOf(fid, x.id));
    if (!slots.length) continue;
    const grid = h("div", { class: "slot-grid" });
    for (const slot of slots) {
      const m = moveOf(fid, slot.id);
      const st = S.cur && fid !== S.cur.host ? moveVerdict(fid, slot.id) : null;
      grid.appendChild(h("div", { class: "slot-card " + (st ? st.kind : "ok"), onclick: () => { if (S.cur) { closeDrawer(); setTab("moves"); openBrowser(slot.id); S.ui.browser.pick = fid; drawBrowser(); } } },
        h("div", { class: "sl" }, h("span", {}, slot.label), st ? stateChip(st) : null),
        h("div", { class: "stats-line", style: { marginTop: "6px" } }, h("span", {}, "start ", h("b", {}, fmt(m.first_active))), h("span", {}, "faf ", h("b", {}, fmt(m.faf))), h("span", {}, "dmg ", h("b", {}, fmt(m.max_damage, 1)))),
        m.articles.length ? h("div", { class: "faint", style: { fontSize: "11px", marginTop: "4px" } }, "throws " + m.articles.map((a) => a.split("_ARTICLE_").pop().toLowerCase().replace(/_/g, " ")).join(", ")) : null));
    }
    body.appendChild(h("div", { class: "slot-group" }, h("h4", {}, group), grid));
  }
  $("#drawer").classList.remove("hidden");
  $("#scrim").classList.remove("hidden");
}
function help() {
  const keys = [["Ctrl+K", "jump to anything"], ["1–5", "switch tabs"], ["M", "make the mod"], ["/", "search your fighters"], ["Ctrl+S", "save now"],
    ["Ctrl+Z / Ctrl+Y", "undo / redo"], ["N", "new fighter"], ["F", "every fighter's moves and stats"], ["T", "light / dark"],
    ["Esc", "close a panel"], ["↑ ↓ Enter", "pick in the move list"], ["Double-click a move", "use it at once"]];
  const sec = (t, ...p) => h("div", { style: { margin: "10px 0" } }, h("b", {}, t), ...p.map((x) => h("p", { class: "muted", style: { margin: "4px 0" } }, x)));
  modal("How Fighter Builder works", h("div", { style: { maxHeight: "65vh", overflow: "auto" } },
    sec("Your fighter",
      "It uses another fighter's body and outfits, and gets its own portrait on the character select screen beside that fighter. The fighter it's based on stays exactly as it was."),
    sec("Moves",
      "Any fighter's move can go in any slot. Each one plays its own fighter's animation, hitboxes and timing, fitted to your fighter's size.",
      "Most specials run exactly as on their own fighter. A few can't come over yet: they grab, they rely on something only their fighter has (a meter, a form, a gimmick), or their projectile can't come along. Those slots keep the body's own special, and the Moves tab says why."),
    sec("Stats",
      "Each trait (weight, speed, jumps…) works like a fighter you pick. Advanced stats has every single value."),
    sec("Making the mod",
      "Make mod gives you one folder, laid out like your SD card. Drag its two folders onto the card's top level, say yes to merging, and start the game.",
      "Needed on the console once, as for any moveset mod: Atmosphere, Skyline, ARCropolis, NRO Hook, and Smashline 2."),
    sec("Keys"),
    h("table", { class: "data" }, h("tbody", {}, keys.map(([k, v]) => h("tr", {}, h("td", {}, h("kbd", {}, k)), h("td", {}, v)))))),
    [{ label: "Close" }]);
}

// ---- boot --------------------------------------------------------------------------------------
function theme(t) {
  document.documentElement.dataset.theme = t;
  try { localStorage.setItem("fb-theme", t); } catch { /* private mode */ }
}
function bind() {
  $("#btn-new").onclick = $("#btn-new2").onclick = () => newChar();
  $("#btn-preset").onclick = $("#btn-preset2").onclick = fromPreset;
  $("#btn-import").onclick = () => $("#file-import").click();
  $("#file-import").onchange = (e) => { if (e.target.files[0]) importChar(e.target.files[0]); e.target.value = ""; };
  $("#lib-search").oninput = renderLibrary;
  $("#lib-sort").onchange = renderLibrary;
  $("#btn-undo").onclick = undo;
  $("#btn-redo").onclick = redo;
  $("#btn-dup").onclick = dupChar;
  $("#btn-delete").onclick = delChar;
  $("#btn-export").onclick = exportChar;
  $("#btn-jobs").onclick = showJobs;
  $("#btn-make").onclick = () => makeMod();
  $("#btn-help").onclick = help;
  $("#btn-palette").onclick = palette;
  $("#btn-lib").onclick = () => document.querySelector(".sidebar").classList.toggle("open");
  // On a narrow window the library is an overlay: picking a character closes it.
  $("#library").addEventListener("click", () => document.querySelector(".sidebar").classList.remove("open"));
  $("#btn-fighters").onclick = () => compendium();
  $("#btn-theme").onclick = () => theme(document.documentElement.dataset.theme === "light" ? "dark" : "light");
  $("#drawer-close").onclick = closeDrawer;
  $("#scrim").onclick = closeDrawer;
  $("#modal").onclick = (e) => { if (e.target.id === "modal") $("#modal").classList.add("hidden"); };
  $("#char-name").oninput = (e) => edit((x) => { x.name = e.target.value; }, { quiet: true });
  for (const b of document.querySelectorAll("#tabs button")) b.onclick = () => setTab(b.dataset.tab);
  document.addEventListener("keydown", (e) => {
    const typing = /INPUT|TEXTAREA|SELECT/.test(document.activeElement.tagName);
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") { e.preventDefault(); palette(); return; }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "s") { e.preventDefault(); S.dirty = true; saveNow(); toast("Saved", "good", 1000); return; }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z" && !typing) { e.preventDefault(); undo(); return; }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "y" && !typing) { e.preventDefault(); redo(); return; }
    if (e.key === "Escape") { closeDrawer(); $("#modal").classList.add("hidden"); return; }
    if (!/INPUT|TEXTAREA|SELECT/.test(document.activeElement.tagName) && browserKey(e)) { e.preventDefault(); return; }
    if (typing || e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "/") { e.preventDefault(); $("#lib-search").focus(); }
    else if (S.cur && "12345".includes(e.key)) setTab(["identity", "moves", "stats", "overview", "build"][+e.key - 1]);
    else if (e.key === "n" || e.key === "N") newChar();
    else if (e.key === "j" || e.key === "J") showJobs();
    else if (e.key === "m" || e.key === "M") makeMod();
    else if (e.key === "f" || e.key === "F") compendium();
    else if (e.key === "t" || e.key === "T") $("#btn-theme").click();
    else if (e.key === "?") help();
  });
  window.addEventListener("beforeunload", () => { if (S.dirty) saveNow({ unloading: true }); });
}
(async function boot() {
  let t = "dark";
  try { t = localStorage.getItem("fb-theme") || (matchMedia("(prefers-color-scheme: light)").matches ? "light" : "dark"); } catch { /* default */ }
  theme(t);
  bind();
  try {
    await loadDb();
    try { S.rows = await api("/api/rows"); } catch { S.rows = []; }
    try { S.fxDonors = new Set(await api("/api/effect-donors")); } catch { S.fxDonors = new Set(); }
    try { S.trouble = await api("/api/trouble"); } catch { S.trouble = {}; }
    await loadLibrary();
    if (S.chars.length) await openChar(S.chars.slice().sort((a, b) => (b._saved || 0) - (a._saved || 0))[0].id);
  } catch (e) {
    $("#db-status").textContent = "could not load the Game Database: " + e.message;
    toast(e.message, "bad", 8000);
  }
})();
