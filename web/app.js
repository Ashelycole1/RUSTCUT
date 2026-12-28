/* RustCut editor. Every edit goes through the same tool layer the agent
   uses (POST /api/tools/<name>), so undo, the activity log and the critic see
   human and AI work identically. The agent drives this screen through
   ui_command events; the marker cursor shows where it is working.

   Sections: core, project model, edits, timeline, timeline pointer, monitor,
   inspector, library, project pages, actions (keys, palette, menus),
   layout, director, marker. */
"use strict";

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const app = $("#app");

function h(tag, attrs = {}, ...kids) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs || {})) {
    if (v == null || v === false) continue;
    if (k === "class") el.className = v;
    else if (k === "style") el.style.cssText = v;
    else if (k.startsWith("on")) el.addEventListener(k.slice(2), v);
    else el.setAttribute(k, v === true ? "" : v);
  }
  for (const k of kids.flat()) if (k != null && k !== false) el.append(k.nodeType ? k : String(k));
  return el;
}
const icon = (id) => { const s = document.createElementNS("http://www.w3.org/2000/svg", "svg"); const u = document.createElementNS("http://www.w3.org/2000/svg", "use"); u.setAttribute("href", "#i-" + id); s.append(u); return s; };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const clamp = (v, a, b) => Math.max(a, Math.min(b, v));
const words = (s) => String(s).replace(/_/g, " ");
const plural = (n, one) => `${n} ${one}${n === 1 ? "" : "s"}`;
const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
const phone = matchMedia("(max-width: 640px)");
const narrow = matchMedia("(max-width: 1180px)");

/** Run `fn` once per frame however often it is asked for. A hidden tab gets no
    animation frames, and an agent may still be driving it, so fall back. */
function perFrame(fn) {
  let queued = false;
  const go = () => { queued = false; fn(); };
  const ask = () => { if (queued) return; queued = true; document.hidden ? setTimeout(go, 0) : requestAnimationFrame(go); };
  ask.flush = () => { if (queued) go(); };
  return ask;
}

// ---------------------------------------------------------------- state
const saved = (() => { try { return JSON.parse(localStorage.getItem("rustcut.ui") || "{}"); } catch { return {}; } })();
// "lib" once held both the open tab and the library's width; each has its own name now.
if (typeof saved.lib === "number") saved.libw = saved.lib; else if (saved.lib) saved.tab ??= saved.lib;
delete saved.lib;
function remember(patch) { Object.assign(saved, patch); try { localStorage.setItem("rustcut.ui", JSON.stringify(saved)); } catch { /* private mode */ } }

const S = {
  open: false, loaded: false, p: null, dir: "", undo: null, redo: null, plan: null,
  tracks: [], clips: new Map(), assets: new Map(), shots: new Map(), end: 0,
  frame: "preview", lib: saved.tab || "assets", dock: "inspector", dockOpen: saved.dockOpen !== false, skim: !!saved.skim, t: 0, pps: saved.pps || 60, sel: new Set(), touched: new Set(),
  fps: 30, rate: [30, 1], hash: "", playing: false,
  tool: "select", snap: saved.snap !== false, ripple: saved.ripple !== false,
  loop: false, in: null, out: null,
  agentBusy: false, key: null, critic: null, exports: [], fx: null, tools: null,
};

// ---------------------------------------------------------------- api
async function api(path, body, method) {
  const r = await fetch(path, { method: method || (body !== undefined ? "POST" : "GET"), headers: { "content-type": "application/json" }, body: body !== undefined ? JSON.stringify(body) : undefined });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.error || r.statusText);
  return j;
}
// Edits in flight, so an agent's command can answer with the screen's state
// after the edit it caused instead of making the agent look again.
const flight = { n: 0, made: 0, events: 0, error: null };
/* Edits are written to disk in the background. The server says once when that
   fails, and then warns in every tool's answer until a save works. So while
   "Not saved" shows, ask again every two seconds and clear it when the warning
   is gone. */
const Save = {
  bad: null, timer: 0,
  read(text) {
    const m = String(text ?? "").match(/ ?WARNING: edits are only in memory, saving fails: ([\s\S]*)$/);
    if (!m) { Save.ok(); return text; }
    Save.fail(m[1]); return text.slice(0, m.index);
  },
  fail(why) {
    const first = !Save.bad, el = $("#savedNote"); Save.bad = why || "unknown reason";
    el.className = "saved bad"; el.textContent = "Not saved"; el.title = `Your edits are only in memory. Saving failed and is being tried again. ${Save.bad}`;
    if (first) toast(`Not saved. Your edits are only in memory while saving is tried again. ${Save.bad.split(": ").pop()}`, true);
    clearTimeout(Save.timer); Save.timer = setTimeout(Save.check, 2000);
  },
  ok() { if (!Save.bad) return; Save.bad = null; clearTimeout(Save.timer); Save.done(); toast("Saved again"); },
  done() { if (Save.bad) return; const d = new Date(), el = $("#savedNote"); el.className = "saved"; el.title = ""; el.textContent = `Saved ${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`; },
  /** Any tool's answer carries the warning; this one only reads. */
  async check() { try { const r = await api("/api/tools/project_history?actor=user", {}); Save.read(r.summary); } catch (e) { if (/WARNING: edits are only in memory/.test(e.message)) Save.read(e.message); else if (Save.bad) Save.timer = setTimeout(Save.check, 2000); } },
};
async function tool(name, args = {}) {
  flight.n++; flight.made++;
  try { const r = await api(`/api/tools/${name}?actor=user`, args); r.summary = Save.read(r.summary); return r; }
  catch (e) { e.message = Save.read(e.message); flight.error = e.message; throw e; }
  finally { flight.n--; }
}
/** In a batch "$0.id" means an earlier result. Text the person typed is never that, so its $ is doubled. */
const literal = (v) => (typeof v === "string" ? (v.startsWith("$") ? "$" + v : v) : Array.isArray(v) ? v.map(literal) : v && typeof v === "object" ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, literal(x)])) : v);
/** Several tools as one undo step. Older servers lack project_batch: run them in order. */
async function batch(label, calls) {
  if (calls.length === 1) return tool(calls[0].tool, calls[0].args);
  if (!S.tools) S.tools = new Set((await api("/api/tools")).tools.map((t) => t.name));
  if (S.tools.has("project_batch")) return tool("project_batch", { label, calls: calls.map((c) => ({ tool: c.tool, args: literal(c.args) })) });
  let r; for (const c of calls) r = await tool(c.tool, c.args);
  return r;
}

let toastTimer;
function toast(msg, err) {
  const t = $("#toast");
  t.textContent = msg; t.classList.toggle("err", !!err); t.classList.add("on");
  clearTimeout(toastTimer); toastTimer = setTimeout(() => t.classList.remove("on"), err ? 5200 : 2600);
}
async function run(name, args, okMsg) {
  try { const r = await tool(name, args); if (okMsg !== false) toast(okMsg || r.summary); return r; }
  catch (e) { toast(e.message, true); throw e; }
}
const quiet = (p) => p?.catch?.(() => { /* already shown as a toast */ });
async function busy(btn, fn) {
  btn.classList.add("busy"); btn.disabled = true;
  try { return await fn(); } catch { /* toasted */ } finally { btn.classList.remove("busy"); btn.disabled = false; }
}

// ---------------------------------------------------------------- time
// The project keeps exact fractions; so do edits made here. Numbers are for
// drawing only: every time sent back is a fraction built from these.
const gcd = (a, b) => { a = Math.abs(a); b = Math.abs(b); while (b) [a, b] = [b, a % b]; return a || 1; };
const Q = {
  of(v) {
    if (Array.isArray(v)) return v;
    if (typeof v === "number") return Q.make(Math.round(v * 1e6), 1e6);
    const s = String(v ?? "0"); if (!s.includes("/")) return Q.of(+s || 0);
    const [n, d] = s.split("/").map(Number); return Q.make(n, d);
  },
  make(n, d) { const g = gcd(n, d); return d < 0 ? [-n / g, -d / g] : [n / g, d / g]; },
  add: (a, b) => Q.make(a[0] * b[1] + b[0] * a[1], a[1] * b[1]),
  sub: (a, b) => Q.make(a[0] * b[1] - b[0] * a[1], a[1] * b[1]),
  mul: (a, b) => Q.make(a[0] * b[0], a[1] * b[1]),
  div: (a, b) => Q.make(a[0] * b[1], a[1] * b[0]),
  num: (a) => a[0] / a[1],
  str: (a) => (a[1] === 1 ? String(a[0]) : `${a[0]}/${a[1]}`),
  /** Nearest frame boundary to `sec`, exactly. */
  frame: (sec) => Q.make(Math.round(sec * S.fps + 1e-6) * S.rate[1], S.rate[0]),
};
const parseRat = (v) => Q.num(Q.of(v));
const onFrame = (sec) => Math.round(sec * S.fps + 1e-6) / S.fps;

function tc(sec) {
  const fps = Math.round(S.fps) || 30;
  const f = Math.max(0, Math.round(sec * S.fps));
  const ff = f % fps, s = Math.floor(f / fps);
  const p = (n) => String(n).padStart(2, "0");
  return `${p(Math.floor(s / 3600))}:${p(Math.floor(s / 60) % 60)}:${p(s % 60)}:${p(ff)}`;
}
/** "1:02:10" style input: the last field is frames when there are colons. */
function parseTc(text) {
  const s = text.trim(); if (/^\d+(\.\d+)?s?$/.test(s)) return parseFloat(s);
  const parts = s.split(/[:;]/).map(Number); if (parts.length < 2 || parts.some((n) => !Number.isFinite(n))) return null;
  const f = parts.pop(); return parts.reduce((a, b) => a * 60 + b, 0) + f / S.fps;
}
const secs = (s) => (s < 10 ? s.toFixed(1) : Math.round(s)) + "s";
const signed = (s) => (s < 0 ? "−" : "+") + Math.abs(s).toFixed(2) + "s";
const dur = () => S.end;

// ---------------------------------------------------------------- frames
// A frame is a place an agent or a person can go. Library frames fill the left
// panel, the inspector and the director share the right-hand dock, and preview
// and timeline are always on screen: going there only decides emphasis (and, on
// a phone, which one shows).
const LIBRARY = ["assets", "audio", "text", "effects", "transitions", "captions", "looks", "adjust"];
const PAGES = ["brief", "storyboard", "critic", "export", "settings"];
const DOCK = { motion: "inspector", agent: "director" };
const FRAMES = [...PAGES, ...LIBRARY, ...Object.keys(DOCK), "preview", "timeline"];
function setFrame(f) {
  if (f === "more") { $("#moreSheet").hidden = !$("#moreSheet").hidden; return; }
  if (!FRAMES.includes(f)) throw new Error(`no frame '${f}'. Frames: ${FRAMES.join(", ")}`);
  $("#moreSheet").hidden = true;
  const changed = S.frame !== f; S.frame = f;
  if (DOCK[f]) { S.dock = DOCK[f]; S.dockOpen = true; remember({ dockIs: S.dock }); } else if (f !== "preview" && f !== "timeline") { S.lib = f; if (LIBRARY.includes(f)) remember({ tab: f }); }
  const mode = !S.loaded ? "boot" : !S.open && f !== "settings" ? "welcome" : "edit";
  Object.assign(app.dataset, { frame: f, mode, lib: S.lib, dock: S.dock, view: DOCK[f] ? "dock" : f === "preview" || f === "timeline" ? "timeline" : "lib" });
  app.classList.toggle("no-dock", !S.dockOpen);
  const on = (x) => (DOCK[x] ? S.dockOpen && S.dock === DOCK[x] : x === "preview" || x === "timeline" ? S.frame === x : S.lib === x);
  for (const b of $$("[role=tab][data-frame]")) b.setAttribute("aria-selected", String(on(b.dataset.frame)));
  for (const b of $$(".tabbar [data-frame]")) b.setAttribute("aria-selected", String(b.dataset.frame === f));
  for (const p of $$("#work [data-panel]")) p.classList.toggle("on", p.dataset.panel === (mode === "welcome" ? "welcome" : S.lib));
  $("#directorBtn").setAttribute("aria-pressed", String(S.dockOpen && S.dock === "director")); $("#inspectorBtn").setAttribute("aria-pressed", String(S.dockOpen && S.dock === "inspector"));
  if (f !== "preview" && f !== "timeline") app.dataset.side = DOCK[f] ? "dock" : "lib";
  renderPanel();
  if (changed) {
    history.replaceState(null, "", "#" + f); $("#workBody").scrollTop = 0; layoutChanged();
    if (f === "agent") setTimeout(() => $("#prompt").focus({ preventScroll: true }), 30);
  }
}
/** Leave a page such as Settings for the library tab that was open before it. */
const pageOpen = () => PAGES.includes(S.lib) && app.dataset.mode === "edit";
function closePage() { const tab = LIBRARY.includes(saved.tab) ? saved.tab : "assets"; if (S.open && !phone.matches) setFrame(tab); else { S.lib = tab; setFrame("preview"); } }
for (const p of PAGES) {
  const el = $(`#work [data-panel="${p}"]`), head = el.querySelector(":scope > .panel-head") || (() => { const d = h("div", { class: "panel-head" }), t = el.querySelector(":scope > h2"); t.replaceWith(d); d.append(t); return d; })();
  head.append(h("button", { class: "icon-btn page-close", type: "button", "data-cm": `page.${p}.close`, "aria-label": `Close ${head.querySelector("h2").textContent}`, title: "Close (Esc)", onclick: closePage }, icon("close")));
}
function toggleDock(which) {
  const f = which === "director" ? "agent" : "motion";
  if (S.dockOpen && S.dock === which && !narrow.matches) { S.dockOpen = false; remember({ dockOpen: false }); setFrame(DOCK[S.frame] ? "preview" : S.frame); layoutChanged(); } else { remember({ dockOpen: true }); setFrame(narrow.matches && S.frame === f ? "preview" : f); }
}
/** Swap a panel's contents without losing the control someone is using. */
function fill(box, ...kids) {
  const a = document.activeElement, id = box.contains(a) && a.dataset.cm;
  const range = id && a.selectionStart != null && /^(text|search|)$/.test(a.type || "") ? [a.selectionStart, a.selectionEnd] : null;
  box.replaceChildren(...kids.flat().filter(Boolean));
  if (!id) return;
  const el = box.querySelector(`[data-cm="${CSS.escape(id)}"]`); if (!el) return;
  el.focus({ preventScroll: true }); if (range) try { el.setSelectionRange(...range); } catch { /* not a text field */ }
}

// ================================================================= project model
let loading = null, stale = false;
/** Reload the project. Calls made while one is loading share one more reload. */
function refresh() {
  if (loading) { stale = true; return loading; }
  loading = (async () => {
    try { do { stale = false; await load(); } while (stale); } finally { loading = null; }
  })();
  return loading;
}
async function load() {
  let r;
  try { r = await api("/api/project"); } catch { if (!S.loaded) return; r = { open: false }; }
  S.loaded = true;
  const first = !S.open || S.p?.id !== r.project?.id;
  S.preparing = new Set(r.preparing || []); S.open = !!r.open; Chat.depth = Number.isInteger(r.undo_depth) ? r.undo_depth : null;
  if (S.open) {
    S.undo = r.undo_label; S.redo = r.redo_label; S.dir = r.dir;
    digest(r.project);
    if (first) openedProject();
    S.t = clamp(S.t, 0, dur());
  } else { digest(null); }
  render();
}

/** Turn the raw project into what the screen draws from. Each view clip keeps
    its raw clip, which is what edits are made from. */
function digest(p) {
  S.p = p; S.plan = p?.plan || null;
  S.assets = new Map(Object.entries(p?.assets || {}));
  if (p) { S.rate = Q.of(p.settings.fps); S.fps = Q.num(S.rate) || 30; }
  index((p?.tracks || []).map((t) => ({ ...t, clips: t.clips.map((c) => view(c, t)) })));
}
function index(tracks) {
  S.tracks = tracks;
  S.clips = new Map(); S.shots = new Map(); let end = 0;
  for (const t of tracks) { for (const c of t.clips) { S.clips.set(c.id, c); c.track = t; } end = Math.max(end, t.clips.at(-1)?.end || 0); }
  mainTrack()?.clips.forEach((c, i) => S.shots.set(c.id, i + 1));
  for (const c of S.p?.captions || []) if (c.words.length) end = Math.max(end, parseRat(c.words.at(-1).end));
  S.end = end;
  for (const id of S.sel) if (!S.clips.has(id)) S.sel.delete(id);
}
function view(raw, track) {
  const start = parseRat(raw.start), duration = parseRat(raw.duration), src = raw.source;
  const a = src.type === "media" ? S.assets.get(src.asset_id) : null;
  return {
    id: raw.id, raw, track, start, duration, end: start + duration, type: src.type, asset: a,
    in: src.type === "media" ? parseRat(src.source_in) : 0, speed: raw.speed ?? 1,
    name: raw.label || a?.name || src.text || src.color || "clip",
  };
}
const mainTrack = () => S.tracks.find((t) => t.kind === "video");
const findClip = (id) => { const c = S.clips.get(id); return c ? { clip: c, track: c.track } : null; };
const clipName = (c) => c.name || "clip";
const selected = () => [...S.sel].map((id) => S.clips.get(id)).filter(Boolean).sort((a, b) => a.start - b.start);
const isPicture = (k) => k === "video" || k === "overlay";
const hasSound = (c) => c.type === "media" && c.asset?.has_audio;
/** Longest the source allows this clip to be, or Infinity for stills and text. */
const sourceLen = (c) => (c.asset && c.asset.kind !== "image" && c.asset.duration ? parseRat(c.asset.duration) : Infinity);
const clipsAt = (t) => S.tracks.flatMap((tr) => tr.clips.filter((c) => t >= c.start - 1e-6 && t < c.end - 1e-6));

function openedProject() {
  S.sel.clear(); S.touched.clear(); S.t = 0;
  const r = saved.ranges?.[S.p.id]; S.in = r?.[0] ?? null; S.out = r?.[1] ?? null;
  Frames.clear();
  if (saved.zoomed !== S.p.id) requestAnimationFrame(() => { if (dur()) zoomFit(); });
}

const ASPECTS = { "9:16": [1080, 1920], "1:1": [1080, 1080], "4:5": [1080, 1350], "16:9": [1920, 1080], "2.39:1": [1920, 804] };
function render() {
  const p = S.p, set = p?.settings;
  $("#projectName").textContent = p ? p.name : "No project";
  $("#projectMeta").textContent = p ? `${set.width}×${set.height} · ${Math.round(S.fps * 100) / 100} fps · ${secs(dur())}` : "";
  $("#undoBtn").disabled = !S.undo; $("#undoBtn").title = S.undo ? `Undo ${S.undo} (Ctrl+Z)` : "Nothing to undo";
  $("#tlUndo").disabled = !S.undo; $("#tlRedo").disabled = $("#redoBtn").disabled = !S.redo; $("#redoBtn").title = S.redo ? `Redo ${S.redo} (Ctrl+Shift+Z)` : "Nothing to redo";
  document.title = p ? `${p.name} · RustCut` : "RustCut";
  if (p) {
    document.documentElement.style.setProperty("--aspect", `${set.width} / ${set.height}`);
    $("#frameBox").classList.toggle("wide", set.width > set.height);
  }
  const ar = p ? (Object.entries(ASPECTS).find(([, [w, hh]]) => w * set.height === hh * set.width) || [""])[0] : ""; $("#aspectSel").value = ar; $("#aspectSel").disabled = !p;
  $("#durationTc").textContent = "/ " + tc(dur());
  setFrame(S.frame);
  drawTimeline(); showPreparing();
  fitFrame(); Frames.refresh(); Ahead.soon();
}

// ================================================================= edits
/* One primitive does every timeline edit that no single tool covers: say what
   the tracks should look like, and it works out the operations, applies them as
   one undo step, and shows the result before the server answers. `layout` maps
   a track id to its full list of raw clips. */
const newId = (p) => `${p}_${crypto.getRandomValues(new Uint32Array(1))[0].toString(16).padStart(8, "0")}`;
async function commit(label, layout, { via, addTracks = [], select } = {}) {
  const gone = [], put = [], upd = [];
  for (const t of addTracks) put.push({ op: "add_track", track: t, index: S.tracks.length });
  for (const [tid, want] of layout) {
    const have = new Map((S.tracks.find((t) => t.id === tid)?.clips || []).map((c) => [c.id, c.raw]));
    for (const c of want) {
      fitTransition(c);
      const old = have.get(c.id); have.delete(c.id);
      if (!old) put.push({ op: "insert_clip", track_id: tid, clip: c });
      else if (old.start !== c.start || old.duration !== c.duration) { gone.push({ op: "remove_clip", clip_id: c.id }); put.push({ op: "insert_clip", track_id: tid, clip: c }); }
      else if (JSON.stringify(old) !== JSON.stringify(c)) upd.push({ op: "update_clip", clip: c });
    }
    for (const id of have.keys()) gone.push({ op: "remove_clip", clip_id: id });
  }
  const ops = [...gone, ...put, ...upd];
  if (!ops.length) { drawTimeline(); return null; }
  // Show it now; the reload that follows confirms or corrects it.
  const tracks = [...S.tracks, ...addTracks.map((t) => ({ ...t }))];
  index(tracks.map((t) => { const w = layout.get(t.id); const nt = { ...t }; nt.clips = w ? w.map((c) => view(c, nt)).sort((a, b) => a.start - b.start) : t.clips; return nt; }));
  if (select) S.sel = new Set(select);
  drawTimeline(); renderSelection();
  try { return await (via ? tool(via[0], via[1]) : tool("project_apply_ops", { label, ops })); }
  catch (e) { toast(e.message, true); await refresh(); return null; }
}
function fitTransition(c) {
  if (c.transition_in && parseRat(c.transition_in.duration) > parseRat(c.duration)) c.transition_in = { ...c.transition_in, duration: c.duration };
}
const raws = (t) => t.clips.map((c) => c.raw);
const at = (c, start) => ({ ...c, start: Q.str(start) });
const qStart = (c) => Q.of(c.start), qDur = (c) => Q.of(c.duration), qEnd = (c) => Q.add(qStart(c), qDur(c));
const qSpeed = (c) => Q.make(Math.round((c.speed ?? 1) * 1000), 1000);

/** The part of raw clip `c` between timeline times a and b (fractions). */
function piece(c, a, b, id = c.id) {
  const off = Q.sub(a, qStart(c)), len = Q.sub(b, a), o = Q.num(off), l = Q.num(len), n = { ...c, id, start: Q.str(a), duration: Q.str(len) };
  if (c.source.type === "media") n.source = { ...c.source, source_in: Q.str(Q.add(Q.of(c.source.source_in), Q.mul(off, qSpeed(c)))) };
  if (o > 1e-9) { n.transition_in = null; n.fade_in = "0"; }
  if (Q.num(Q.sub(qEnd(c), b)) > 1e-9) n.fade_out = "0";
  n.keyframes = (c.keyframes || []).filter((k) => parseRat(k.time) >= o - 1e-9 && parseRat(k.time) <= o + l + 1e-9).map((k) => ({ ...k, time: Q.str(Q.sub(Q.of(k.time), off)) }));
  return n;
}
/** Clear [a, b) in a list of raw clips, trimming or splitting what it covers. */
function carve(list, a, b) {
  const A = Q.num(a), B = Q.num(b);
  return list.flatMap((c) => {
    const s = parseRat(c.start), e = Q.num(qEnd(c));
    if (e <= A + 1e-9 || s >= B - 1e-9) return [c];
    const out = [];
    if (s < A - 1e-9) out.push(piece(c, qStart(c), a));
    if (e > B + 1e-9) out.push(piece(c, b, qEnd(c), out.length ? newId("clip") : c.id));
    return out;
  });
}
const shift = (list, from, by) => list.map((c) => (parseRat(c.start) >= from - 1e-9 ? at(c, Q.add(qStart(c), by)) : c));
const overlaps = (list, incoming) => incoming.some((n) => list.some((c) => parseRat(c.start) < Q.num(qEnd(n)) - 1e-9 && Q.num(qEnd(c)) > parseRat(n.start) + 1e-9));

/** Drop `incoming` raw clips on `list`. Insert makes room at the cut nearest the
    drop; overwrite trims what lies underneath. */
function place(list, incoming, insert, split) {
  if (!overlaps(list, incoming)) return [...list, ...incoming];
  const from = qStart(incoming[0]);
  if (!insert) return incoming.reduce((l, n) => carve(l, qStart(n), qEnd(n)), list).concat(incoming);
  const span = Q.sub(incoming.map(qEnd).reduce((a, b) => (Q.num(a) > Q.num(b) ? a : b)), from);
  let cut = from, rest = list;
  const inside = list.find((c) => parseRat(c.start) < Q.num(from) - 1e-9 && Q.num(qEnd(c)) > Q.num(from) + 1e-9);
  if (inside && split) rest = carve(list, from, from); // an empty range: just the cut
  else if (inside) cut = Q.num(from) < parseRat(inside.start) + parseRat(inside.duration) / 2 ? qStart(inside) : qEnd(inside);
  const move = Q.sub(cut, from);
  return [...shift(rest, Q.num(cut), span), ...incoming.map((c) => at(c, Q.add(qStart(c), move)))];
}
/** A track of this kind with room for the clips, or a new one. */
function roomFor(kind, incoming, prefer) {
  const cands = S.tracks.filter((t) => t.kind === kind && !t.locked);
  const t = (prefer && !prefer.locked && !overlaps(raws(prefer), incoming) && prefer) || cands.find((c) => !overlaps(raws(c), incoming));
  if (t) return { id: t.id, list: raws(t), added: [] };
  const n = cands.length + 1, nt = { id: newId("trk"), name: `${kind[0].toUpperCase()}${kind.slice(1)} ${n}`, kind, clips: [], role: kind === "audio" ? "sfx" : null };
  return { id: nt.id, list: [], added: [nt] };
}

function editable(clips) {
  const locked = clips.find((c) => c.track.locked);
  if (locked) toast(`${locked.track.name} is locked. Unlock it to edit its clips.`, true);
  return !locked;
}
async function removeClips(clips, ripple = S.ripple) {
  if (!clips.length || !editable(clips)) return;
  const ids = new Set(clips.map((c) => c.id)), layout = new Map();
  for (const t of new Set(clips.map((c) => c.track))) {
    let by = [0, 1]; const keep = [];
    for (const c of raws(t)) {
      if (ids.has(c.id)) { if (ripple) by = Q.add(by, qDur(c)); } else keep.push(by[0] ? at(c, Q.sub(qStart(c), by)) : c);
    }
    layout.set(t.id, keep);
  }
  const n = clips.length, r = await commit(n === 1 ? "delete clip" : `delete ${n} clips`, layout, { select: [], via: n === 1 ? ["timeline_delete", { clip_ids: [...ids], ripple }] : null });
  if (r) toast(`Deleted ${n === 1 ? "clip" : plural(n, "clip")}${ripple ? "" : ", gap kept"}`);
}
const deleteSelection = () => removeClips(selected());

async function splitAt(t, clips) {
  const q = Q.frame(t), T = Q.num(q);
  const hit = clips.filter((c) => T > c.start + 1e-6 && T < c.end - 1e-6);
  if (!hit.length) return toast("Put the playhead inside a clip to split it.", true);
  if (!editable(hit)) return;
  const layout = new Map();
  for (const c of hit) { const l = layout.get(c.track.id) || raws(c.track); layout.set(c.track.id, l.flatMap((r) => (r.id === c.id ? [piece(r, qStart(r), q), piece(r, q, qEnd(r), newId("clip"))] : [r]))); }
  const r = await commit(hit.length === 1 ? "split clip" : `split ${hit.length} clips`, layout, { via: hit.length === 1 ? ["timeline_split", { clip_id: hit[0].id, at: Q.str(q) }] : null });
  if (r) toast(hit.length === 1 ? "Split" : `Split ${hit.length} clips`);
}
function splitAtPlayhead() {
  const under = clipsAt(S.t);
  const sel = selected();
  return splitAt(S.t, sel.length ? sel : under.filter((c) => c.track.kind === "video"));
}

let clipboard = null;
function copySelection() {
  const sel = selected(); if (!sel.length) return toast("Select a clip to copy it.", true);
  clipboard = sel.map((c) => ({ raw: c.raw, track: c.track.id, kind: c.track.kind })); toast(`Copied ${plural(sel.length, "clip")}`);
}
async function cutSelection() { const s = selected(); if (!s.length) return toast("Select a clip to cut it.", true); copySelection(); await removeClips(s); }
/** Put copies of clips down, keeping their spacing, with the first at `t`. */
async function putCopies(items, t, label) {
  const ok = items.filter((i) => i.raw.source.type !== "media" || S.assets.has(i.raw.source.asset_id));
  if (!ok.length) return toast("Those clips use media this project doesn't have.", true);
  const first = ok.map((i) => qStart(i.raw)).reduce((a, b) => (Q.num(a) < Q.num(b) ? a : b)), by = Q.sub(Q.frame(t), first);
  const groups = new Map(); for (const i of ok) { const k = S.tracks.some((x) => x.id === i.track) ? i.track : i.kind; (groups.get(k) || groups.set(k, []).get(k)).push(i); }
  const layout = new Map(), addTracks = [], ids = [];
  for (const [k, list] of groups) {
    const kind = list[0].kind, home = S.tracks.find((x) => x.id === k) || S.tracks.find((x) => x.kind === kind);
    const copies = list.map((i) => ({ ...at(i.raw, Q.add(qStart(i.raw), by)), id: newId("clip") })); ids.push(...copies.map((c) => c.id));
    if (home && home === mainTrack() && !home.locked) layout.set(home.id, place(raws(home), copies, S.ripple, true));
    else { const r = roomFor(kind, copies, home); addTracks.push(...r.added); layout.set(r.id, [...r.list, ...copies]); }
  }
  const r = await commit(label, layout, { addTracks, select: ids }); if (r) toast(`${label[0].toUpperCase()}${label.slice(1)}`);
}
const paste = () => (clipboard ? putCopies(clipboard, S.t, `paste ${plural(clipboard.length, "clip")}`) : toast("Nothing copied yet. Select a clip and press Ctrl+C.", true));
function duplicate() {
  const s = selected(); if (!s.length) return toast("Select a clip to duplicate it.", true);
  return putCopies(s.map((c) => ({ raw: c.raw, track: c.track.id, kind: c.track.kind })), Math.max(...s.map((c) => c.end)), `duplicate ${plural(s.length, "clip")}`);
}
/** Move the selection by whole frames. */
function nudge(frames) {
  const s = selected(); if (!s.length || !editable(s)) return;
  const by = Math.max(frames / S.fps, -Math.min(...s.map((c) => c.start)));
  const layout = moveLayout(s, by, null); if (layout.blocked) return toast("There is a clip in the way.", true);
  return commit("nudge", layout.map);
}
/** Where a move lands: `by` seconds along, and onto `dest` for clips that can go there. */
function moveLayout(clips, by, dest, { insert = false, at: point } = {}) {
  // An insert goes to the cut nearest the pointer, not where the clip's edge is.
  const cutNear = (list, t) => { const c = t != null && list.find((x) => parseRat(x.start) <= t && Q.num(qEnd(x)) > t); return c ? (t < parseRat(c.start) + parseRat(c.duration) / 2 ? qStart(c) : qEnd(c)) : null; };
  const pack = (list, start) => { let o = [0, 1]; return list.map((c) => { const n = at(c, Q.add(start, o)); o = Q.add(o, qDur(c)); return n; }); };
  const ids = new Set(clips.map((c) => c.id)), q = Q.frame(Math.abs(by)), d = by < 0 ? [-q[0], q[1]] : q;
  const map = new Map(), list = (t) => map.get(t.id) || raws(t).filter((c) => !ids.has(c.id));
  let blocked = false;
  for (const t of new Set(clips.map((c) => c.track))) {
    const mine = clips.filter((c) => c.track === t), to = dest || t;
    const inc = mine.map((c) => at(c.raw, Q.add(qStart(c.raw), d))); let base = list(to);
    if (overlaps(base, inc)) {
      blocked = true;
      if (insert && to === mainTrack()) {
        if (to === t) { // close the hole it leaves, then open one where it lands
          const lead = parseRat(inc[0].start); let shiftLead = [0, 1];
          for (const c of [...mine].reverse()) { base = shift(base, c.end, [-qDur(c.raw)[0], qDur(c.raw)[1]]); if (c.end <= lead + 1e-9) shiftLead = Q.add(shiftLead, qDur(c.raw)); }
          let near = point; if (point != null) for (const c of mine) if (c.end <= point + 1e-9) near -= c.duration; else if (c.start < point) near = Math.min(near, near - (point - c.start));
          map.set(to.id, place(base, pack(inc, cutNear(base, near) || Q.sub(qStart(inc[0]), shiftLead)), true)); continue;
        }
        const cut = cutNear(base, point); map.set(to.id, place(base, cut ? pack(inc, cut) : inc, true)); if (to !== t) map.set(t.id, list(t)); continue;
      }
    }
    if (to !== t) map.set(t.id, list(t));
    map.set(to.id, place(base, inc, false));
  }
  return { map, blocked };
}

/** Patch fields on clips: one clip through timeline_update_clip, several as one undo step. */
function deepMerge(a, b) {
  if (a && b && typeof a === "object" && typeof b === "object" && !Array.isArray(b) && !Array.isArray(a)) { const o = { ...a }; for (const k in b) o[k] = deepMerge(a[k], b[k]); return o; }
  return b;
}
async function patchClips(clips, patch, msg) {
  if (!clips.length || !editable(clips)) return;
  try {
    if (clips.length === 1) await tool("timeline_update_clip", { clip_id: clips[0].id, patch });
    else await tool("project_apply_ops", { label: msg || "update clips", ops: clips.map((c) => ({ op: "update_clip", clip: deepMerge(c.raw, patch) })) });
    if (msg) toast(msg);
  } catch (e) { toast(e.message, true); await refresh(); }
}
const addMarker = async (t = S.t, label = "") => { const n = (S.p?.markers.length || 0) + 1; await quiet(run("timeline_add_marker", { time: Q.str(Q.frame(t)), label: label || `Marker ${n}` })); };
const markerOps = (label, ops) => quiet(run("project_apply_ops", { label, ops }, label[0].toUpperCase() + label.slice(1)));
function closeGaps(track) {
  const t = track || selected()[0]?.track || mainTrack(); if (!t) return;
  return quiet(run("timeline_close_gaps", { track_id: t.id }, `Closed gaps on ${t.name}`));
}
function closeGapAt(t, time) {
  const next = t.clips.find((c) => c.start > time), prev = [...t.clips].reverse().find((c) => c.end <= time + 1e-6);
  if (!next) return; const by = Q.sub(qStart(next.raw), prev ? qEnd(prev.raw) : [0, 1]);
  return commit("close gap", new Map([[t.id, shift(raws(t), next.start, [-by[0], by[1]])]]));
}
const setTrack = (t, patch, msg) => quiet(run("timeline_set_track", { track_id: t.id, ...patch }, msg || false));

// In and out points and looping belong to this screen, not to the project.
function setRange(a, b) {
  if (a != null && b != null && b <= a) { if (a === S.in) a = null; else b = null; }
  S.in = a; S.out = b;
  if (S.p) remember({ ranges: { ...saved.ranges, [S.p.id]: [a, b] } });
  drawTimeline();
}
const range = () => [S.in ?? 0, S.out ?? dur()];
async function extractRange() {
  if (S.in == null && S.out == null) return toast("Set an in and an out point first (I and O).", true);
  const [a, b] = range(); setRange(null, null);
  await quiet(run("timeline_remove_ranges", { ranges: [{ start: Q.str(Q.frame(a)), end: Q.str(Q.frame(b)) }] }, `Removed ${secs(b - a)} from every track`)); seek(a);
}

/** Trim the clips under the playhead so they start (or end) there. */
function trimToPlayhead(edge) {
  const sel = selected().filter((c) => S.t > c.start + 1e-6 && S.t < c.end - 1e-6), c = sel[0] || clipsAt(S.t).find((x) => x.track.kind === "video");
  if (!c || S.t <= c.start + 1e-6) return toast("Put the playhead inside a clip to trim it.", true);
  if (!editable([c])) return; const start = c.start, r = trimTo(c, edge, S.t); if (edge === "start" && S.ripple) seek(start); return r;
}

// ================================================================= timeline
/* Only what is near the viewport exists in the DOM. Lanes and clips are keyed
   by id and patched in place; everything moves by transform. Drawing happens at
   most once a frame through drawTimeline(). */
const LANE_H = { video: 82, overlay: 52, text: 32, audio: 50, captions: 26 }, NAME_H = 16;
const MIN_PPS = 0.05, MAX_PPS = 800, OVER = 500;
const rank = (k) => ({ captions: 0, text: 1, overlay: 2, video: 3, audio: 4 }[k] ?? 5);
const compatible = (a, b) => a === b || (isPicture(a) && isPicture(b));
const T = {
  scroll: $("#tlScroll"), canvas: $("#tlCanvas"), main: $("#tlMain"), lanesEl: $("#lanes"), headsEl: $("#tlHeads"), ruler: $("#ruler"),
  lanes: new Map(), nodes: new Map(), ticks: [], order: [], headW: 68, w: 800, x0: 0, x1: 0, drag: null, phrases: [], movedAt: -1e9, at: 0,
};

/** Sizes are read once per layout change, never while drawing. */
function measure2() { T.headW = T.headsEl.offsetWidth || 0; T.w0 = T.scroll.clientWidth; T.w = Math.max(50, T.w0 - T.headW); }
const drawTimeline = perFrame(() => drawNow());
/** Pass `to` to draw for a new scroll offset: clips are laid out once, there. */
function drawNow(to) {
  if (!T.w0) measure2();
  const empty = $("#tlEmpty"), none = S.open && !S.tracks.some((t) => t.clips.length);
  if (empty.hidden === none) { empty.hidden = !none; if (none) empty.replaceChildren(h("p", {}, "Nothing on the timeline yet."), h("button", { class: "btn", type: "button", "data-cm": "timeline.empty_assets", onclick: () => setFrame("assets") }, icon("assets"), "Open the media bin")); }
  T.total = Math.max(dur() + 4, T.w / S.pps);
  T.main.style.width = Math.ceil(T.total * S.pps) + "px";
  syncLanes();
  if (to != null) to = clamp(to, 0, Math.max(0, Math.ceil(T.total * S.pps) - T.w));
  drawWindow(true, to);
  drawRange(); placePlayhead(); updateSel(); syncZoom();
  if (to != null) { T.at = to; T.scroll.scrollLeft = to; }
}
/** The visible slice of time changed: add and drop nodes. Cheap when nothing did. */
function drawWindow(force, to) {
  if (!force) T.movedAt = performance.now();
  const x = T.at = to ?? T.scroll.scrollLeft;
  if (!force && x > T.x0 + 120 && x + T.w < T.x1 - 120) return;
  T.x0 = Math.max(0, x - OVER); T.x1 = x + T.w + OVER;
  drawRuler(); drawClips();
}

function syncLanes() {
  const rows = [...S.tracks].sort((a, b) => rank(a.kind) - rank(b.kind));
  const caps = (S.p?.captions || []).filter((c) => c.words.length);
  T.order = [...caps.map((c) => ({ id: c.id, name: c.name, kind: "captions", hidden: c.hidden, caps: c, clips: [] })), ...rows];
  const seen = new Set();
  T.order.forEach((t, i) => {
    seen.add(t.id);
    let L = T.lanes.get(t.id);
    if (!L) {
      L = { lane: h("div", { class: "lane", "data-track": t.id, "data-kind": t.kind, "data-cm": `lane.${t.id}` }), head: h("div", { class: "tl-head", "data-track": t.id, "data-kind": t.kind, "data-cm": `track.${t.id}` }), sig: "" };
      T.lanes.set(t.id, L);
    }
    L.track = t;
    const sig = [t.name, t.kind, t.muted, t.locked, t.hidden].join("|");
    if (sig !== L.sig) { L.sig = sig; const lh = `${LANE_H[t.kind] || 50}px`; L.lane.style.setProperty("--lane-h", lh); L.head.style.setProperty("--lane-h", lh); headKids(L.head, t); L.lane.classList.toggle("locked", !!t.locked); L.lane.classList.toggle("off", !!(t.hidden || t.muted)); }
    if (T.lanesEl.children[i] !== L.lane) T.lanesEl.insertBefore(L.lane, T.lanesEl.children[i] || null);
    if (T.headsEl.children[i] !== L.head) T.headsEl.insertBefore(L.head, T.headsEl.children[i] || null);
  });
  for (const [id, L] of T.lanes) if (!seen.has(id)) { L.lane.remove(); L.head.remove(); T.lanes.delete(id); }
}
function headKids(el, t) {
  const b = (k, on, ic, label, fn) => h("button", { class: "icon-btn" + (on ? " off" : ""), type: "button", "aria-label": label, title: label, "aria-pressed": String(!!on), "data-cm": `track.${t.id}.${k}`, onclick: fn }, icon(ic));
  const kids = [h("b", { class: "sr" }, t.name)]; el.title = t.name;
  if (t.kind === "captions") kids.push(b("hide", t.hidden, t.hidden ? "hidden" : "eye", t.hidden ? "Show captions" : "Hide captions", () => quiet(run("text_style_captions", { captions_id: t.id, hidden: !t.hidden }, false))));
  else {
    const live = () => S.tracks.find((x) => x.id === t.id) || t;
    kids.push(b("lock", t.locked, t.locked ? "lock" : "unlock", `${t.locked ? "Unlock" : "Lock"} ${t.name}`, () => setTrack(live(), { locked: !live().locked })));
    if (t.kind === "audio" || t.kind === "video") kids.push(b("mute", t.muted, t.muted ? "mute" : "speaker", `${t.muted ? "Unmute" : "Mute"} ${t.name}`, () => setTrack(live(), { muted: !live().muted })));
    if (t.kind !== "audio") kids.push(b("hide", t.hidden, t.hidden ? "hidden" : "eye", `${t.hidden ? "Show" : "Hide"} ${t.name}`, () => setTrack(live(), { hidden: !live().hidden })));
  }
  el.replaceChildren(...kids);
}

const STEPS = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600];
function drawRuler() {
  const f = S.fps, px = 84;
  const frames = [1, 2, 5, 10, 15].find((n) => (n / f) * S.pps >= px && n / f < 0.9);
  const major = frames ? frames / f : STEPS.find((s) => s * S.pps >= px) || 7200;
  const parts = frames ? Math.min(frames, 5) : major >= 10 || major === 5 ? 5 : major === 2 ? 4 : 5;
  const minor = major / parts;
  const a = Math.floor(T.x0 / S.pps / minor), b = Math.ceil(Math.min(T.x1 / S.pps, T.total) / minor);
  let n = 0;
  for (let i = a; i <= b; i++, n++) {
    let el = T.ticks[n];
    if (!el) { el = h("div", { class: "tick" }, h("span")); T.ticks.push(el); T.ruler.append(el); }
    const big = i % parts === 0, label = big ? (frames ? tc(i * minor).slice(6) : tc(i * minor).slice(major >= 3600 || dur() >= 3600 ? 0 : 3, 8)) : "";
    if (el._x !== (el._x = i * minor * S.pps)) el.style.transform = `translateX(${el._x}px)`;
    if (el._big !== big) { el._big = big; el.className = big ? "tick" : "tick minor"; }
    if (el._l !== label) { el._l = label; el.firstChild.textContent = label; }
    if (el._off) { el._off = false; el.style.display = ""; }
  }
  for (; n < T.ticks.length; n++) if (!T.ticks[n]._off) { T.ticks[n]._off = true; T.ticks[n].style.display = "none"; }
  // markers
  const want = (S.p?.markers || []).map((m) => ({ ...m, t: parseRat(m.time) })).filter((m) => m.t * S.pps > T.x0 && m.t * S.pps < T.x1);
  const have = new Map($$(".marker", T.ruler).map((e) => [e.dataset.id, e]));
  for (const m of want) {
    let el = have.get(m.id); have.delete(m.id);
    if (!el) { el = h("button", { class: "marker", type: "button", tabindex: "-1", "data-id": m.id, "data-cm": `marker.${m.id}` }, h("span", {})); el.addEventListener("click", () => seek(+el.dataset.t)); T.ruler.append(el); }
    el.dataset.t = m.t; el.title = el.ariaLabel = `${m.label || "Marker"} at ${tc(m.t)}`; el.firstChild.textContent = m.label;
    el.style.transform = `translateX(${m.t * S.pps}px)`;
  }
  for (const e of have.values()) e.remove();
}

/** First index in time-ordered clips whose end is past `t`. */
function firstAfter(clips, t) { let lo = 0, hi = clips.length; while (lo < hi) { const m = (lo + hi) >> 1; if (clips[m].end > t) hi = m; else lo = m + 1; } return lo; }
function drawClips() {
  const a = T.x0 / S.pps, b = T.x1 / S.pps, keep = new Set(), D = T.drag;
  for (const L of T.lanes.values()) {
    const t = L.track;
    if (t.kind === "captions") { drawPhrases(L, a, b, keep); continue; }
    for (let i = firstAfter(t.clips, a); i < t.clips.length && t.clips[i].start < b; i++) { keep.add(t.clips[i].id); putClip(t.clips[i], L.lane, D); }
  }
  if (D?.at) for (const id of D.at.keys()) if (!keep.has(id)) { const c = S.clips.get(id); if (c) { keep.add(id); putClip(c, T.lanes.get(c.track.id).lane, D); } }
  for (const [id, n] of T.nodes) if (!keep.has(id)) {
    if (n.el.contains(document.activeElement)) T.scroll.focus({ preventScroll: true });
    n.el.remove(); T.nodes.delete(id);
  }
  paintSoon();
}
function putClip(c, lane, D) {
  let n = T.nodes.get(c.id);
  if (!n) { n = { el: h("div", { class: "clip", "data-clip": c.id, "data-cm": `clip.${c.id}`, role: "button", tabindex: "-1" }), sig: "", x: null, w: null, dy: 0, painted: "" }; T.nodes.set(c.id, n); }
  if (n.el.parentNode !== lane) lane.append(n.el);
  const o = D?.at?.get(c.id), start = o?.start ?? c.start, end = o?.end ?? c.end, dy = o?.dy || 0;
  const x = start * S.pps, w = Math.max(2, (end - start) * S.pps - 1);
  const lod = w < 10 ? 0 : w < 46 ? 1 : 2, shot = S.shots.get(c.id) || 0;
  if (n.x !== x || n.dy !== dy) { n.x = x; n.dy = dy; n.el.style.transform = `translate3d(${x}px,${dy}px,0)`; }
  if (n.w !== w) { n.w = w; n.el.style.width = w + "px"; }
  if (n.clip !== c || n.shot !== shot || n.lod !== lod) {
    c.sig ??= JSON.stringify(c.raw);
    const sig = `${c.sig}|${shot}|${lod}|${c.track.id}|${c.asset?.name}`;
    n.clip = c; n.shot = shot; n.lod = lod;
    if (sig !== n.sig) { n.sig = sig; clipKids(n, c, shot, lod); n.painted = ""; }
  }
  if (n.lod === 2 && n.tw !== S.pps) { n.tw = S.pps; timeKids(n, c); }
  const sel = S.sel.has(c.id), tch = S.touched.has(c.id);
  if (n.sel !== sel) { n.sel = sel; n.el.classList.toggle("selected", sel); n.el.setAttribute("aria-pressed", String(sel)); n.el.tabIndex = sel ? 0 : -1; }
  if (n.tch !== tch) { n.tch = tch; n.el.classList.toggle("touched", tch); }
  return n;
}
/** Everything inside a clip that depends on the clip, not on zoom. */
function clipKids(n, c, shot, lod) {
  const el = n.el, kind = isPicture(c.track.kind) ? (c.type === "color" ? "color" : c.track.kind) : c.track.kind;
  el.dataset.kind = kind; el.dataset.track = c.track.id;
  el.setAttribute("aria-label", `${shot ? `Shot ${shot}, ` : ""}${clipName(c)}, ${secs(c.duration)} at ${tc(c.start)}`);
  el.classList.toggle("bare", lod === 0); n.canvas = null; n.tw = null;
  if (!lod) return el.replaceChildren();
  const kids = [], fx = c.raw.effects || [];
  if (c.type === "media") kids.push(n.canvas = h("canvas", { class: "clip-media", "aria-hidden": "true" }));
  if (c.type === "color") el.style.setProperty("--swatch", c.raw.source.color); else el.style.removeProperty("--swatch");
  if (lod === 2) {
    if (c.raw.transition_in) kids.push(n.xf = h("div", { class: "xfade", title: `${words(c.raw.transition_in.kind)}, ${secs(parseRat(c.raw.transition_in.duration))}` })); else n.xf = null;
    kids.push(n.fi = h("div", { class: "fade l" }), n.fo = h("div", { class: "fade r" }));
    const badges = [c.speed !== 1 && `${c.speed}×`, c.raw.reverse && "rev", c.raw.mute && "muted", fx.length && `fx ${fx.length}`].filter(Boolean);
    kids.push(h("div", { class: "clip-label" }, shot ? h("span", { class: "n" }, shot) : c.type === "text" ? h("span", { class: "n" }, "T") : null, h("span", { class: "nm" }, clipName(c)), h("span", { class: "len" }, secs(c.duration)), badges.length ? h("span", { class: "bd" }, badges.join(" · ")) : null));
    n.keys = [...new Set((c.raw.keyframes || []).map((k) => parseRat(k.time)))].map((t) => { const d = h("i", { class: "kf" }); d._t = t; return d; }); kids.push(...n.keys);
    kids.push(h("div", { class: "edge l", "data-edge": "start" }), h("div", { class: "edge r", "data-edge": "end" }));
    kids.push(n.hi = h("div", { class: "fh", "data-fade": "fade_in", title: "Drag to fade in" }), n.ho = h("div", { class: "fh", "data-fade": "fade_out", title: "Drag to fade out" }));
  } else kids.push(shot ? h("div", { class: "clip-label" }, h("span", { class: "n" }, shot)) : "", h("div", { class: "edge l", "data-edge": "start" }), h("div", { class: "edge r", "data-edge": "end" }));
  el.replaceChildren(...kids.filter(Boolean));
}
/** A caption word as shown: *stars* only mark it as the key word. */
const said = (w) => w.text.replace(/^\*(.+)\*([.,!?]*)$/, "$1$2");
/** Parts inside a clip placed by time: fades, transition, keyframes. */
function timeKids(n, c, fi = parseRat(c.raw.fade_in || 0), fo = parseRat(c.raw.fade_out || 0)) {
  if (n.xf) n.xf.style.width = parseRat(c.raw.transition_in.duration) * S.pps + "px";
  n.fi.style.width = fi * S.pps + "px"; n.fo.style.width = fo * S.pps + "px";
  n.hi.style.transform = `translateX(${fi * S.pps}px)`; n.ho.style.transform = `translateX(${-fo * S.pps}px)`;
  for (const k of n.keys) k.style.transform = `translateX(${k._t * S.pps}px)`;
}

// Caption phrases: the words in readable groups, on their own lane.
function phrasesOf(cap) {
  if (cap._ph) return cap._ph;
  const out = [], max = (cap.style?.max_chars || 22) * (cap.style?.max_lines || 2); let cur = null;
  for (const w of cap.words) {
    const s = parseRat(w.start), e = parseRat(w.end);
    if (cur && s - cur.end < 0.6 && cur.text.length + said(w).length < max) { cur.end = e; cur.text += " " + said(w); } else out.push(cur = { start: s, end: e, text: said(w) });
  }
  return (cap._ph = out);
}
function drawPhrases(L, a, b, keep) {
  phrasesOf(L.track.caps).forEach((p, i) => {
    if (p.end < a || p.start > b) return;
    const id = `${L.track.id}:${i}`; keep.add(id);
    let n = T.nodes.get(id);
    if (!n) { n = { el: h("div", { class: "phrase", role: "button", tabindex: "-1", "data-cm": `captions.phrase.${i}` }) }; n.el.addEventListener("click", () => seek(+n.el.dataset.t + 0.01)); n.el.addEventListener("dblclick", () => setFrame("captions")); T.nodes.set(id, n); L.lane.append(n.el); }
    n.el.dataset.t = p.start; if (n.text !== p.text) { n.text = n.el.textContent = n.el.title = p.text; }
    n.el.style.transform = `translate3d(${p.start * S.pps}px,0,0)`; n.el.style.width = Math.max(2, (p.end - p.start) * S.pps - 1) + "px";
  });
}

// ---------------------------------------------------------------- pictures and sound inside clips
/* Strips, waveforms and stills load two at a time so they never hold up an
   edit or a frame. A server without those routes answers 404 once and the
   timeline falls back to a still per clip. */
const Media = {
  strips: new Map(), waves: new Map(), stills: new Map(), queue: [], active: 0, has: { strip: null, waveform: null },
  load(key, job) { Media.queue.push({ key, job }); Media.pump(); },
  pump() {
    // Decoding pictures competes with a gesture: wait until it settles.
    const quietFor = performance.now() - T.movedAt; if (quietFor < 200) { clearTimeout(Media.later); Media.later = setTimeout(Media.pump, 210 - quietFor); return; }
    while (Media.active < 2 && Media.queue.length) {
      const { job } = Media.queue.pop(); Media.active++;
      job().catch(() => {}).finally(() => { Media.active--; Media.pump(); paintSoon(); });
    }
  },
  async image(url) { const r = await fetch(url); if (!r.ok) throw Object.assign(new Error("no image"), { status: r.status }); return createImageBitmap(await r.blob()); },
  /** Has the server got this route? The first request finds out; the others wait for it. */
  async route(kind, url) {
    const r = await fetch(url);
    if (r.status === 404) { const j = await r.json().catch(() => ({})); if (/^no route/.test(j.error || "")) Media.has[kind] = false; throw new Error("none"); }
    Media.has[kind] = true; if (!r.ok) throw new Error("failed"); return r.json();
  },
  get(map, kind, id, make) {
    let e = map.get(id);
    if (!e) {
      if (kind && (Media.has[kind] === false || (Media.has[kind] === null && [...map.values()].some((x) => x.state === "loading")))) return null;
      map.set(id, e = { state: "loading", n: map.size + 1 });
      Media.load(id, async () => { try { Object.assign(e, await make(), { state: "ok" }); } catch { e.state = "none"; } });
    }
    return e.state === "ok" ? e : null;
  },
  strip(a) { return a.kind !== "video" ? null : Media.get(Media.strips, "strip", a.id, async () => { const q = `/api/strip?asset=${encodeURIComponent(a.id)}`; const meta = await Media.route("strip", q + "&meta=1"); return { ...meta, img: await Media.image(q) }; }); },
  wave(a) { return !a.has_audio ? null : Media.get(Media.waves, "waveform", a.id, async () => Media.route("waveform", `/api/waveform?asset=${encodeURIComponent(a.id)}`)); },
  still(a, t = 0) {
    if (a.kind === "audio") return null;
    const own = a.analysis?.thumbnail, key = a.kind === "video" ? `${a.id}@${Math.round(t * 2) / 2}` : a.id;
    const url = a.kind === "video" ? `/api/thumb?asset=${encodeURIComponent(a.id)}&t=${Math.round(t * 2) / 2}` : own && `/files/${own}`;
    return (url && Media.get(Media.stills, null, key, async () => ({ img: await Media.image(url) }))) || (own ? Media.get(Media.stills, null, "own:" + a.id, async () => ({ img: await Media.image(`/files/${own}`) })) : null);
  },
};
let paintTimer;
function paintSoon() { clearTimeout(paintTimer); paintTimer = setTimeout(paint, T.drag || performance.now() - T.movedAt < 60 ? 140 : 40); }
function paint() {
  const t0 = performance.now();
  for (const n of T.nodes.values()) {
    if (!n.canvas || !n.clip) continue;
    // Never more than a few ms at a time: the rest continues next tick.
    if (performance.now() - t0 > 6) { paintTimer = setTimeout(paint, 8); return; }
    paintClip(n);
  }
}
function paintClip(n) {
  const c = n.clip, a = c.asset; if (!a || n.w < 10) return;
  const H = (LANE_H[c.track.kind] || 50) - 6 - NAME_H, from = Math.max(0, T.x0 - n.x), to = Math.min(n.w, T.x1 - n.x), W = Math.ceil(to - from);
  if (W < 2) return;
  const pic = isPicture(c.track.kind), strip = pic && Media.strip(a), wave = hasSound(c) && !c.raw.mute && Media.wave(a);
  const still = pic && !strip ? Media.still(a, c.in) : null;
  const key = [from | 0, W, S.pps, strip ? "s" : still ? still.n : "", wave ? "w" : "", c.in].join("|");
  if (n.painted === key) return; n.painted = key;
  const dpr = Math.min(devicePixelRatio || 1, 1.5), cv = n.canvas, g = cv.getContext("2d");
  cv.width = Math.min(8000, W * dpr); cv.height = H * dpr;
  // Percentages, so a clip mid-zoom stretches its picture until it is redrawn.
  cv.style.left = (from / n.w) * 100 + "%"; cv.style.width = (W / n.w) * 100 + "%";
  g.setTransform(cv.width / W, 0, 0, dpr, 0, 0);
  const waveH = pic ? (wave ? Math.round(H * 0.32) : 0) : H, picH = H - (pic ? waveH : H);
  const src = (px) => { const d = (px / S.pps) * c.speed; return c.raw.reverse ? c.in + c.duration * c.speed - d : c.in + d; };
  if (pic && strip) {
    const tw = (strip.tile_w * picH) / strip.tile_h;
    for (let i = Math.floor(from / tw); i * tw < to; i++) { const k = clamp(Math.round(src((i + 0.5) * tw) / strip.every - 0.5), 0, strip.count - 1); g.drawImage(strip.img, k * strip.tile_w, 0, strip.tile_w, strip.tile_h, i * tw - from, 0, tw - 1, picH); }
  } else if (pic && still) {
    const tw = (still.img.width * picH) / still.img.height;
    for (let i = Math.floor(from / tw); i * tw < to; i++) { g.globalAlpha = i ? 0.42 : 1; g.drawImage(still.img, i * tw - from, 0, tw - 1, picH); }
    g.globalAlpha = 1;
  }
  if (wave) {
    if (pic) { g.fillStyle = "#123038"; g.fillRect(0, picH, W, waveH); }
    g.fillStyle = pic ? "#7fb6bf" : "#8fd0b4";
    const amp = Math.pow(10, clamp(c.raw.gain_db || 0, -60, 12) / 20), mid = picH + waveH / 2, r = wave.rate;
    for (let x = 0; x < W; x += 2) {
      let i = Math.floor(src(from + x) * r), j = Math.floor(src(from + x + 2) * r); if (j < i) [i, j] = [j, i];
      let v = 0; for (; i <= j; i++) v = Math.max(v, wave.peaks[i] || 0);
      v = Math.min(1, v * amp); const hh = Math.max(1, v * (waveH - (pic ? 3 : 8)));
      pic ? g.fillRect(x, picH + waveH - hh, 1.4, hh) : g.fillRect(x, mid - hh / 2, 1.4, hh);
    }
  }
}

// ---------------------------------------------------------------- playhead, zoom, scroll
let phX = null;
function placePlayhead(follow) {
  const x = S.t * S.pps;
  if (x !== phX) { phX = x; $("#playhead").style.transform = `translate3d(${x}px,0,0)`; }
  if (follow && !T.drag) { const sl = T.scroll.scrollLeft; if (x > sl + T.w - 40 || x < sl) { T.scroll.scrollLeft = Math.max(0, x - 80); } }
}
/** Scroll so time `t` is on screen. */
function reveal(t, t2 = t) { const x = t * S.pps, x2 = t2 * S.pps, sl = T.scroll.scrollLeft; if (x < sl + 20 || x2 > sl + T.w - 20) { T.scroll.scrollLeft = Math.max(0, Math.min(x - 60, (x + x2) / 2 - T.w / 2 > x - 60 ? x - 60 : (x + x2) / 2 - T.w / 2)); drawWindow(); } }
const toSlider = (pps) => Math.round((Math.log(pps / MIN_PPS) / Math.log(MAX_PPS / MIN_PPS)) * 1000);
const fromSlider = (v) => MIN_PPS * Math.pow(MAX_PPS / MIN_PPS, v / 1000);
function syncZoom() { const z = $("#zoom"), v = toSlider(S.pps); if (+z.value !== v && document.activeElement !== z) z.value = v; z.setAttribute("aria-valuetext", `${S.pps < 10 ? S.pps.toFixed(1) : Math.round(S.pps)} pixels per second`); }
let zoomWant = null;
const zoomStep = perFrame(() => {
  if (!zoomWant) return; const { pps, t, x } = zoomWant; zoomWant = null; T.movedAt = performance.now();
  S.pps = pps; remember({ pps, zoomed: S.p?.id });
  drawNow(t * pps - x);
});
/** Zoom keeping the time under `x` (or the playhead, or the middle) still. */
function zoomTo(pps, x) {
  pps = clamp(pps, MIN_PPS, MAX_PPS);
  const sl = T.at;
  if (x == null) { x = S.t * S.pps - sl; if (x < 0 || x > T.w) x = T.w / 2; }
  zoomWant = { pps, t: (sl + x) / S.pps, x }; zoomStep();
}
function zoomFit(a = 0, b = dur()) {
  if (!(b > a)) return;
  drawNow(); S.pps = clamp((T.w - 24) / (b - a), MIN_PPS, MAX_PPS); remember({ pps: S.pps, zoomed: S.p?.id });
  drawNow(a * S.pps - 12);
}
$("#zoom").addEventListener("input", (e) => zoomTo(fromSlider(+e.target.value)));
T.scroll.addEventListener("scroll", perFrame(() => drawWindow()), { passive: true });
T.scroll.addEventListener("wheel", (e) => {
  if (e.ctrlKey || e.metaKey || e.altKey) { e.preventDefault(); zoomTo((zoomWant?.pps || S.pps) * Math.exp(-clamp(e.deltaY, -120, 120) * 0.0022), e.clientX - T.scroll.getBoundingClientRect().left - T.headW); }
  else if (e.shiftKey && !e.deltaX) { e.preventDefault(); T.scroll.scrollLeft += e.deltaY; }
}, { passive: false });

// ---------------------------------------------------------------- selection
function select(id, additive) {
  if (!additive) S.sel.clear();
  if (id) { if (additive && S.sel.has(id)) S.sel.delete(id); else S.sel.add(id); S.touched.delete(id); }
  selectionChanged();
}
function selectMany(ids) { S.sel = new Set(ids); selectionChanged(); }
function selectionChanged() {
  for (const [id, n] of T.nodes) if (n.clip) {
    const on = S.sel.has(id), tch = S.touched.has(id);
    if (n.sel !== on) { n.sel = on; n.el.classList.toggle("selected", on); n.el.setAttribute("aria-pressed", String(on)); n.el.tabIndex = on ? 0 : -1; }
    if (n.tch !== tch) { n.tch = tch; n.el.classList.toggle("touched", tch); }
  }
  updateSel(); renderSelection();
}
const selectionDraw = perFrame(() => { renderInspector(); if (["storyboard", "adjust", "effects", "looks", "transitions", "text"].includes(S.lib)) renderPanel(true); drawHandles(); });
const renderSelection = selectionDraw;
function updateSel() {
  const s = selected(), n = s.length;
  const text = !n ? "" : n === 1 ? `${clipName(s[0])} · ${tc(s[0].duration).slice(3)}` : `${n} clips · ${secs(s.reduce((a, c) => a + c.duration, 0))}`;
  if ($("#tlSel").textContent !== text) $("#tlSel").textContent = text;
  $("#deleteBtn").disabled = $("#dupBtn").disabled = !n; selectionUi();
}
/** Move the selection along its track, for the keyboard. */
function selectNext(dir) {
  const cur = selected().at(dir > 0 ? -1 : 0), t = cur?.track || mainTrack(); if (!t?.clips.length) return;
  const i = cur ? t.clips.indexOf(cur) + dir : dir > 0 ? Math.min(firstAfter(t.clips, S.t), t.clips.length - 1) : Math.max(0, firstAfter(t.clips, S.t) - 1);
  const c = t.clips[clamp(i, 0, t.clips.length - 1)]; focusClip(c);
}
function focusClip(c) { select(c.id); reveal(c.start, c.end); seekInto(c); T.nodes.get(c.id)?.el.focus({ preventScroll: true }); }
function seekInto(c) { if (S.t < c.start - 1e-6 || S.t >= c.end - 1e-6) seek(c.start); }

function drawRange() {
  const on = S.in != null || S.out != null, el = $("#rangeBar"); el.hidden = !on;
  if (on) { const [a, b] = range(); el.style.transform = `translateX(${a * S.pps}px)`; el.style.width = Math.max(1, (b - a) * S.pps) + "px"; el.title = `In ${tc(a)}, out ${tc(b)}, ${secs(b - a)}`; }
}

// Skimming: with it on, the player shows the moment under the pointer and goes
// back to the playhead when the pointer leaves.
const skimStep = perFrame(() => { if (S.skimAt == null) return Frames.seek(false); Frames.want = onFrame(Math.min(S.skimAt, Math.max(0, dur() - 1 / S.fps))); Frames.closest(); Frames.pump(false); $("#timecode").value = tc(S.skimAt); handles.hidden = true; });
T.scroll.addEventListener("pointermove", (e) => { if (!S.skim || S.playing || dragging || e.pointerType === "touch" || dur() <= 0) return; const t = timeAt(e.clientX); if (t > dur()) return; S.skimAt = t; $("#bladeLine").hidden = false; $("#bladeLine").style.transform = `translate(${t * S.pps}px, 0)`; $("#bladeLine").style.height = "100%"; skimStep(); });
T.scroll.addEventListener("pointerleave", () => { if (S.skimAt == null) return; S.skimAt = null; $("#bladeLine").hidden = true; skimStep(); });

// ================================================================= timeline pointer
/** One pointer drag. `move` runs once a frame with the newest position, and
    once more before `end`, so nothing is lost and nothing piles up. */
let dragging = null;
function startDrag(e, { move, end, cancel, slop = 4, cursor }) {
  dragging?.stop(true);
  const x0 = e.clientX, y0 = e.clientY; let last = e, moved = false, live = true;
  const step = perFrame(() => { if (live && moved) move(last, last.clientX - x0, last.clientY - y0); });
  const onMove = (ev) => {
    if (ev.pointerId !== e.pointerId) return; last = ev;
    if (!moved && Math.hypot(ev.clientX - x0, ev.clientY - y0) < slop) return;
    if (!moved) { moved = true; if (cursor) document.documentElement.dataset.cursor = cursor; }
    step();
  };
  const finish = (dropped) => {
    if (!live) return;
    if (dropped && moved) move(last, last.clientX - x0, last.clientY - y0);
    live = false; dragging = null; delete document.documentElement.dataset.cursor;
    removeEventListener("pointermove", onMove); removeEventListener("pointerup", onUp); removeEventListener("pointercancel", onCancel);
    if (dropped) end?.(last, moved); else cancel?.();
  };
  const onUp = (ev) => { if (ev.pointerId === e.pointerId) { last = ev; finish(true); } };
  const onCancel = (ev) => { if (ev.pointerId === e.pointerId) finish(false); };
  addEventListener("pointermove", onMove); addEventListener("pointerup", onUp); addEventListener("pointercancel", onCancel);
  return (dragging = { stop: () => finish(false), again: step });
}

const timeAt = (clientX) => Math.max(0, (clientX - T.scroll.getBoundingClientRect().left - T.headW + T.scroll.scrollLeft) / S.pps);
const laneAt = (x, y) => { for (const L of T.lanes.values()) { const r = L.lane.getBoundingClientRect(); if (y >= r.top && y < r.bottom) return L; } return null; };

/** Times worth snapping to, sorted once per drag. */
function snapPoints(skip = new Set(), playhead = true) {
  const v = playhead ? [0, S.t] : [0]; if (S.in != null) v.push(S.in); if (S.out != null) v.push(S.out);
  for (const m of S.p.markers) v.push(parseRat(m.time));
  for (const t of S.tracks) for (const c of t.clips) if (!skip.has(c.id)) v.push(c.start, c.end);
  return Float64Array.from(v).sort();
}
function nearestIn(list, t) { let lo = 0, hi = list.length - 1; if (hi < 0) return null; while (hi - lo > 1) { const m = (lo + hi) >> 1; if (list[m] > t) hi = m; else lo = m; } return Math.abs(list[lo] - t) <= Math.abs(list[hi] - t) ? list[lo] : list[hi]; }
/** Snap any of `edges` (times) to a point; returns the correction and draws the line. */
function snapBy(points, edges, off) {
  let best = 0, at = null, d = 9 / S.pps;
  if (S.snap !== !!off) for (const t of edges) { const p = nearestIn(points, t); if (p != null && Math.abs(p - t) < d) { d = Math.abs(p - t); best = p - t; at = p; } }
  showSnap(at); return best;
}
function showSnap(t) { const l = $("#snapLine"); l.hidden = t == null; if (t != null) l.style.transform = `translateX(${t * S.pps}px)`; }
function tip(text, x, y) { const el = $("#dragTip"); el.hidden = !text; if (text) { el.textContent = text; const r = $("#tlBody").getBoundingClientRect(); el.style.transform = `translate(${clamp(x - r.left + 14, 4, r.width - 190)}px, ${clamp(y - r.top - 34, 2, r.height - 30)}px)`; } }
/** Scroll when a drag nears the edge of the timeline. */
function edgeScroll(x) {
  const r = T.scroll.getBoundingClientRect(), l = r.left + T.headW, m = 36;
  const by = x < l + m ? -(l + m - x) : x > r.right - m ? x - (r.right - m) : 0; if (!by) return;
  T.scroll.scrollLeft += clamp(by, -m, m) * 0.5; drawWindow(); dragging?.again();
}
function endDrag() { T.drag = null; showSnap(null); tip(null); $("#insLine").hidden = true; $("#marquee").hidden = true; $$(".lane.drop").forEach((l) => l.classList.remove("drop")); }
const cancelDrag = () => { endDrag(); drawNow(); };

T.scroll.addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || !S.p || e.target.closest(".tl-heads, .marker, .phrase")) return;
  if (e.target.closest(".ruler")) return scrub(e);
  const el = e.target.closest(".clip"), c = el && S.clips.get(el.dataset.clip);
  if (e.pointerType === "touch") holdForMenu(e, c);
  if (!c) return S.tool === "select" ? marquee(e) : scrub(e);
  if (S.tool === "blade") { bladeAt(e, c); return; }
  if (e.target.dataset.fade) return fadeDrag(e, c, e.target.dataset.fade);
  if (S.tool === "slip") return slipDrag(e, c);
  if (e.target.dataset.edge) return trimDrag(e, c, e.target.dataset.edge);
  moveDrag(e, c);
});
T.scroll.addEventListener("dblclick", (e) => { const el = e.target.closest(".clip"); if (el && S.tool === "select") { select(el.dataset.clip); setFrame("motion"); } });

function scrub(e) {
  e.preventDefault(); const wasPlaying = S.playing; if (wasPlaying) stopPlay();
  const points = snapPoints(undefined, false);
  const go = (ev) => { let t = timeAt(ev.clientX); if (ev.shiftKey) t += snapBy(points, [t]); seek(t, true); edgeScroll(ev.clientX); };
  go(e); startDrag(e, { slop: 0, move: go, end: () => { showSnap(null); seek(S.t); }, cancel: () => showSnap(null) });
}
function marquee(e) {
  const base = e.shiftKey || e.ctrlKey || e.metaKey ? new Set(S.sel) : new Set(), box = $("#marquee"), t0 = timeAt(e.clientX);
  const top = () => T.main.getBoundingClientRect().top, y0 = e.clientY - top();
  const L0 = laneAt(e.clientX, e.clientY);
  startDrag(e, {
    move(ev) {
      const t1 = timeAt(ev.clientX), y1 = ev.clientY - top(), [a, b] = t0 < t1 ? [t0, t1] : [t1, t0], [ya, yb] = y0 < y1 ? [y0, y1] : [y1, y0];
      box.hidden = false; box.style.transform = `translate(${a * S.pps}px, ${ya}px)`; box.style.width = (b - a) * S.pps + "px"; box.style.height = yb - ya + "px";
      const ids = new Set(base), T0 = top();
      for (const L of T.lanes.values()) { const r = L.lane.getBoundingClientRect(); if (r.bottom - T0 < ya || r.top - T0 > yb) continue; const cs = L.track.clips; for (let i = firstAfter(cs, a); i < cs.length && cs[i].start < b; i++) ids.add(cs[i].id); }
      if (ids.size !== S.sel.size || [...ids].some((i) => !S.sel.has(i))) selectMany(ids);
      edgeScroll(ev.clientX);
    },
    end(ev, moved) { endDrag(); if (!moved) { if (!base.size) select(null); T.gap = L0 && { track: L0.track, t: t0 }; seek(t0); } },
    cancel() { endDrag(); selectMany(base); },
  });
}
function moveDrag(e, c) {
  const add = e.shiftKey || e.ctrlKey || e.metaKey, was = S.sel.has(c.id);
  if (add) select(c.id, true); else if (!was) select(c.id);
  T.nodes.get(c.id)?.el.focus({ preventScroll: true });
  const clips = S.sel.has(c.id) ? selected() : [c], ids = new Set(clips.map((x) => x.id)), points = snapPoints(ids), min = Math.min(...clips.map((x) => x.start));
  const one = clips.every((x) => x.track === c.track); let by = 0, dest = null, plan = null;
  const scroll0 = T.scroll.scrollLeft, locked = clips.some((x) => x.track.locked);
  startDrag(e, {
    cursor: locked ? "no-drop" : "grabbing",
    move(ev, dx) {
      if (locked) return;
      const raw = dx + T.scroll.scrollLeft - scroll0;
      by = onFrame(Math.max(raw / S.pps, -min)); by += snapBy(points, [c.start + by, c.end + by], ev.altKey); by = Math.max(by, -min);
      const L = one && laneAt(ev.clientX, ev.clientY); dest = L && L.track !== c.track && compatible(L.track.kind, c.track.kind) && !L.track.locked ? L.track : null;
      const dy = dest ? T.lanes.get(dest.id).lane.offsetTop - T.lanes.get(c.track.id).lane.offsetTop : 0;
      for (const M of T.lanes.values()) M.lane.classList.toggle("drop", M.track === dest);
      T.drag = { at: new Map(clips.map((x) => [x.id, { start: x.start + by, end: x.end + by, dy }])) };
      const to = dest || c.track; plan = moveLayout(clips, by, dest, { insert: S.ripple && !ev.altKey, at: timeAt(ev.clientX) });
      const line = $("#insLine"), ins = plan.blocked && S.ripple && !ev.altKey && to === mainTrack();
      line.hidden = !ins; if (ins) line.style.transform = `translate(${insertPoint(to, ids, timeAt(ev.clientX)) * S.pps}px, ${T.lanesEl.offsetTop + T.lanes.get(to.id).lane.offsetTop}px)`;
      tip(`${signed(by)}  ${tc(c.start + by)}${plan.blocked ? (ins ? "  insert" : "  overwrite") : ""}`, ev.clientX, ev.clientY);
      edgeScroll(ev.clientX); drawNowClips();
    },
    end(ev, moved) {
      endDrag();
      if (!moved) { if (!add && was && S.sel.size > 1) select(c.id); if (!add) seekInto(c); return; }
      if (locked) { editable(clips); return drawNow(); }
      if (Math.abs(by) < 1e-6 && !dest) return drawNow();
      const alone = clips.length === 1 && !plan.blocked;
      commit(alone ? "move clip" : `move ${plural(clips.length, "clip")}`, plan.map, { via: alone ? ["timeline_move", { clip_id: c.id, start: Q.str(Q.add(qStart(c.raw), signedFrame(by))), track_id: dest?.id }] : null });
    },
    cancel: cancelDrag,
  });
}
const signedFrame = (by) => { const q = Q.frame(Math.abs(by)); return by < 0 ? [-q[0], q[1]] : q; };
/** Where an insert will open the track, in today's times. */
function insertPoint(track, ids, t) {
  const c = track.clips.find((x) => !ids.has(x.id) && x.start < t && x.end > t); if (!c) return t;
  return t < c.start + c.duration / 2 ? c.start : c.end;
}
const drawNowClips = () => { if (T.scroll.scrollLeft < T.x0 || T.scroll.scrollLeft + T.w > T.x1) drawWindow(true); else drawDragged(); };
/** During a drag only the clips being dragged change. */
function drawDragged() { for (const id of T.drag.at.keys()) { const c = S.clips.get(id), n = T.nodes.get(id); if (c && n) { putClip(c, n.el.parentNode, T.drag); n.el.classList.add("dragging"); T.dragged = true; } } }

/** How far each edge of a clip can go. */
function trimLimits(c, edge, ripple) {
  const len = sourceLen(c), i = c.track.clips.indexOf(c), f = 1 / S.fps, prev = c.track.clips[i - 1], next = c.track.clips[i + 1];
  if (edge === "start") return [Math.max(ripple ? -Infinity : prev ? prev.end : 0, c.type === "media" && len < Infinity ? c.start - c.in / c.speed : -Infinity), c.end - f];
  return [c.start + f, Math.min(ripple || !next ? Infinity : next.start, len < Infinity ? c.start + (len - c.in) / c.speed + 1e-6 : Infinity)];
}
function trimDrag(e, c, edge) {
  if (!S.sel.has(c.id)) select(c.id);
  const points = snapPoints(new Set([c.id])), scroll0 = T.scroll.scrollLeft, from = edge === "start" ? c.start : c.end; let to = from;
  startDrag(e, {
    cursor: "ew-resize", slop: 2,
    move(ev, dx) {
      if (c.track.locked) return;
      const [lo, hi] = trimLimits(c, edge, S.ripple);
      let t = onFrame(from + (dx + T.scroll.scrollLeft - scroll0) / S.pps); t += snapBy(points, [t], ev.altKey);
      to = clamp(t, lo, hi); const stop = to !== t;
      T.drag = { at: new Map([[c.id, edge === "start" ? { start: to, end: c.end } : { start: c.start, end: to }]]) };
      const len = edge === "start" ? c.end - to : to - c.start;
      tip(`${signed(to - from)}  length ${secs(len)}${stop ? "  end of media" : ""}`, ev.clientX, ev.clientY);
      drawNowClips(); Frames.peek(c, c.in + (to - c.start) * c.speed);
    },
    end(ev, moved) {
      endDrag(); if (!moved || Math.abs(to - from) < 1e-6) return drawNow();
      if (!editable([c])) return drawNow();
      trimTo(c, edge, to);
    },
    cancel: cancelDrag,
  });
}
function trimTo(c, edge, to, ripple = S.ripple) {
  const [lo, hi] = trimLimits(c, edge, ripple); to = clamp(to, lo, hi);
  const q = Q.frame(to), r = c.raw, T0 = c.track;
  // A source can end between frames; stay inside it.
  const cut = edge === "start" ? piece2(r, q, qEnd(r)) : { ...piece2(r, qStart(r), q), fade_out: r.fade_out };
  let list = raws(T0).map((x) => (x.id === c.id ? cut : x));
  if (ripple) {
    const by = Q.sub(qDur(cut), qDur(r)); if (edge === "start") list = list.map((x) => (x.id === c.id ? at(x, qStart(r)) : x));
    list = list.map((x) => (x.id !== c.id && parseRat(x.start) >= c.end - 1e-9 ? at(x, Q.add(qStart(x), by)) : x));
  }
  return commit(`trim ${edge}`, new Map([[T0.id, list]]), { via: ["timeline_trim", { clip_id: c.id, edge, to: Q.str(q), ripple }] });
}
/** Like piece(), but may also reach outside the clip: trims go both ways. */
function piece2(c, a, b) {
  const off = Q.sub(a, qStart(c)), n = { ...c, start: Q.str(a), duration: Q.str(Q.sub(b, a)) };
  if (c.source.type === "media") n.source = { ...c.source, source_in: Q.str(Q.add(Q.of(c.source.source_in), Q.mul(off, qSpeed(c)))) };
  return n;
}
function slipDrag(e, c) {
  if (!S.sel.has(c.id)) select(c.id);
  if (c.type !== "media" || c.asset?.kind === "image") return toast("Slip works on video and audio clips.", true);
  const len = sourceLen(c), lo = -c.in, hi = Math.max(lo, len - c.in - c.duration * c.speed), x = { ...c }; let by = 0;
  startDrag(e, {
    cursor: "ew-resize", slop: 2,
    move(ev, dx) {
      if (c.track.locked) return;
      by = clamp(onFrame((-dx / S.pps) * c.speed), lo, hi); T.drag = { at: new Map([[c.id, { start: c.start, end: c.end }]]) };
      const n = T.nodes.get(c.id); n.el.classList.add("slipping"); x.in = c.in + by;
      paintClip({ ...n, clip: x, painted: "" }); n.painted = "";
      tip(`Slip ${signed(by)}  source ${secs(x.in)} to ${secs(x.in + c.duration * c.speed)}`, ev.clientX, ev.clientY);
      Frames.peek(c, x.in + clamp(S.t - c.start, 0, c.duration) * c.speed);
    },
    async end(ev, moved) {
      T.nodes.get(c.id)?.el.classList.remove("slipping"); endDrag();
      if (!moved || Math.abs(by) < 1e-6 || !editable([c])) return drawNow();
      await quiet(run("timeline_slip", { clip_id: c.id, delta: Q.str(signedFrame(by)) }, `Slipped ${signed(by)}`));
    },
    cancel() { T.nodes.get(c.id)?.el.classList.remove("slipping"); cancelDrag(); },
  });
}
function fadeDrag(e, c, key) {
  if (!S.sel.has(c.id)) select(c.id);
  const v0 = parseRat(c.raw[key] || 0), other = parseRat(c.raw[key === "fade_in" ? "fade_out" : "fade_in"] || 0); let v = v0;
  startDrag(e, {
    cursor: "ew-resize", slop: 1,
    move(ev, dx) {
      v = clamp(onFrame(v0 + ((key === "fade_in" ? dx : -dx) / S.pps)), 0, Math.max(0, c.duration - other));
      const n = T.nodes.get(c.id); if (n) key === "fade_in" ? timeKids(n, c, v, other) : timeKids(n, c, other, v);
      tip(`${words(key)} ${v.toFixed(2)}s`, ev.clientX, ev.clientY);
    },
    end(ev, moved) { endDrag(); if (moved && v !== v0) patchClips([c], { [key]: Q.str(Q.frame(v)) }, `${key === "fade_in" ? "Fade in" : "Fade out"} ${v.toFixed(2)}s`); else drawNow(); },
    cancel() { const n = T.nodes.get(c.id); if (n) n.tw = null; cancelDrag(); },
  });
}
// Blade: a line follows the pointer over a clip; a click cuts there, Shift cuts every track.
function bladeTime(e) { const t = timeAt(e.clientX); return t + (S.bladePts ? snapBy(S.bladePts, [t], e.altKey) : 0); }
function bladeAt(e, c) { S.bladePts = [S.t]; const t = bladeTime(e); showSnap(null); S.bladePts = null; splitAt(t, e.shiftKey ? clipsAt(t).filter((x) => !x.track.locked) : [c]); }
const bladeMove = perFrame(() => {
  const l = $("#bladeLine"), e = S.hover; l.hidden = !(S.tool === "blade" && e); if (l.hidden) return;
  const L = laneAt(e.clientX, e.clientY); if (!L) return (l.hidden = true);
  l.style.transform = `translate(${onFrame(timeAt(e.clientX)) * S.pps}px, ${T.lanesEl.offsetTop + L.lane.offsetTop}px)`; l.style.height = L.lane.offsetHeight + "px";
});
T.scroll.addEventListener("pointermove", (e) => { if (S.tool === "blade") { S.hover = e.target.closest(".clip") ? e : null; bladeMove(); } });
T.scroll.addEventListener("pointerleave", () => { S.hover = null; bladeMove(); });
function setTool(t) { S.tool = t; app.dataset.tool = t; for (const b of $$("[data-tool]", $(".tl-tools"))) b.setAttribute("aria-checked", String(b.dataset.tool === t)); S.hover = null; bladeMove(); }

// A long press opens the same menu as a right click.
function holdForMenu(e, c) {
  const { clientX: x, clientY: y } = e, off = () => { clearTimeout(id); removeEventListener("pointermove", mv); removeEventListener("pointerup", off); removeEventListener("pointercancel", off); };
  const mv = (ev) => { if (Math.hypot(ev.clientX - x, ev.clientY - y) > 8) off(); };
  const id = setTimeout(() => { off(); dragging?.stop(); if (c && !S.sel.has(c.id)) select(c.id); timelineMenu(x, y, c, laneAt(x, y)?.track, timeAt(x)); }, 520);
  addEventListener("pointermove", mv); addEventListener("pointerup", off); addEventListener("pointercancel", off);
}
T.scroll.addEventListener("contextmenu", (e) => {
  if (!S.p) return; e.preventDefault(); dragging?.stop();
  const keyboard = !e.clientX && !e.clientY, el = e.target.closest(".clip"); let c = el && S.clips.get(el.dataset.clip);
  if (c && !S.sel.has(c.id)) select(c.id);
  if (keyboard) return openTimelineMenu();
  const head = e.target.closest(".tl-head"), t = head ? S.tracks.find((x) => x.id === head.dataset.track) : laneAt(e.clientX, e.clientY)?.track;
  timelineMenu(e.clientX, e.clientY, c, t, head ? null : timeAt(e.clientX));
});

// ================================================================= monitor
/* Scrubbing shows something at once: the closest frame already in memory, or
   the clip's filmstrip picture for that moment. The exact frame follows. While
   the playhead moves only one request is out at a time and always for the
   newest position; when it stops, anything older is aborted. */
const slot = $("#frameSlot"), near = $("#nearCanvas");
const Frames = {
  cache: new Map(), shown: null, want: 0, job: null, idle: 0, img: null,
  drop() { Frames.job?.abort.abort(); Frames.job = null; $("#frameLoading").classList.remove("on"); },
  blank() { Frames.drop(); slot.replaceChildren(); Frames.img = Frames.shown = null; near.hidden = true; },
  clear() { for (const f of Frames.cache.values()) URL.revokeObjectURL(f.url); Frames.cache.clear(); Frames.blank(); },
  scale(exact) {
    if (!exact) return 0.25;
    const need = ($("#frameBox").clientWidth * Math.min(devicePixelRatio || 1, 2)) / (S.p?.settings.width || 1920);
    return need > 0.62 ? 1 : need > 0.32 ? 0.5 : 0.35;
  },
  key: (t, scale) => `${S.hash}|${t.toFixed(3)}|${scale}`,
  /** The project or the size changed: fetch the frame under the playhead again. */
  refresh() { Frames.seek(false); },
  message(text, retry) {
    const box = $("#frameEmpty"); box.hidden = false; $("#frameEmptyText").textContent = text; $("#retryFrame")?.remove();
    if (retry) box.append(h("button", { class: "btn", type: "button", id: "retryFrame", "data-cm": "monitor.retry", onclick: () => Frames.refresh() }, "Try again"));
  },
  seek(moving) {
    shownTime(); placePlayhead();
    if (!S.open || dur() <= 0) { Frames.blank(); Frames.message(!S.loaded ? "Opening…" : S.open ? "The timeline is empty. Drop media on it, or ask the director." : "Open a project to see the program here."); drawHandles(); return; }
    if (S.playing) return;
    Frames.want = onFrame(Math.min(S.t, Math.max(0, dur() - 1 / S.fps)));
    if (moving) Frames.closest();
    clearTimeout(Frames.idle);
    if (moving) { Frames.pump(false); Frames.idle = setTimeout(() => { Frames.pump(true); drawHandles(); }, 110); } else Frames.pump(true);
    drawHandles(!moving); playheadUi();
  },
  pump(exact) {
    if (S.playing || !S.open || dur() <= 0) return;
    const scale = Frames.scale(exact), key = Frames.key(Frames.want, scale), hit = Frames.cache.get(key);
    if (hit) { Frames.drop(); return Frames.show(hit); }
    if (Frames.job) { if (Frames.job.key === key || !exact) return; Frames.job.abort.abort(); }
    const job = (Frames.job = { key, abort: new AbortController() }), t = Frames.want, hash = S.hash;
    if (exact) { $("#frameLoading").classList.add("on"); if (!slot.firstChild && near.hidden) Frames.message("Rendering the frame…"); }
    fetch(`/api/frame?t=${t.toFixed(3)}&scale=${scale}&h=${hash}`, { signal: job.abort.signal }).then(async (r) => {
      if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || "The frame could not be rendered.");
      const f = { t, scale, hash, url: URL.createObjectURL(await r.blob()) }; Frames.cache.set(key, f);
      if (Frames.cache.size > 160) { const [k, old] = Frames.cache.entries().next().value; if (old !== Frames.shown) { URL.revokeObjectURL(old.url); Frames.cache.delete(k); } }
      if (Frames.job !== job) return; Frames.job = null;
      $("#frameLoading").classList.remove("on"); Frames.show(f);
      if (!exact && Frames.want !== t) Frames.pump(false);
    }).catch((e) => {
      if (Frames.job !== job) return; Frames.drop();
      if (e.name === "AbortError" || !exact) return;
      slot.replaceChildren(); Frames.img = Frames.shown = null; near.hidden = true; Frames.message(e.message.slice(0, 180), true);
    });
  },
  show(f) {
    if (S.playing) return;
    // A picture of somewhere else beats nothing, but never replaces a closer one.
    const s = Frames.shown; if (s && s.hash === f.hash && Math.abs(f.t - Frames.want) > Math.abs(s.t - Frames.want) + 1e-6) return;
    $("#retryFrame")?.remove(); $("#frameEmpty").hidden = true;
    let img = Frames.img; if (!img) { img = Frames.img = new Image(); img.draggable = false; slot.replaceChildren(img); }
    if (img.src !== f.url) img.src = f.url; img.alt = `Program frame at ${tc(f.t)}`; Frames.shown = f;
    const settled = () => { if (Frames.shown === f && !S.playing) near.hidden = true; };
    img.decode ? img.decode().then(settled, settled) : settled();
  },
  /** The best picture in memory for the wanted time, right now. */
  closest() {
    let best = null, d = Infinity;
    for (const f of Frames.cache.values()) { const x = Math.abs(f.t - Frames.want) + (f.hash === S.hash ? 0 : 0.5); if (x < d) { d = x; best = f; } }
    const c = clipsAt(Frames.want).find((x) => x.track.kind === "video" && !x.track.hidden);
    if (d > 0.12 && c?.asset && Frames.peek(c, c.raw.reverse ? c.in + (c.end - Frames.want) * c.speed : c.in + (Frames.want - c.start) * c.speed)) return;
    if (best && d < 1.5) { Frames.shown = null; Frames.show(best); }
  },
  /** Draw a clip's filmstrip picture for a source time. False when there is none. */
  peek(c, src) {
    const s = c.asset && Media.strip(c.asset); if (!s) return false;
    const k = clamp(Math.round(src / s.every), 0, s.count - 1);
    const { width: W, height: H } = S.p.settings, g = near.getContext("2d"); near.width = Math.round((W / H) * 180); near.height = 180;
    const fit = c.raw.fit === "fit" ? Math.min : Math.max, z = fit(near.width / s.tile_w, near.height / s.tile_h) * (c.raw.transform?.scale || 1), w = s.tile_w * z, hh = s.tile_h * z;
    g.fillStyle = "#000"; g.fillRect(0, 0, near.width, near.height);
    g.drawImage(s.img, k * s.tile_w, 0, s.tile_w, s.tile_h, (near.width - w) / 2, (near.height - hh) / 2, w, hh);
    near.hidden = false; $("#frameEmpty").hidden = true; return true;
  },
};
/** The inspector shows values at the playhead for keyframed clips; the chat shows where it is. */
let headTimer; function playheadUi() { Chat.drawContext(); clearTimeout(headTimer); headTimer = setTimeout(() => { if (selected().some((c) => c.raw.keyframes?.length)) renderInspector(); }, 90); }
function shownTime() { const v = tc(S.t), el = $("#timecode"); if (el.value !== v && el !== document.activeElement) el.value = v; }
/** Move the playhead. `moving` means more moves are on the way (a scrub). */
const scrubDraw = perFrame(() => Frames.seek(true));
function seek(t, moving) {
  S.t = clamp(t, 0, dur());
  if (S.playing) { const r = P.rate; stopPlay(true); return void play(r); }
  if (moving) scrubDraw(); else Frames.seek(false);
}
/** Frame steps repeat quickly when a key is held: treat them as a scrub. */
function stepBy(frames) { S.t = clamp(onFrame(S.t) + frames / S.fps, 0, dur()); if (S.playing) { stopPlay(true); playUi(false); } Frames.seek(true); reveal(S.t); }
/** Every cut on the timeline, for the previous/next cut keys. */
function toCut(dir) {
  const cuts = [...new Set([0, dur(), ...S.tracks.filter((t) => isPicture(t.kind) || !mainTrack()?.clips.length).flatMap((t) => t.clips.flatMap((c) => [c.start, c.end]))])].sort((a, b) => a - b);
  const t = dir > 0 ? cuts.find((c) => c > S.t + 1e-3) : cuts.findLast((c) => c < S.t - 1e-3); if (t != null) { seek(t); reveal(t); }
}

// ---------------------------------------------------------------- playback
// Playback streams the edit in short pieces (/api/chunk): the first plays as
// soon as it is rendered while the next ones render, two video elements swap
// at each boundary, and pieces stay cached until an edit touches them.
const CHUNK = 3;
const videos = [$("#previewVideo"), $("#previewVideoB")];
const P = { gen: 0, i: 0, cur: null, next: null, rate: 1 };
const chunkUrl = (i) => `/api/chunk?i=${i}&len=${CHUNK}&scale=0.5&h=${S.hash}`;
const chunkCount = () => Math.ceil(dur() / CHUNK - 1e-6);
function warm(i) { if (i >= 0 && i < chunkCount()) fetch(chunkUrl(i)).catch(() => {}); }
/** Say which big video is still getting its lighter copy; playing is slow until then. */
function showPreparing() {
  const names = [...S.preparing || []].map((id) => S.assets?.get(id)?.name).filter(Boolean), el = $("#preparing");
  el.hidden = !S.preparing?.size; el.textContent = el.hidden ? "" : names.length === 1 ? `Preparing ${names[0]}…` : `Preparing ${plural(S.preparing.size, "video")}…`; el.title = "RustCut is making a lighter copy so it plays smoothly. You can edit meanwhile.";
}
function prepared(ev) {
  S.preparing?.delete(ev.asset_id); showPreparing(); if (!S.preparing?.size) Ahead.soon();
  if (ev.type === "proxy_failed") toast("A lighter copy of this video could not be made, so playing may be slow.", true);
}
/** Prepare the whole edit while the hands are off it, from the playhead on, one
    piece at a time: by the time someone presses play it is there. Pieces an
    edit left alone are still prepared, so they come back at once. */
const Ahead = {
  gen: 0, timer: 0,
  soon(wait = 900) { clearTimeout(Ahead.timer); Ahead.gen++; Ahead.timer = setTimeout(Ahead.run, wait); },
  async run() {
    const gen = Ahead.gen, n = S.open && !S.preparing?.size ? chunkCount() : 0, from = Math.floor(S.t / CHUNK);
    for (let k = 0; k < n; k++) {
      if (gen !== Ahead.gen || !S.open) return;
      if (document.hidden) return void (Ahead.timer = setTimeout(Ahead.run, 2000));
      try { await (await fetch(chunkUrl((from + k) % n))).body?.cancel(); } catch { return; }
    }
  },
};
function loadChunk(v, i) {
  return new Promise((res, rej) => {
    const ok = () => { off(); res(v); }, bad = () => { off(); rej(new Error("This part of the edit could not be rendered.")); };
    const off = () => { v.removeEventListener("canplay", ok); v.removeEventListener("error", bad); };
    v.addEventListener("canplay", ok); v.addEventListener("error", bad);
    v.dataset.chunk = i; v.dataset.hash = S.hash; v.preload = "auto"; v.src = chunkUrl(i); v.load();
  });
}
const ready = (v, i) => (v.dataset.chunk == i && (v.dataset.hash === S.hash || S.same?.has(v.dataset.hash)) && v.readyState >= 3 ? Promise.resolve(v) : loadChunk(v, i));
function playUi(on, waiting) {
  const btn = $("#playBtn");
  if (btn.classList.contains("playing") !== on) { btn.replaceChildren(icon(on ? "pause" : "play")); btn.setAttribute("aria-label", on ? "Pause" : "Play"); btn.title = `${on ? "Pause" : "Play"} (Space)`; btn.classList.toggle("playing", on); }
  btn.classList.toggle("busy", !!waiting);
  const r = $("#rate"); r.hidden = !on || P.rate === 1; r.textContent = `${P.rate}×`;
}
async function play(rate = 1) {
  if (!S.open || dur() <= 0) return;
  const [a, b] = S.loop ? range() : [0, dur()];
  if (rate > 0 && (S.t >= b - 0.05 || S.t < a)) S.t = a;
  if (rate < 0 && S.t <= a + 0.02) S.t = b;
  Frames.drop(); clearTimeout(Frames.idle); $("#handles").hidden = true;
  const gen = ++P.gen; P.rate = rate; P.i = Math.min(chunkCount() - 1, Math.floor(S.t / CHUNK + 1e-6)); [P.cur, P.next] = videos;
  S.playing = true; playUi(true, true);
  const first = ready(P.cur, P.i), step = rate < 0 ? -1 : 1;
  if (!slot.firstChild) { Frames.closest(); if (near.hidden) Frames.message("Getting the video ready to play…"); }
  if (P.i + step >= 0 && P.i + step < chunkCount()) ready(P.next, P.i + step).catch(() => {});
  warm(P.i + 2 * step);
  try { await first; } catch (e) { if (gen === P.gen) { toast(e.message, true); stopPlay(); } return; }
  if (gen !== P.gen) return;
  playUi(true); P.cur.currentTime = clamp(S.t - P.i * CHUNK, 0, CHUNK); P.cur.hidden = false;
  if (rate > 0) { P.cur.playbackRate = rate; P.cur.play().catch((e) => { if (gen === P.gen) { stopPlay(); if (e.name === "NotAllowedError") toast("The browser needs a click in the page before it will play.", true); } }); }
  clock(gen, performance.now());
}
/** Follow the video each frame; run backwards by stepping it. */
function clock(gen, last) {
  const tick = (now) => {
    if (gen !== P.gen) return;
    const [a, b] = S.loop ? range() : [0, dur()];
    if (P.rate > 0) S.t = Math.min(dur(), P.i * CHUNK + P.cur.currentTime);
    else {
      S.t = Math.max(a, S.t + P.rate * Math.min(0.1, (now - last) / 1000));
      const i = Math.floor(S.t / CHUNK); if (i !== P.i) return void swapBack(gen, i);
      if (!P.cur.seeking) P.cur.currentTime = S.t - P.i * CHUNK;
    }
    last = now; shownTime(); placePlayhead(true);
    if (P.rate < 0 && S.t <= a + 1e-3) { if (!S.loop) return stopPlay(); S.t = b; return void play(P.rate); }
    if (S.loop && P.rate > 0 && S.t >= b - 0.5 / S.fps) { S.t = a; return void play(P.rate); }
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
}
async function swapBack(gen, i) {
  const old = P.cur; [P.cur, P.next] = [P.next, P.cur]; P.i = i; playUi(true, true);
  try { await ready(P.cur, i); } catch { if (gen === P.gen) stopPlay(); return; }
  if (gen !== P.gen) return;
  playUi(true); P.cur.currentTime = clamp(S.t - i * CHUNK, 0, CHUNK); P.cur.hidden = false; old.hidden = true;
  if (i > 0) ready(old, i - 1).catch(() => {}); clock(gen, performance.now());
}
async function nextChunk() {
  const gen = P.gen; P.i += 1;
  if (P.i >= chunkCount()) { if (S.loop) { S.t = range()[0]; return play(P.rate); } S.t = dur(); return stopPlay(); }
  const done = P.cur; [P.cur, P.next] = [P.next, P.cur];
  if (P.cur.dataset.chunk != P.i || P.cur.readyState < 3) playUi(true, true);
  try { await ready(P.cur, P.i); } catch (e) { if (gen === P.gen) { toast(e.message, true); stopPlay(); } return; }
  if (gen !== P.gen) return;
  playUi(true); P.cur.currentTime = 0; P.cur.hidden = false; done.hidden = true; P.cur.playbackRate = P.rate;
  P.cur.play().catch(() => { if (gen === P.gen) stopPlay(); });
  if (P.i + 1 < chunkCount()) ready(done, P.i + 1).catch(() => {});
  warm(P.i + 2);
}
function stopPlay(again) {
  if (!S.playing) return; P.gen++;
  // Hold the last picture until the exact frame arrives.
  const v = P.cur; if (v && !v.hidden && v.videoWidth) { near.width = v.videoWidth; near.height = v.videoHeight; near.getContext("2d").drawImage(v, 0, 0); near.hidden = false; Frames.shown = null; }
  for (const x of videos) { x.pause(); x.hidden = true; }
  S.playing = false; if (again) return;
  playUi(false); Frames.seek(false);
}
for (const v of videos) v.addEventListener("ended", () => { if (S.playing && v === P.cur && P.rate > 0) nextChunk(); });
const togglePlay = () => (S.playing ? stopPlay() : void play());
/** J, K, L: each press in the same direction doubles the speed. */
function shuttle(dir) {
  if (!dir) return stopPlay();
  const same = S.playing && Math.sign(P.rate) === dir, r = same ? clamp(P.rate * 2, -8, 8) : dir;
  if (same) { P.rate = r; if (dir > 0) P.cur.playbackRate = r; return playUi(true); }
  if (S.playing) stopPlay(true); play(r);
}

// ---------------------------------------------------------------- view
function setMonZoom(z) {
  const box = $("#frameBox"), well = $("#monitorWell"), fit = z === "fit"; $("#monZoom").value = z;
  well.classList.toggle("zoomed", !fit); box.style.width = fit ? "" : `${(S.p?.settings.width || 1920) * +z}px`;
  if (!fit) { well.scrollLeft = (well.scrollWidth - well.clientWidth) / 2; well.scrollTop = (well.scrollHeight - well.clientHeight) / 2; }
  Frames.refresh();
}
function fullscreen() { document.fullscreenElement ? document.exitFullscreen() : $("#monitor").requestFullscreen?.().catch((e) => toast(e.message, true)); }

// ---------------------------------------------------------------- on-canvas handles
/* The box follows the renderer's own geometry: the picture is fitted to the
   frame, scaled about its centre, rotated, then offset by a fraction of the
   frame. */
const handles = $("#handles");
const kfOf = (c, prop) => (c.raw.keyframes || []).filter((k) => k.property === prop).map((k) => ({ ...k, t: parseRat(k.time) })).sort((a, b) => a.t - b.t);
const ease = (k, e) => (e === "linear" ? k : e === "ease_in" ? k * k : e === "ease_out" ? 1 - (1 - k) * (1 - k) : k * k * (3 - 2 * k));
/** A property's value at a timeline time, keyframes included. */
function valueAt(c, prop, t = S.t) {
  const ks = kfOf(c, prop);
  if (!ks.length) return prop === "gain_db" ? c.raw.gain_db || 0 : c.raw.transform?.[prop] ?? (prop === "scale" ? 1 : 0);
  const x = t - c.start; if (x <= ks[0].t) return ks[0].value; if (x >= ks.at(-1).t) return ks.at(-1).value;
  const i = ks.findIndex((k) => k.t > x), a = ks[i - 1], b = ks[i]; return a.value + (b.value - a.value) * ease((x - a.t) / (b.t - a.t), b.easing);
}
function textSpot(c, W, H) {
  const p = c.raw.source.style.position, v = H > W;
  if (p?.custom) return [p.custom.x, p.custom.y];
  return { top: [0.5, v ? 0.2 : 0.14], bottom: [0.5, 0.86], lower_third: [0.25, v ? 0.72 : 0.83], caption_safe: [0.5, v ? 0.68 : 0.84] }[p] || [0.5, 0.5];
}
const measure = document.createElement("canvas").getContext("2d");
/** The clip's box in frame fractions: centre, size and rotation. */
function boxOf(c) {
  const { width: W, height: H } = S.p.settings;
  if (c.type === "text") {
    const st = c.raw.source.style, px = st.size * H, lines = (st.uppercase ? c.raw.source.text.toUpperCase() : c.raw.source.text).split("\n"); measure.font = `${st.bold ? 700 : 400} ${px}px ${st.font}, sans-serif`;
    const w = Math.min(W * 0.96, Math.max(...lines.map((l) => measure.measureText(l).width)) + px * 0.5), [x, y] = textSpot(c, W, H); return { x, y, w: w / W, h: (lines.length * px * 1.3) / H, rot: 0 };
  }
  const tf = c.raw.transform || {}, s = valueAt(c, "scale"); let w = 1, hh = 1;
  if (c.raw.fit === "fit" && c.asset?.width) { const [l, t, r, b] = tf.crop || [0, 0, 0, 0], a = (c.asset.width * (1 - l - r)) / (c.asset.height * (1 - t - b)) / (W / H); a > 1 ? (hh = 1 / a) : (w = a); }
  return { x: 0.5 + valueAt(c, "x"), y: 0.5 + valueAt(c, "y"), w: w * s, h: hh * s, rot: valueAt(c, "rotation") };
}
const canvasClip = () => { const s = selected(), c = s[0]; return s.length === 1 && (isPicture(c.track.kind) || c.type === "text") && S.t >= c.start - 1e-6 && S.t < c.end - 1e-6 && !c.track.hidden ? c : null; };
function drawHandles(show = true) {
  const c = S.p && !S.playing && canvasClip(); if (!c || !show) { handles.hidden = true; return; }
  if (!handles.firstChild) handles.append(...["nw", "ne", "se", "sw"].map((k) => h("i", { class: "hd " + k, "data-hd": "scale", "data-cm": `monitor.handle.${k}` })), h("i", { class: "hd rot", "data-hd": "rot", "data-cm": "monitor.handle.rotate" }));
  const b = boxOf(c); putBox(b); handles.hidden = false; handles.classList.toggle("txt", c.type === "text"); handles.classList.toggle("whole", c.type !== "text" && b.w >= 0.999 && b.h >= 0.999);
}
function putBox(b) { handles.style.cssText = `left:${(b.x - b.w / 2) * 100}%;top:${(b.y - b.h / 2) * 100}%;width:${b.w * 100}%;height:${b.h * 100}%;transform:rotate(${b.rot}deg)`; }
/** Topmost picture or title under a point of the frame. */
function clipUnder(fx, fy) {
  const list = clipsAt(S.t).filter((c) => (isPicture(c.track.kind) || c.type === "text") && !c.track.hidden).sort((a, b) => rank(a.track.kind) - rank(b.track.kind));
  return list.find((c) => { const b = boxOf(c); return Math.abs(fx - b.x) <= b.w / 2 && Math.abs(fy - b.y) <= b.h / 2; });
}
function frameTip(text) { const el = $("#frameTip"); el.hidden = !text; el.textContent = text || ""; }
const guides = (x, y) => { $("#guideX").hidden = !x; $("#guideY").hidden = !y; };
$("#frameBox").addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || !S.p || e.target.closest("button")) return;
  if (S.playing) return stopPlay();
  const r = slot.getBoundingClientRect(), fx = (e.clientX - r.left) / r.width, fy = (e.clientY - r.top) / r.height, hd = e.target.dataset.hd;
  let c = canvasClip();
  if (!hd) {
    const under = clipUnder(fx, fy), onBox = c && e.target === handles && !handles.classList.contains("whole");
    if (!onBox && under !== c) { select(under?.id || null); c = canvasClip(); if (e.pointerType === "touch") return; }
  }
  if (!c || !editable([c])) return; e.preventDefault();
  const b0 = boxOf(c), b = { ...b0 }, { width: W, height: H } = S.p.settings, cx = r.left + b0.x * r.width, cy = r.top + b0.y * r.height, isText = c.type === "text";
  const d0 = Math.hypot(e.clientX - cx, e.clientY - cy) || 1, a0 = Math.atan2(e.clientY - cy, e.clientX - cx); let k = 1;
  startDrag(e, {
    cursor: hd ? (hd === "rot" ? "grabbing" : "nwse-resize") : "move",
    move(ev, dx, dy) {
      if (hd === "scale") { k = clamp(Math.hypot(ev.clientX - cx, ev.clientY - cy) / d0, 0.05, 20); b.w = b0.w * k; b.h = b0.h * k; frameTip(isText ? `Size ${(c.raw.source.style.size * k * 100).toFixed(1)}%` : `Scale ${Math.round(valueAt(c, "scale") * k * 100)}%`); }
      else if (hd === "rot") { let a = b0.rot + ((Math.atan2(ev.clientY - cy, ev.clientX - cx) - a0) * 180) / Math.PI; a = ((a + 540) % 360) - 180; for (const q of [-90, 0, 90, 180]) if (Math.abs(a - q) < 2.5 && !ev.altKey) a = q; b.rot = Math.round(a * 10) / 10; frameTip(`${b.rot}°`); }
      else {
        b.x = b0.x + dx / r.width; b.y = b0.y + dy / r.height;
        if (ev.shiftKey) Math.abs(dx) > Math.abs(dy) ? (b.y = b0.y) : (b.x = b0.x);
        const gx = !ev.altKey && Math.abs(b.x - 0.5) < 0.012, gy = !ev.altKey && Math.abs(b.y - 0.5) < 0.016; if (gx) b.x = 0.5; if (gy) b.y = 0.5;
        guides(gx, gy); frameTip(`${Math.round((b.x - 0.5) * W)}, ${Math.round((b.y - 0.5) * H)} px`);
      }
      putBox(b);
    },
    end(ev, moved) {
      guides(); frameTip(); if (!moved) return;
      const n = (v) => Math.round(v * 1e4) / 1e4;
      if (isText) return hd === "scale" ? patchClips([c], { source: { style: { size: clamp(n(c.raw.source.style.size * k), 0.01, 0.3) } } }, "Text size changed") : hd ? null : patchClips([c], { source: { style: { position: { custom: { x: clamp(n(b.x), 0, 1), y: clamp(n(b.y), 0, 1) } } } } }, "Text moved");
      if (hd === "scale") return setProps(c, { scale: n(valueAt(c, "scale") * k) }, "Scale changed");
      if (hd === "rot") return setProps(c, { rotation: b.rot }, "Rotation changed");
      setProps(c, { x: n(b.x - 0.5), y: n(b.y - 0.5) }, "Position changed");
    },
    cancel() { guides(); frameTip(); drawHandles(); },
  });
});
/** Set animatable properties: where a property has keyframes, write one at the playhead. */
async function setProps(c, props, msg) {
  if (!editable([c])) return; const calls = [], tf = {};
  for (const [p, v] of Object.entries(props)) kfOf(c, p).length ? calls.push(keyCall(c, p, v)) : (tf[p] = v);
  if (Object.keys(tf).length) calls.push({ tool: "timeline_update_clip", args: { clip_id: c.id, patch: "gain_db" in tf ? tf : { transform: tf } } });
  try { await batch(msg.toLowerCase(), calls); toast(msg); } catch (e) { toast(e.message, true); await refresh(); }
}
const localTime = (c, t = S.t) => clamp(onFrame(t - c.start), 0, c.duration);
/** A call that writes (or with null, removes) the keyframe of `prop` at a clip time. */
function keyCall(c, prop, value, t = localTime(c), easing) {
  const same = (k) => Math.abs(k.t - t) < 0.5 / S.fps, old = kfOf(c, prop), was = old.find(same);
  const list = old.filter((k) => !same(k)).map((k) => ({ time: k.time, value: k.value, easing: k.easing }));
  if (value != null) list.push({ time: Q.str(Q.frame(t)), value, easing: easing || was?.easing || "ease_in_out" });
  list.sort((a, b) => parseRat(a.time) - parseRat(b.time)); return { tool: "fx_set_keyframes", args: { clip_id: c.id, property: prop, keyframes: list } };
}

// ================================================================= inspector
/* Everything about the selection in one place. Each control is a slider with a
   number and a reset; properties that can move over time also get a diamond
   that adds or removes a keyframe at the playhead. All tabs stay in the page
   so an agent can reach a control by id; hidden ones open when it does. */
const BANDS = {
  // Ranges and starting values for the effects fx_list describes.
  color_grade: { label: "Colour", params: [["exposure", "Exposure", -3, 3, 0.05, 0], ["contrast", "Contrast", -1, 1, 0.02, 0], ["saturation", "Saturation", -1, 1, 0.02, 0], ["temperature", "Warmth", -1, 1, 0.02, 0], ["tint", "Tint", -1, 1, 0.02, 0], ["lift", "Shadows", -1, 1, 0.02, 0], ["gamma", "Midtones", -1, 1, 0.02, 0], ["gain", "Highlights", -1, 1, 0.02, 0]] },
  blur: { label: "Blur", params: [["radius", "Radius", 0, 60, 0.5, 8]] },
  sharpen: { label: "Sharpen", params: [["amount", "Amount", 0, 3, 0.05, 1]] },
  vignette: { label: "Vignette", params: [["strength", "Strength", 0, 1, 0.02, 0.35]] },
  film_grain: { label: "Film grain", params: [["amount", "Amount", 0, 1, 0.02, 0.2]] },
  letterbox: { label: "Letterbox", params: [["ratio", "Ratio", 1, 3, 0.01, 2.39]] },
  chroma_key: { label: "Chroma key", params: [["color", "Key colour", "color", "#00FF00"], ["similarity", "Similarity", 0.01, 1, 0.01, 0.15], ["blend", "Softness", 0, 1, 0.01, 0.05]] },
  zoom: { label: "Slow zoom", params: [["from", "From", 1, 2, 0.01, 1], ["to", "To", 1, 2, 0.01, 1.12], ["easing", "Easing", ["linear", "ease_in", "ease_out", "ease_in_out"], "ease_in_out"]] },
  shake: { label: "Shake", params: [["intensity", "Intensity", 0, 1, 0.02, 0.4]] },
  glitch: { label: "Glitch", params: [["intensity", "Intensity", 0, 1, 0.02, 0.4]] },
  look: { label: "Look", params: [["name", "Look", () => looks().map((l) => l.name), "clean_doc"], ["strength", "Strength", 0, 1, 0.05, 0.85]] },
  lut: { label: "LUT file", params: [["path", "Path to a .cube file", "text", ""]] },
  audio_eq: { label: "Voice and EQ", params: [["preset", "Preset", ["voice_clarity", "warm", "telephone", "bass_cut", "radio"], "voice_clarity"]] },
  denoise: { label: "Noise reduction", params: [["strength", "Strength", 0, 1, 0.05, 0.5]] },
};
const SOUND_FX = ["audio_eq", "denoise"];
const looks = () => S.fx?.looks || [];
const effectOf = (c, type) => (c.raw.effects || []).find((e) => e.type === type);
const defaults = (type) => Object.fromEntries((BANDS[type]?.params || []).map((p) => [p[0], p.at(-1)]));
async function loadFx() { if (S.fx) return S.fx; try { S.fx = (await tool("fx_list")).data; } catch { return null; } renderPanel(); return S.fx; }

const dec = (step) => (step >= 1 ? 0 : step >= 0.1 ? 1 : 2);
/** One control row: label, diamond, slider, number, reset. */
function ctl({ id, label, min, max, step, value, def, commit, key, unit = "", scale = 1 }) {
  const show = (v) => (v * scale).toFixed(dec(step * scale));
  const num = h("input", { type: "number", class: "num", value: show(value), min: min * scale, step: step * scale, "aria-label": `${label}${unit ? `, ${unit}` : ""}`, "data-cm": `${id}.value`, onchange: () => { const v = +num.value / scale; if (Number.isFinite(v)) commit(v); } });
  const range = h("input", { type: "range", min, max, step, value, "data-cm": id, "aria-label": label, oninput: () => { num.value = show(+range.value); track(); }, onchange: () => commit(+range.value) });
  const pct = (v) => ((clamp(v, min, max) - min) / (max - min)) * 100, from = min < 0 && max > 0 ? pct(clamp(def, min, max)) : 0;
  const track = () => { const p = pct(+range.value); range.style.setProperty("--a", `${Math.min(p, from)}%`); range.style.setProperty("--p", `${Math.max(p, from)}%`); }; track();
  const at0 = Math.abs(value - def) < step / 2;
  return h("div", { class: "ctl" }, h("span", { class: "ctl-l" }, label), range, num, key || null, h("button", { class: "icon-btn mini-btn", type: "button", "data-cm": `${id}.reset`, "aria-label": `Reset ${label}`, title: "Reset", disabled: at0, onclick: () => commit(def) }, icon("reset")));
}
const pills = (id, options, cur, pick, label = words) => h("div", { class: "pillset" }, ...options.map((o) => h("button", { class: "pill", type: "button", "aria-pressed": String(cur === o), "data-cm": `${id}.${o}`, onclick: () => pick(o) }, label(o))));
const pick = (id, label, options, cur, fn, text = words) => h("label", { class: "ctl two" }, h("span", { class: "ctl-l" }, label), h("select", { "data-cm": id, onchange: (e) => fn(e.target.value) }, ...options.map((o) => h("option", { value: o, selected: o === cur }, text(o)))));
const field = (id, label, value, fn, attrs = {}) => h("label", { class: "ctl two" }, h("span", { class: "ctl-l" }, label), h("input", { "data-cm": id, value: value ?? "", ...attrs, onchange: (e) => fn(e.target.type === "checkbox" ? e.target.checked : e.target.value) }));
const colour = (id, label, value, fn, off) => h("div", { class: "ctl two" }, h("span", { class: "ctl-l" }, label), h("span", { class: "row tight" }, h("input", { type: "color", value: /^#[0-9a-f]{6}/i.test(value || "") ? value.slice(0, 7) : "#ffffff", "aria-label": label, "data-cm": id, onchange: (e) => fn(e.target.value.toUpperCase()) }), h("input", { class: "hex", value: value || "", placeholder: "None", "aria-label": `${label}, hex`, "data-cm": `${id}.hex`, onchange: (e) => fn(e.target.value.trim() || null) }), off && value ? h("button", { class: "icon-btn mini-btn", type: "button", "aria-label": `Remove ${label}`, title: "Remove", "data-cm": `${id}.clear`, onclick: () => fn(null) }, icon("close")) : null));
const toggleRow = (...items) => h("div", { class: "pillset" }, ...items.map(([id, label, on, fn]) => h("button", { class: "pill", type: "button", "aria-pressed": String(!!on), "data-cm": id, onclick: () => fn(!on) }, label)));
/** A section that folds away and stays that way. */
function section(id, title, ...kids) {
  const d = h("details", { class: "sec", "data-sec": id }, h("summary", { "data-cm": `section.${id}` }, title), h("div", { class: "sec-body" }, ...kids));
  d.open = saved.sec?.[id] !== false; d.addEventListener("toggle", () => { if (d.isConnected) remember({ sec: { ...saved.sec, [id]: d.open } }); }); return d;
}

const TAB_NAMES = { video: "Video", text: "Text", audio: "Audio", speed: "Speed", anim: "Animation", adjust: "Adjust", };
function tabsFor(c) {
  if (c.type === "text") return ["text"];
  if (c.track.kind === "audio") return ["audio", "speed"];
  const timed = c.type === "media" && c.asset?.kind !== "image";
  return ["video", ...(hasSound(c) ? ["audio"] : []), ...(timed ? ["speed"] : []), "anim", "adjust"];
}
// Rebuilding under a finger would drop the drag: wait until it lifts.
let holding = false, owed = false;
$("#dock").addEventListener("pointerdown", (e) => { if (e.target.matches("input[type=range]")) holding = true; });
addEventListener("pointerup", () => { if (holding) setTimeout(() => { holding = false; if (owed) renderInspector(); }, 0); });
function renderInspector() {
  if (holding) { owed = true; return; } owed = false;
  const box = $("#inspector"); if (!S.open || (!S.dockOpen && !DOCK[S.frame]) || S.dock !== "inspector") return;
  const sel = selected(), c = sel[0];
  if (!c) return fill(box, projectSheet());
  loadFx();
  const tabs = tabsFor(c), cur = tabs.includes(S.itab) ? S.itab : tabs[0], one = sel.length === 1;
  const bodies = { video: videoTab, text: textTab, audio: audioTab, speed: speedTab, anim: animTab, adjust: adjustTab };
  fill(box,
    h("div", { class: "insp-head" }, h("b", { title: clipName(c) }, one ? clipName(c) : `${sel.length} clips`), h("span", {}, one ? `${tc(c.start)} to ${tc(c.end)}` : "Changes apply to all of them")),
    h("div", { class: "subtabs", role: "tablist", "aria-label": "Inspector" }, ...tabs.map((t) => h("button", { type: "button", role: "tab", "aria-selected": String(t === cur), "data-cm": `motion.tab.${t}`, "data-itab": t, onclick: () => { S.itab = t; renderInspector(); } }, TAB_NAMES[t]))),
    ...tabs.map((t) => { const b = h("div", { class: "insp-tab", role: "tabpanel", "aria-label": TAB_NAMES[t], "data-tab": t }, ...segments(t, bodies[t](c, sel))); b.hidden = t !== cur; return b; }));
}
/** A tab with several parts gets a segmented control; every part stays in the page. */
function segments(tab, parts) {
  if (Array.isArray(parts)) return parts.flat().filter(Boolean);
  const names = Object.keys(parts), cur = names.includes(S.isub?.[tab]) ? S.isub[tab] : names[0];
  return [h("div", { class: "seg-row", role: "tablist", "aria-label": TAB_NAMES[tab] }, ...names.map((n) => h("button", { type: "button", role: "tab", "aria-selected": String(n === cur), "data-cm": `motion.sub.${tab}.${n}`, "data-isub": n, onclick: () => { S.isub = { ...S.isub, [tab]: n }; renderInspector(); } }, SUB_NAMES[n]))),
    ...names.map((n) => { const b = h("div", { "data-sub": n }, ...parts[n].flat().filter(Boolean)); b.hidden = n !== cur; return b; })];
}
const SUB_NAMES = { basic: "Basic", fit: "Fit and crop", fx: "Effects", keys: "Keyframes", moves: "Moves and transition", colour: "Colour", looks: "Looks", lut: "LUT", type: "Text", place: "Place", edge: "Outline and box" };
function projectSheet() {
  const p = S.p, set = p.settings, save = (args, msg) => quiet(run("project_set_settings", args, msg));
  return [h("div", { class: "insp-head" }, h("b", {}, p.name), h("span", {}, "Select a clip to edit it")),
    section("project", "Project",
      pick("inspector.aspect", "Aspect ratio", Object.keys(ASPECTS), $("#aspectSel").value, (v) => save({ aspect: v }, `Aspect ratio ${v}`), String),
      pick("inspector.fps", "Frame rate", [...new Set(["24", "25", "30", "50", "60", "30000/1001", p.settings.fps])], p.settings.fps, (v) => save({ fps: v }, "Frame rate changed"), (v) => `${+parseRat(v).toFixed(2)} fps`),
      colour("inspector.background", "Background", set.background, (v) => v && save({ background: v }, "Background changed")),
      pick("inspector.loudness", "Loudness", ["-14", "-16", "-23"], String(set.loudness_target), (v) => quiet(run("audio_normalize", { target_lufs: +v })), (v) => `${v} LUFS`)),
    section("project_facts", "Details", h("dl", { class: "facts" }, ...[["Length", tc(dur())], ["Resolution", `${set.width}×${set.height}`], ["Clips", S.clips.size], ["Tracks", S.tracks.length], ["Media", S.assets.size], ["Saved in", S.dir]].flatMap(([k, v]) => [h("dt", {}, k), h("dd", { title: String(v) }, v)])))];
}

/** A row for a property of the picture that can be keyframed. */
function propRow(c, sel, prop, label, min, max, step, def, o = {}) {
  const ks = kfOf(c, prop), here = ks.some((k) => Math.abs(k.t - (S.t - c.start)) < 0.5 / S.fps), value = valueAt(c, prop), one = sel.length === 1;
  const jump = (dir) => { const t = S.t - c.start, k = dir > 0 ? ks.find((x) => x.t > t + 0.5 / S.fps) : ks.findLast((x) => x.t < t - 0.5 / S.fps); if (k) seek(c.start + k.t); };
  const arrow = (dir, cls) => ks.length ? h("button", { class: `kf-jump ${cls}`, type: "button", "aria-label": `${dir < 0 ? "Previous" : "Next"} ${label} keyframe`, title: `${dir < 0 ? "Previous" : "Next"} keyframe`, "data-cm": `motion.${prop}.${dir < 0 ? "prev" : "next"}_key`, onclick: () => jump(dir) }, icon("chev")) : null;
  const dia = one && h("button", { class: "kf-btn" + (ks.length ? " has" : "") + (here ? " here" : ""), type: "button", "aria-pressed": String(here), "aria-label": `${here ? "Remove" : "Add"} ${label} keyframe at the playhead`, title: here ? "Remove this keyframe" : "Add a keyframe at the playhead", "data-cm": `motion.${prop}.key`, onclick: () => { const k = keyCall(c, prop, here ? null : value); quiet(run(k.tool, k.args, here ? `${label} keyframe removed` : `${label} keyframe added`)); } }, icon("key"));
  const key = dia && h("span", { class: "kf-set" }, arrow(-1, "l"), dia, arrow(1, "r"));
  const commit = (v) => (one ? setProps(c, { [prop]: v }, `${label} changed`) : patchClips(sel, prop === "gain_db" ? { gain_db: v } : { transform: { [prop]: v } }, `${label} changed`));
  return ctl({ id: `motion.${prop}`, label, min, max, step, value, def, key, commit, ...o });
}
function videoTab(c, sel) {
  const r = c.raw, tf = r.transform || {}, crop = tf.crop || [0, 0, 0, 0], focus = tf.focus || [0.5, 0.5], put = (patch, msg) => patchClips(sel, patch, msg);
  return { basic: [
    section("transform", "Position and size",
      propRow(c, sel, "scale", "Scale", 0.1, 4, 0.01, 1, { unit: "percent", scale: 100 }),
      propRow(c, sel, "x", "Position X", -1, 1, 0.005, 0, { unit: "percent of width", scale: 100 }),
      propRow(c, sel, "y", "Position Y", -1, 1, 0.005, 0, { unit: "percent of height", scale: 100 }),
      propRow(c, sel, "rotation", "Rotation", -180, 180, 0.5, 0, { unit: "degrees" }),
      h("div", { class: "ctl two" }, h("span", { class: "ctl-l" }, "Flip"), toggleRow(["motion.flip_h", "Across", tf.flip_h, (v) => put({ transform: { flip_h: v } }, "Flipped")], ["motion.flip_v", "Down", tf.flip_v, (v) => put({ transform: { flip_v: v } }, "Flipped")]))),
    section("align", "Align", h("div", { class: "align" }, ...[["al", "left", -1, null], ["ac", "centre", 0, null], ["ar", "right", 1, null], ["at", "top", null, -1], ["am", "middle", null, 0], ["ab", "bottom", null, 1]].map(([ic, n, ax, ay]) => h("button", { class: "icon-btn", type: "button", "aria-label": `Align ${n}`, title: `Align ${n}`, "data-cm": `motion.align.${n}`, onclick: () => { const b = boxOf(c), r4 = (v) => Math.round(v * 1e4) / 1e4; setProps(c, ax != null ? { x: r4((ax * (1 - b.w)) / 2) } : { y: r4((ay * (1 - b.h)) / 2) }, `Aligned ${n}`); } }, icon(ic))))),
    section("blend", "Opacity",
      ctl({ id: "motion.opacity", label: "Opacity", min: 0, max: 1, step: 0.01, value: r.opacity ?? 1, def: 1, scale: 100, commit: (v) => put({ opacity: clamp(v, 0, 1) }, "Opacity changed") }), fadeRows(c, sel, "motion"))],
    fit: [section("fit", "Fit",
      pills("motion.fit", ["fill", "fit", "blur_fill", "stretch"], r.fit || "fill", (m) => put({ fit: m }, `Fit: ${words(m)}`)),
      ...(r.fit === "fill" || !r.fit ? [ctl({ id: "motion.focus_x", label: "Focus X", min: 0, max: 1, step: 0.01, value: focus[0], def: 0.5, scale: 100, commit: (v) => put({ transform: { focus: [clamp(v, 0, 1), focus[1]] } }, "Focus changed") }), ctl({ id: "motion.focus_y", label: "Focus Y", min: 0, max: 1, step: 0.01, value: focus[1], def: 0.5, scale: 100, commit: (v) => put({ transform: { focus: [focus[0], clamp(v, 0, 1)] } }, "Focus changed") })] : []),
    ), section("crop", "Crop", ...["left", "top", "right", "bottom"].map((s, i) => ctl({ id: `motion.crop_${s}`, label: `Crop ${s}`, min: 0, max: 0.9, step: 0.01, value: crop[i], def: 0, scale: 100, commit: (v) => put({ transform: { crop: crop.map((x, j) => (j === i ? clamp(v, 0, 0.9) : x)) } }, "Crop changed") }))),
  ], fx: fxTab(c, sel) };
}
const fadeRows = (c, sel, id) => ["fade_in", "fade_out"].map((k) => ctl({ id: `${id}.${k}`, label: k === "fade_in" ? "Fade in" : "Fade out", min: 0, max: Math.min(5, c.duration), step: 0.05, value: parseRat(c.raw[k] || 0), def: 0, unit: "seconds", commit: (v) => patchClips(sel, { [k]: Q.str(Q.frame(clamp(v, 0, c.duration))) }, "Fade changed") }));
function audioTab(c, sel) {
  const r = c.raw, put = (patch, msg) => patchClips(sel, patch, msg);
  return [section("sound", "Sound", propRow(c, sel, "gain_db", "Volume", -40, 12, 0.5, 0, { unit: "decibels" }), toggleRow(["motion.mute", "Mute", r.mute, (v) => put({ mute: v }, v ? "Muted" : "Unmuted")]), ...(c.track.kind === "audio" ? fadeRows(c, sel, "motion.audio") : [])),
    ...SOUND_FX.map((t) => fxSection(t, c, sel))];
}
function speedTab(c, sel) {
  const set = (v) => { v = clamp(Math.round(v * 100) / 100, 0.05, 100); return quiet(batch("change speed", sel.map((x) => ({ tool: "timeline_set_speed", args: { clip_id: x.id, speed: v, ripple: S.ripple } }))).then(() => toast(`Speed ${v}×`), (e) => toast(e.message, true))); };
  return [section("speed", "Speed", ctl({ id: "motion.speed", label: "Speed", min: 0.1, max: 8, step: 0.05, value: c.speed, def: 1, unit: "times", commit: set }),
    pills("motion.speed", [0.25, 0.5, 1, 1.5, 2, 4], c.speed, set, (v) => `${v}×`),
    h("dl", { class: "facts" }, h("dt", {}, "Length"), h("dd", {}, tc(c.duration)), h("dt", {}, "Source"), h("dd", {}, `${c.in.toFixed(2)}s to ${(c.in + c.duration * c.speed).toFixed(2)}s`)),
    toggleRow(["motion.reverse", "Play backwards", c.raw.reverse, (v) => patchClips(sel, { reverse: v }, v ? "Reversed" : "Playing forwards")]))];
}
const KEYED = [["scale", "Scale", 100, "%"], ["x", "Position X", 100, "%"], ["y", "Position Y", 100, "%"], ["rotation", "Rotation", 1, "°"], ["gain_db", "Volume", 1, " dB"]];
function animTab(c, sel) {
  const ids = sel.map((x) => x.id), t = c.raw.transition_in, kind = t?.kind || "cut", tlen = t ? parseRat(t.duration) : +$("#trLen").value || 0.4;
  const kinds = ["cut", ...(S.fx?.transitions || []).map((x) => x.kind)], apply = (k, d = tlen) => quiet(run("transition_apply", { clip_ids: ids, kind: k, duration: d }, k === "cut" ? "Straight cut" : `${words(k)}, ${d.toFixed(2)}s`));
  const props = KEYED.map((p) => [...p, kfOf(c, p[0])]).filter((p) => p[4].length);
  return { keys: [
    section("keys", "Keyframes",
      !props.length ? h("p", { class: "fine" }, "None yet. The diamond beside Scale, Position, Rotation or Volume adds one at the playhead.") : null,
      ...props.map(([p, label, scale, unit, ks]) => h("div", { class: "kf-group", "data-cm": `motion.keys.${p}` },
        h("div", { class: "kf-line" }, h("b", {}, label), h("div", { class: "kf-track", role: "presentation" }, ...ks.map((k) => h("button", { type: "button", "data-cm": `keyframe.${String(label).toLowerCase().replace(/ /g, "_")}.${k.t.toFixed(2)}`, class: "kf-dot" + (Math.abs(k.t - (S.t - c.start)) < 0.5 / S.fps ? " here" : ""), style: `left:${(k.t / c.duration) * 100}%`, "aria-label": `${label} ${(k.value * scale).toFixed(1)}${unit} at ${k.t.toFixed(2)}s`, title: "Go to this keyframe", onclick: () => seek(c.start + k.t) })))),
        ...ks.map((k, i) => h("div", { class: "kf-row" },
          h("input", { type: "number", class: "num", step: 0.05, min: 0, max: c.duration, value: k.t.toFixed(2), "aria-label": `${label} keyframe ${i + 1} time, seconds`, "data-cm": `motion.keys.${p}.${i}.time`, onchange: (e) => { const list = ks.map((x, j) => ({ time: j === i ? Q.str(Q.frame(clamp(+e.target.value, 0, c.duration))) : x.time, value: x.value, easing: x.easing })); quiet(run("fx_set_keyframes", { clip_id: c.id, property: p, keyframes: list }, "Keyframe moved")); } }),
          h("input", { type: "number", class: "num", step: scale === 1 ? 0.5 : 1, value: +(k.value * scale).toFixed(2), "aria-label": `${label} keyframe ${i + 1} value`, "data-cm": `motion.keys.${p}.${i}.value`, onchange: (e) => { const q = keyCall(c, p, +e.target.value / scale, k.t); quiet(run(q.tool, q.args, "Keyframe changed")); } }),
          h("select", { "aria-label": `${label} keyframe ${i + 1} easing`, "data-cm": `motion.keys.${p}.${i}.easing`, onchange: (e) => { const q = keyCall(c, p, k.value, k.t, e.target.value); quiet(run(q.tool, q.args, "Easing changed")); } }, ...["linear", "ease_in", "ease_out", "ease_in_out"].map((x) => h("option", { value: x, selected: x === k.easing }, words(x)))),
          h("button", { class: "icon-btn mini-btn", type: "button", "aria-label": `Delete ${label} keyframe ${i + 1}`, title: "Delete", "data-cm": `motion.keys.${p}.${i}.delete`, onclick: () => { const q = keyCall(c, p, null, k.t); quiet(run(q.tool, q.args, "Keyframe deleted")); } }, icon("trash"))))))),
  ], moves: [
    section("push", "Slow zoom", h("div", { class: "row" },
      h("button", { class: "btn", type: "button", "data-cm": "motion.push", onclick: () => quiet(run("fx_apply", { clip_ids: ids, effect: { type: "zoom", from: 1, to: 1.12, easing: "ease_in_out" } }, "Slow push in")) }, "Push in"),
      h("button", { class: "btn", type: "button", "data-cm": "motion.punch", onclick: () => quiet(run("fx_apply", { clip_ids: ids, effect: { type: "zoom", from: 1.18, to: 1, easing: "ease_out" } }, "Punch out")) }, "Punch out"),
      effectOf(c, "zoom") ? h("button", { class: "btn btn-quiet", type: "button", "data-cm": "motion.zoom_off", onclick: () => quiet(run("fx_remove", { clip_ids: ids, type: "zoom" }, "Slow zoom removed")) }, "Remove") : null)),
    section("transition", "Transition in", pills("motion.transition", kinds, kind, (k) => apply(k)),
      kind !== "cut" ? ctl({ id: "motion.transition_length", label: "Length", min: 0.1, max: Math.min(3, c.duration), step: 0.05, value: tlen, def: 0.4, unit: "seconds", commit: (v) => apply(kind, clamp(v, 0.05, c.duration)) }) : null),
  ] };
}
/** The parameter rows of one effect. */
function fxParams(prefix, type, c, sel) {
  const cur = { ...defaults(type), ...effectOf(c, type) }, ids = sel.map((x) => x.id);
  const put = (k, v) => quiet(type === "color_grade" ? run("fx_color_grade", { clip_ids: ids, ...Object.fromEntries(BANDS.color_grade.params.map(([p]) => [p, p === k ? v : cur[p] || 0])) }, false) : run("fx_apply", { clip_ids: ids, effect: { ...cur, type, [k]: v } }, false));
  const spec = BANDS[type]?.params;
  if (!spec) return [field(`${prefix}.json`, "Settings", JSON.stringify(effectOf(c, type) || { type }), (v) => { try { quiet(run("fx_apply", { clip_ids: ids, effect: JSON.parse(v) }, false)); } catch { toast("That isn't valid JSON.", true); } })];
  return spec.map((p) => {
    const [k, label] = p, id = `${prefix}.${k}`, kind = p[2];
    if (kind === "color") return colour(id, label, cur[k], (v) => v && put(k, v));
    if (kind === "text") return field(id, label, cur[k], (v) => v && put(k, v), { placeholder: "C:\\luts\\film.cube", spellcheck: "false" });
    if (Array.isArray(kind) || typeof kind === "function") return pick(id, label, Array.isArray(kind) ? kind : kind(), cur[k], (v) => put(k, v));
    return ctl({ id, label, min: p[2], max: p[3], step: p[4], value: cur[k] ?? p[5], def: p[5], commit: (v) => put(k, v) });
  });
}
function fxSection(type, c, sel) {
  const on = !!effectOf(c, type), ids = sel.map((x) => x.id), name = BANDS[type]?.label || words(type);
  return section(`fx_${type}`, name, toggleRow([`motion.fx.${type}`, on ? "On" : "Off", on, (v) => quiet(v ? run("fx_apply", { clip_ids: ids, effect: { ...defaults(type), type } }, `${name} on`) : run("fx_remove", { clip_ids: ids, type }, `${name} off`))]), ...(on ? fxParams(`motion.fx.${type}`, type, c, sel) : []));
}
function adjustTab(c, sel, prefix = "motion") {
  const ids = sel.map((x) => x.id), look = effectOf(c, "look"), lut = effectOf(c, "lut");
  const parts = { colour: [
    section(`${prefix}_grade`, "Colour", ...fxParams(`${prefix}.grade`, "color_grade", c, sel), h("div", { class: "row" }, h("button", { class: "btn btn-quiet", type: "button", "data-cm": `${prefix}.grade.reset`, disabled: !effectOf(c, "color_grade"), onclick: () => quiet(run("fx_remove", { clip_ids: ids, type: "color_grade" }, "Colour reset")) }, "Reset colour"))),
  ], looks: [prefix === "motion" ? section("look", "Look", h("div", { class: "pillset" }, ...looks().map((l) => h("button", { class: "pill", type: "button", title: l.use, "aria-pressed": String(look?.name === l.name), "data-cm": `motion.look.${l.name}`, onclick: () => quiet(look?.name === l.name ? run("fx_remove", { clip_ids: ids, type: "look" }, "Look removed") : run("fx_apply_look", { name: l.name, clip_ids: ids, strength: look?.strength ?? 0.85 })) }, words(l.name)))),
      look ? ctl({ id: "motion.look_strength", label: "Strength", min: 0, max: 1, step: 0.05, value: look.strength, def: 0.85, scale: 100, commit: (v) => quiet(run("fx_apply_look", { name: look.name, clip_ids: ids, strength: clamp(v, 0, 1) })) }) : null) : null,
  ], lut: [
    section(`${prefix}_lut`, "LUT", ...fxParams(`${prefix}.lut`, "lut", c, sel), lut ? h("button", { class: "btn btn-quiet", type: "button", "data-cm": `${prefix}.lut.remove`, onclick: () => quiet(run("fx_remove", { clip_ids: ids, type: "lut" }, "LUT removed")) }, "Remove LUT") : null),
  ] };
  return prefix === "motion" ? parts : Object.values(parts).flat();
}
function fxTab(c, sel) {
  const ids = sel.map((x) => x.id), on = [...new Set((c.raw.effects || []).map((e) => e.type))], rest = Object.keys(S.fx?.effects || BANDS).filter((t) => !on.includes(t));
  return [
    ...on.map((t) => section(`fx_${t}`, BANDS[t]?.label || words(t), ...fxParams(`effect.${t}`, t, c, sel), h("div", { class: "row" }, h("button", { class: "btn btn-quiet", type: "button", "data-cm": `effect.${t}.remove`, onclick: () => quiet(run("fx_remove", { clip_ids: ids, type: t }, `${BANDS[t]?.label || words(t)} removed`)) }, "Remove")))),
    section("fx_add", on.length ? "Add another" : "Add an effect", h("div", { class: "pillset" }, ...rest.filter((t) => t !== "lut" && (hasSound(c) || !SOUND_FX.includes(t))).map((t) => h("button", { class: "pill", type: "button", title: S.fx?.effects?.[t], "data-cm": `effect.${t}.add`, onclick: () => quiet(run("fx_apply", { clip_ids: ids, effect: { ...defaults(t), type: t } }, `${BANDS[t]?.label || words(t)} added`)) }, BANDS[t]?.label || words(t))))),
  ];
}
function textTab(c, sel) {
  const src = c.raw.source, st = src.style, texts = sel.filter((x) => x.type === "text"), put = (patch, msg) => patchClips(texts, { source: { style: patch } }, msg || "Text changed");
  const pos = st.position?.custom ? "custom" : st.position;
  return { type: [
    section("words", "Words", h("textarea", { rows: 3, "aria-label": "Text", "data-cm": "motion.text", onchange: (e) => patchClips([c], { source: { text: e.target.value } }, "Text changed") }, src.text)),
    section("type", "Type", field("motion.text_font", "Font", st.font, (v) => v && put({ font: v }), { list: "fontList" }), h("datalist", { id: "fontList" }, ...["Inter", "Segoe UI", "Arial", "Georgia", "Impact", "Verdana"].map((f) => h("option", { value: f }))),
      ctl({ id: "motion.text_size", label: "Size", min: 0.01, max: 0.3, step: 0.001, value: st.size, def: 0.065, scale: 100, unit: "percent of height", commit: (v) => put({ size: clamp(v, 0.01, 0.3) }) }),
      ctl({ id: "motion.text_tracking", label: "Spacing", min: -5, max: 30, step: 0.5, value: st.tracking || 0, def: 0, commit: (v) => put({ tracking: v }) }),
      toggleRow(["motion.text_bold", "Bold", st.bold, (v) => put({ bold: v })], ["motion.text_italic", "Italic", st.italic, (v) => put({ italic: v })], ["motion.text_upper", "Capitals", st.uppercase, (v) => put({ uppercase: v })]),
      colour("motion.text_color", "Colour", st.color, (v) => v && put({ color: v })), colour("motion.text_highlight", "Accent word", st.highlight_color, (v) => put({ highlight_color: v }), true)),
  ], place: [
    section("textplace", "Place and motion", pick("motion.text_position", "Position", ["top", "center", "bottom", "lower_third", "caption_safe", ...(pos === "custom" ? ["custom"] : [])], pos, (v) => v !== "custom" && put({ position: v })),
      pick("motion.text_animation", "Animation", S.fx?.text_animations || ["none", "fade", "pop", "slide_up", "typewriter", "blur"], st.animation, (v) => put({ animation: v }))),
  ], edge: [
    section("textedge", "Outline and box", ctl({ id: "motion.text_outline", label: "Outline", min: 0, max: 12, step: 0.5, value: st.outline || 0, def: 3, commit: (v) => put({ outline: v }) }), colour("motion.text_outline_color", "Outline colour", st.outline_color, (v) => put({ outline_color: v }), true),
      ctl({ id: "motion.text_shadow", label: "Shadow", min: 0, max: 8, step: 0.5, value: st.shadow || 0, def: 1, commit: (v) => put({ shadow: v }) }), colour("motion.text_box", "Box colour", st.box_color, (v) => put({ box_color: v }), true)),
  ] };
}

// ================================================================= library
/* Tiles you can add or drag. Every tile does something with a real tool: media
   goes on a track, text becomes a title, and an effect, look or transition
   applies to the selection, or to the clip under the playhead. */
function renderPanel(selectionOnly) {
  if (!S.loaded) return;
  const f = S.lib;
  if (f === "assets") selectionOnly || renderAssets();
  else if (f === "audio") selectionOnly || renderAudio();
  else if (f === "text") renderText();
  else if (f === "effects") renderEffects();
  else if (f === "transitions") renderTransitions();
  else if (f === "looks") renderLooks();
  else if (f === "adjust") renderAdjust();
  else if (f === "captions") renderCaptions();
  else if (f === "storyboard") renderBoards();
  else if (selectionOnly) return;
  else if (f === "brief") renderBrief();
  else if (f === "critic") renderCritic();
  else if (f === "export") renderExports();
  else if (f === "settings") renderSettings();
  if (!selectionOnly) renderInspector();
}
const emptyState = (text, action) => h("div", { class: "empty" }, h("p", {}, text), action || null);
const askBtn = (label, msg) => h("button", { class: "btn btn-agent", type: "button", "data-cm": `ask.${String(label).toLowerCase().replace(/[^a-z0-9]+/g, "_")}`, onclick: () => sendToAgent(msg) }, icon("agent"), label);

const chosen = {};
/** The category list down a library panel's left side. */
function cats(name, list) {
  const cur = list.some(([k]) => k === chosen[name]) ? chosen[name] : list[0][0]; chosen[name] = cur;
  fill($(`#${name}Cats`), ...list.map(([k, label, n]) => h("button", { type: "button", role: "tab", "aria-selected": String(k === cur), "data-cm": `${name}.cat.${k}`, onclick: () => { chosen[name] = k; renderPanel(); } }, label, n ? h("span", {}, n) : null)));
  for (const b of $$(`[data-panel="${name}"] [data-cat]`)) b.hidden = b.dataset.cat !== cur;
  return cur;
}
/** What an effect, look or transition would land on. */
function targets(needPicture = true) {
  const ok = (c) => !needPicture || isPicture(c.track.kind);
  const sel = selected().filter(ok); if (sel.length) return sel;
  const under = clipsAt(S.t).filter(ok); const c = under.find((x) => x.track.kind === "video") || under[0]; return c ? [c] : [];
}
const targetLine = (list) => (list.length === 0 ? "Select a clip, or put the playhead on one." : `Applies to ${list.length === 1 ? clipName(list[0]) : plural(list.length, "clip")}${S.sel.size ? "" : ", under the playhead"}`);
function applyTo(list, fn) { if (!list.length) return toast("Select a clip first, or drag this onto one.", true); if (editable(list)) return quiet(fn(list.map((c) => c.id))); }

/** One tile. `drop(at)` says what happens when it lands on the timeline. */
function tile({ cm, name, title, art, meta, badge, added, on, add, addLabel = "Add", drop, len, asset }) {
  const plus = h("button", { class: "tile-add", type: "button", "data-cm": `${cm}.add`, "aria-label": `${addLabel} ${name}`, title: addLabel, onclick: (e) => { e.stopPropagation(); add(); } }, icon("plus"));
  const el = h("li", { class: "tile" + (on ? " on" : ""), "data-cm": cm, title: title || name },
    h("div", { class: "tile-art" }, art, badge ? h("span", { class: "tile-badge" }, badge) : null, added ? h("span", { class: "tile-added" }, "Added") : null, plus),
    h("b", {}, name), meta ? h("span", {}, meta) : null);
  el.addEventListener("dblclick", add);
  el.addEventListener("pointerdown", (e) => { if (e.button === 0 && e.pointerType !== "touch" && !e.target.closest("button")) tileDrag(e, el, { drop, len, name, asset }); });
  return el;
}
function tileDrag(e, el, { drop, len, name, asset }) {
  e.preventDefault(); const ghost = $("#ghost"); let over = null;
  startDrag(e, {
    cursor: "grabbing",
    move(ev) {
      if (ghost.hidden) { ghost.replaceChildren(el.querySelector(".tile-art").cloneNode(true)); const from = el.querySelector("canvas"), to = ghost.querySelector("canvas"); if (from && to) to.getContext("2d").drawImage(from, 0, 0); ghost.hidden = false; }
      ghost.style.transform = `translate(${ev.clientX + 10}px, ${ev.clientY + 10}px)`;
      const hit = document.elementFromPoint(ev.clientX, ev.clientY); over = dropSpot(hit, ev, len, asset); markDrop(over);
    },
    end(ev, moved) {
      ghost.hidden = true; markDrop(null); endDrag(); if (!moved) return;
      if (over?.chat && asset) return Chat.attachAsset(asset);
      if (over && !over.chat) drop(over);
    },
    cancel() { ghost.hidden = true; markDrop(null); endDrag(); },
  });
}
let dropPts = null;
function dropSpot(hit, ev, len, asset) {
  if (hit?.closest("#director")) return { chat: true };
  if (!hit?.closest("#tlScroll")) { dropPts = null; return null; }
  dropPts ||= snapPoints(); let time = onFrame(timeAt(ev.clientX)); if (len) time = Math.max(0, time + snapBy(dropPts, [time, time + len], ev.altKey));
  const c = hit.closest(".clip"), L = laneAt(ev.clientX, ev.clientY); edgeScroll(ev.clientX);
  return { time, clip: c && S.clips.get(c.dataset.clip), track: L?.track, len };
}
function markDrop(o) {
  $$(".drop-on").forEach((x) => x.classList.remove("drop-on")); $("#chatVeil").hidden = !o?.chat; const line = $("#insLine"); line.hidden = true;
  if (!o || o.chat) return showSnap(null);
  if (o.len) { const L = T.lanes.get(o.track?.id)?.lane; if (L) { line.hidden = false; line.style.transform = `translate(${o.time * S.pps}px, ${T.lanesEl.offsetTop + L.offsetTop}px)`; L.classList.add("drop-on"); } } else if (o.clip) T.nodes.get(o.clip.id)?.el.classList.add("drop-on");
}

// ---------------------------------------------------------------- media
const usedAssets = () => new Set([...S.clips.values()].map((c) => c.asset?.id).filter(Boolean));
const isRef = (a) => a.license?.id === "Reference";
function assetArt(a) {
  if (a.kind === "audio" || !a.analysis?.thumbnail) { const cv = h("canvas", { width: 160, height: 90, class: "tile-wave", "aria-hidden": "true" }); const box = h("div", { class: "tile-ph" }, icon(a.kind === "audio" ? "audio" : "film"), cv); if (a.kind === "audio") tileWave(a, cv, box); return box; }
  const own = a.kind === "image" && a.path && !/^([a-z]:|[\\/])/i.test(a.path) ? `/files/${a.path.split(/[\\/]/).map(encodeURIComponent).join("/")}` : null;
  return h("img", { src: `/files/${a.analysis.thumbnail}`, alt: "", loading: "lazy", draggable: "false", onerror: (e) => { if (own && !e.target.dataset.own) { e.target.dataset.own = "1"; e.target.src = own; } else e.target.replaceWith(h("div", { class: "tile-ph" }, icon("film"))); } });
}
function tileWave(a, cv, box, tries = 0) {
  const w = Media.wave(a); if (!w) { if (tries < 12 && Media.has.waveform !== false) setTimeout(() => cv.isConnected && tileWave(a, cv, box, tries + 1), 300); return; }
  const g = cv.getContext("2d"), n = 80; g.fillStyle = "#6fc3d6"; box.classList.add("has-wave");
  for (let i = 0; i < n; i++) { let v = 0; for (let j = Math.floor((i / n) * w.peaks.length), e = Math.floor(((i + 1) / n) * w.peaks.length); j < e; j++) v = Math.max(v, w.peaks[j]); const hh = Math.max(2, v * 70); g.fillRect(i * 2, 45 - hh / 2, 1.3, hh); }
}
const clock2 = (s) => { s = Math.round(s); return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`; };
const assetLen = (a) => (a.kind === "image" ? 3 : a.duration ? parseRat(a.duration) : 3);
const addAsset = (a) => quiet(run(a.kind === "audio" ? "audio_add_music" : "timeline_add_clip", { asset_id: a.id }));
function dropAsset(a, { time, track }) {
  const kind = a.kind === "audio" ? "audio" : "video", fits = track && !track.locked && compatible(track.kind, kind);
  const args = { asset_id: a.id, start: Q.str(Q.frame(time)), ...(fits ? { track_id: track.id } : { track_kind: kind === "video" && track?.kind === "text" ? "overlay" : kind }), ...(fits && track === mainTrack() && S.ripple ? { ripple: true } : {}) };
  return quiet(run("timeline_add_clip", args));
}
const assetTile = (a, used) => tile({ cm: `asset.${a.id}`, name: a.name, title: `${a.name}${a.license?.id ? `, ${a.license.id}` : ""}`, art: assetArt(a), badge: a.kind === "image" ? "Photo" : a.duration ? clock2(parseRat(a.duration)) : null, added: used.has(a.id), addLabel: a.kind === "audio" ? "Add as music" : "Add to timeline", add: () => addAsset(a), drop: (o) => dropAsset(a, o), len: assetLen(a), asset: a });
function renderAssets() {
  const all = [...S.assets.values()], n = (k) => all.filter((a) => a.kind === k).length;
  const cat = cats("assets", [["project", "Project", all.length], ["video", "Video", n("video")], ["image", "Photos", n("image")], ["audio", "Audio", n("audio")], ["stock", "Free stock"]]);
  for (const b of $$('[data-panel="assets"] [data-cat]')) b.hidden = (b.dataset.cat === "stock") !== (cat === "stock");
  if (cat === "stock") return;
  $("#binCrumb").textContent = { project: "Project media", video: "Project media / Video", image: "Project media / Photos", audio: "Project media / Audio" }[cat];
  const q = $("#binFilter").value.trim().toLowerCase(), sort = $("#binSort").value, used = usedAssets();
  let list = all.filter((a) => (cat === "project" || a.kind === cat) && (!q || `${a.name} ${(a.tags || []).join(" ")} ${a.kind}`.toLowerCase().includes(q)));
  if (sort === "added") list.reverse(); else if (sort === "name") list.sort((a, b) => a.name.localeCompare(b.name)); else list.sort((a, b) => assetLen(b) - assetLen(a));
  $("#binFilter").hidden = $(".bin-bar").hidden = !all.length;
  fill($("#assetGrid"), ...(list.length ? list.map((a) => assetTile(a, used)) : [h("li", { class: "whole" }, emptyState(!all.length ? "No media yet. Import files, paste a folder path, or look through free stock." : q ? `Nothing here matches "${q}".` : "Nothing of this kind yet."))]));
}
$("#binFilter").addEventListener("input", () => renderAssets()); $("#binSort").addEventListener("change", () => renderAssets());
$("#importForm").addEventListener("submit", (e) => {
  e.preventDefault(); const p = e.target.path.value.trim(); if (!p) return;
  busy(e.submitter, async () => { await run("assets_import", { paths: [p] }); e.target.path.value = ""; $("#importNote").hidden = true; });
});
$("#searchForm").addEventListener("submit", (e) => {
  e.preventDefault(); const q = e.target.q.value.trim(); if (!q) return; const ul = $("#hits"); ul.replaceChildren(h("li", { class: "skeleton" }), h("li", { class: "skeleton" }), h("li", { class: "skeleton" }));
  busy(e.submitter, async () => {
    let r; try { r = await tool("assets_search", { query: q, kind: e.target.kind.value }); } catch (err) { ul.replaceChildren(h("li", {}, emptyState(err.message, h("button", { class: "btn", type: "button", "data-cm": "assets.search_retry", onclick: () => $("#searchForm").requestSubmit() }, "Try again")))); return; }
    const hits = Array.isArray(r.data) ? r.data : r.data?.hits || [];
    fill(ul, ...(hits.length ? hits.map((x, i) => h("li", { class: "hit" },
      x.thumbnail ? h("img", { src: x.thumbnail, alt: "", loading: "lazy", referrerpolicy: "no-referrer" }) : h("div", { class: "tile-ph" }, icon("film")),
      h("div", {}, h("b", {}, x.title || x.ref), h("span", {}, [x.kind, x.duration && secs(x.duration), x.size, x.license, x.commercial_ok ? "commercial use OK" : "non-commercial"].filter(Boolean).join(" · "))),
      h("button", { class: "btn", type: "button", "data-cm": `assets.hit.${i}.get`, onclick: (ev) => busy(ev.currentTarget, () => run("assets_fetch", { refs: [x.ref] })) }, "Get"))) : [h("li", {}, emptyState("No results. Try concrete nouns, such as rainy street or hands typing."))]));
  });
});

// Uploads: files dropped on the page or picked. Three at a time would starve
// the preview, so they go one after another.
const uploads = [];
/** POST a file, reporting progress. Resolves with the server's JSON. */
function sendFile(file, query, onProgress, signal) {
  return new Promise((ok, bad) => {
    const x = new XMLHttpRequest(); x.open("POST", `/api/upload?name=${encodeURIComponent(file.name)}${query}`); x.setRequestHeader("content-type", "application/octet-stream");
    x.upload.onprogress = (e) => e.lengthComputable && onProgress(e.loaded / e.total); x.onerror = () => bad(new Error("The upload was interrupted.")); x.onabort = () => bad(new Error("Cancelled"));
    x.onload = () => { let j = {}; try { j = JSON.parse(x.responseText); } catch { /* not JSON */ } x.status < 300 ? ok(j) : bad(Object.assign(new Error(j.error || `The server answered ${x.status}.`), { status: x.status, missing: x.status === 404 && /^no route/.test(j.error || "no route") })); };
    signal?.addEventListener("abort", () => x.abort()); x.send(file);
  });
}
let uploadChain = Promise.resolve();
function importFiles(files, at) {
  files = [...files]; if (!files.length) return; if (!S.open) return toast("Open or create a project first.", true);
  if (!at) setFrame("assets");
  for (const file of files) { const u = { file, p: 0, state: "waiting" }; uploads.push(u); uploadChain = uploadChain.then(() => importOne(u, at)); } drawUploads();
}
async function importOne(u, at) {
  u.state = "sending"; drawUploads();
  try {
    const r = await sendFile(u.file, "", (p) => { u.p = p; drawUploads(); });
    // A file that arrived but can't be read answers 200 with nothing imported.
    if (r.data?.errors?.length && !r.data.assets?.length) throw Object.assign(new Error(/cannot read media/.test(r.data.errors[0]) ? "This file can't be read. It may be damaged or cut off." : String(r.data.errors[0])), { status: 415 });
    uploads.splice(uploads.indexOf(u), 1); drawUploads(); await refresh();
    const ids = (r.data?.assets || r.data?.imported || r.assets || []).map((a) => a.id || a), a = S.assets.get(ids[0]) || [...S.assets.values()].find((x) => x.name === u.file.name || u.file.name.startsWith(x.name)); toast(`Imported ${u.file.name}`);
    if (at && a) { await dropAsset(a, at); at.time += assetLen(a); }
  } catch (e) {
    if (e.missing) { uploads.length = 0; const n = $("#importNote"); n.hidden = false; n.textContent = "This server can't take dropped files yet. Paste the file or folder path above instead; the file stays where it is."; setFrame("assets"); chosen.assets = "project"; renderAssets(); $("#importForm").path.focus(); } else { u.state = "failed"; u.error = e.message; u.final = e.status === 413 || e.status === 415; }
    drawUploads();
  }
}
const drawUploads = perFrame(() => fill($("#uploads"), ...uploads.map((u, i) => h("li", { class: u.state }, h("span", {}, u.file.name), u.state === "failed" ? h("span", { class: "err" }, u.error) : h("progress", { max: 1, value: u.p, "aria-label": `Importing ${u.file.name}` }), u.state === "failed" ? h("button", { class: "icon-btn", type: "button", "aria-label": `Dismiss ${u.file.name}`, title: "Dismiss", "data-cm": `assets.upload.${i}.dismiss`, onclick: () => { uploads.splice(uploads.indexOf(u), 1); drawUploads(); } }, icon("close")) : null, u.state === "failed" && !u.final ? h("button", { class: "btn", type: "button", "data-cm": `assets.upload.${i}.retry`, onclick: () => { u.p = 0; uploadChain = uploadChain.then(() => importOne(u)); } }, "Retry") : null))));
$("#uploadBtn").onclick = () => $("#fileInput").click(); $("#fileInput").onchange = (e) => { importFiles(e.target.files); e.target.value = ""; };
// Dropping: the chat attaches, everywhere else imports, the timeline also places.
const hasFiles = (e) => [...(e.dataTransfer?.types || [])].includes("Files");
let veilOff;
addEventListener("dragover", (e) => { if (!hasFiles(e)) return; e.preventDefault(); e.dataTransfer.dropEffect = "copy"; const chat = !!e.target.closest?.("#director"); $("#chatVeil").hidden = !chat; $("#dropVeil").hidden = chat || !S.open; clearTimeout(veilOff); veilOff = setTimeout(noVeil, 180); });
const noVeil = () => { $("#chatVeil").hidden = $("#dropVeil").hidden = true; };
addEventListener("drop", (e) => {
  if (!hasFiles(e)) return; e.preventDefault(); noVeil(); const files = e.dataTransfer.files;
  if (e.target.closest?.("#director")) return Chat.attachFiles(files);
  importFiles(files, e.target.closest?.("#tlScroll") ? { time: onFrame(timeAt(e.clientX)), track: laneAt(e.clientX, e.clientY)?.track } : null);
});

// ---------------------------------------------------------------- audio
function renderAudio() {
  const sounds = [...S.assets.values()].filter((a) => a.kind === "audio"), cat = cats("audio", [["mixer", "Mixer"], ["effects", "Sound effects"], ["sounds", "Your audio", sounds.length]]), used = usedAssets();
  if (cat === "effects") return renderSfx();
  if (cat === "mixer") renderMixer(); else fill($("#soundGrid"), ...(sounds.length ? sounds.map((a) => assetTile(a, used)) : [h("li", { class: "whole" }, emptyState("No music or sound yet.", h("button", { class: "btn", type: "button", "data-cm": "audio.find", onclick: () => { chosen.assets = "stock"; $("#searchForm").kind.value = "audio"; setFrame("assets"); } }, "Find free music")))]));
}
/** One-shot sounds: click to add at the playhead. */
function renderSfx() {
  loadFx(); const list = S.fx?.sounds || [], missing = list.reduce((n, s) => n + s.of - s.real, 0);
  const need = () => { if (S.open && dur() > 0) return true; toast("Add a clip to the timeline first.", true); };
  const add = (s, at) => need() && quiet(run("audio_add_sfx", { sound: s.name, at }, `${words(s.name)} added at ${tc(at)}`));
  fill($("#sfxBar"),
    h("button", { class: "btn", type: "button", "data-cm": "audio.sfx.auto", title: "Put sounds on titles, transitions, punch-ins and pictures. Running it again replaces them.", onclick: (e) => need() && busy(e.currentTarget, () => run("audio_add_sfx", { auto: true })) }, "Add to the whole edit"),
    missing ? h("button", { class: "btn btn-quiet", type: "button", "data-cm": "audio.sfx.get", title: "Free recordings (CC0), about 5 MB, kept on this computer", onclick: (e) => busy(e.currentTarget, async () => { const r = await run("audio_get_sounds", {}); S.fx.sounds = r.data.sounds; renderPanel(); }) }, `Get ${missing} real recordings`) : null);
  fill($("#sfxGrid"), ...list.map((s) => tile({ cm: `audio.sfx.${s.name}`, name: words(s.name), title: s.use, art: h("div", { class: "tile-ph" }, icon("speaker")), add: () => add(s, S.t), addLabel: "Add at the playhead", drop: (o) => add(s, o.t ?? o.time ?? S.t) })));
}
function renderMixer() {
  const tracks = S.tracks.filter((t) => t.kind === "audio" || t.kind === "video"), box = $("#mixer");
  if (!tracks.length) return fill(box, emptyState("No audio yet. Add music, or footage with sound."));
  const lt = S.p.settings.loudness_target;
  fill(box, ...tracks.map((tr) => { const out = h("output", { class: "db" }, `${(tr.gain_db || 0).toFixed(1)} dB`); return h("div", { class: "strip", "data-cm": `audio.${tr.id}` },
    h("b", {}, tr.name), h("span", { class: "role" }, tr.role || tr.kind), out,
    h("button", { class: "icon-btn mini-btn" + (tr.muted ? " off" : ""), type: "button", "data-cm": `audio.${tr.id}.mute`, "aria-label": `${tr.muted ? "Unmute" : "Mute"} ${tr.name}`, title: tr.muted ? "Unmute" : "Mute", onclick: () => setTrack(tr, { muted: !tr.muted }) }, icon(tr.muted ? "mute" : "speaker")),
    h("input", { type: "range", min: -30, max: 12, step: 0.5, value: tr.gain_db || 0, "aria-label": `${tr.name} volume, decibels`, "data-cm": `audio.${tr.id}.gain`, oninput: (e) => (out.textContent = `${(+e.target.value).toFixed(1)} dB`), onchange: (e) => setTrack(tr, { gain_db: +e.target.value }) })); }),
    h("h3", {}, "Loudness"), h("div", { class: "pillset" }, ...[[-14, "Social"], [-16, "Web"], [-23, "Broadcast"]].map(([v, l]) => h("button", { class: "pill", type: "button", "aria-pressed": String(Math.abs(lt - v) < 0.1), "data-cm": `audio.lufs.${-v}`, onclick: () => quiet(run("audio_normalize", { target_lufs: v })) }, `${l} −${-v}`))),
    h("h3", {}, "Music under speech"), h("div", { class: "row" }, h("button", { class: "btn", type: "button", "data-cm": "audio.duck_on", onclick: () => quiet(run("audio_duck", { enabled: true })) }, "Lower it"), h("button", { class: "btn btn-quiet", type: "button", "data-cm": "audio.duck_off", onclick: () => quiet(run("audio_duck", { enabled: false })) }, "Leave it")));
}

// ---------------------------------------------------------------- text
const TEXT_KINDS = { hook: ["Hook", "Stop the scroll"], title: ["Title", "Your title"], subtitle: ["Subtitle", "A short line under it"], lower_third: ["Lower third", "Name, role"], quote: ["Quote", "Something worth repeating"], cta: ["Call to action", "Try it today"], chapter: ["Chapter", "Part one"], boxed: ["Boxed", "Key point"], plain: ["Plain", "Text"] };
function renderText() {
  loadFx(); cats("text", [["styles", "Styles"], ["cards", "Colour cards"]]);
  const cat = chosen.text, words2 = $("#textDraft").value.trim(); $("#textDraft").closest("label").hidden = cat === "cards";
  if (cat === "cards") {
    const add = (color, time) => quiet(run("timeline_add_color", { color, duration: 2, ...(time != null && { start: Q.str(Q.frame(time)) }) }));
    return fill($("#textGrid"), ...[["Black", "#000000"], ["White", "#FFFFFF"], ["Ink", "#1B2430"], ["Teal", "#0F766E"], ["Amber", "#D97706"], ["Coral", "#E2584A"]].map(([n, c]) => tile({ cm: `text.card.${n.toLowerCase()}`, name: n, art: h("div", { class: "tile-ph", style: `background:${c}` }), badge: "2 s", addLabel: "Add card", add: () => add(c), drop: (o) => add(c, o.time), len: 2 })));
  }
  const add = (k, time) => quiet(run("timeline_add_text", { text: words2 || TEXT_KINDS[k]?.[1] || "Text", preset: k, start: Q.str(Q.frame(time)) }));
  fill($("#textGrid"), ...(S.fx?.text_presets || Object.keys(TEXT_KINDS)).map((k) => tile({ cm: `text.${k}`, name: TEXT_KINDS[k]?.[0] || words(k), art: h("div", { class: `tile-text tt-${k}` }, h("span", {}, words2 || TEXT_KINDS[k]?.[1] || "Text")), addLabel: "Add at the playhead", add: () => add(k, S.t), drop: (o) => add(k, o.time), len: 3 })));
}
$("#textDraft").addEventListener("input", perFrame(() => renderText()));

// ---------------------------------------------------------------- effects, transitions, looks
/** A still of the target clip, so tiles show your own footage. */
function sampleUrl(list) { const a = list[0]?.asset || [...S.assets.values()].find((x) => x.analysis?.thumbnail); return a?.analysis?.thumbnail ? `/files/${a.analysis.thumbnail}` : null; }
const sample = (url, cls, style) => h("div", { class: `tile-fx ${cls}`, style }, url ? h("img", { src: url, alt: "", draggable: "false" }) : h("i", {}));
const FX_GROUPS = { picture: ["blur", "sharpen", "vignette", "film_grain", "letterbox", "chroma_key"], motion: ["zoom", "shake", "glitch"], sound: ["audio_eq", "denoise"] };
const punchIn = () => quiet(run("fx_punch_in", { at: S.t }));
const hideJumpCuts = () => quiet(run("timeline_hide_jump_cuts", {}));
function splitScreen() {
  const used = usedAssets(), list = [...S.assets.values()].filter((a) => a.kind !== "audio" && a.license?.id !== "Reference"), a = list.find((x) => !used.has(x.id)) || list.at(-1);
  if (list.length < 2) return toast("Import the picture or video to show next to the speaker first.", true);
  return quiet(run("timeline_split_screen", { asset_id: a.id, at: S.t }));
}
const REEL = [
  ["punch_in", "Punch in", "A fast zoom that lands at the playhead, holds, and eases back", punchIn],
  ["split_screen", "Split screen", "Show a picture or video that is not in the edit yet; the speaker moves to the other half", splitScreen],
  ["hide_jump_cuts", "Hide jump cuts", "Frame every other piece of a cut-up recording tighter, so the cuts look meant", hideJumpCuts],
];
function renderEffects() {
  loadFx(); const cat = cats("effects", [["picture", "Picture"], ["motion", "Motion"], ["reel", "Reel"], ["sound", "Sound"]]), list = targets(cat !== "sound"), url = sampleUrl(list);
  $("#fxTarget").textContent = targetLine(list);
  if (cat === "reel") { $("#fxTarget").textContent = "Moves for talking to camera"; return void fill($("#fxGrid"), ...REEL.map(([k, name, title, run]) => tile({ cm: `effects.${k}`, name, title, art: h("div", { class: "tile-ph" }, icon({ punch_in: "full", split_screen: "panel", hide_jump_cuts: "clip" }[k])), add: run, addLabel: name, drop: run }))); }
  const apply = (t, l) => applyTo(l, (ids) => run("fx_apply", { clip_ids: ids, effect: { ...defaults(t), type: t } }, `${BANDS[t].label} added`));
  fill($("#fxGrid"), ...FX_GROUPS[cat].filter((t) => !S.fx || t in S.fx.effects).map((t) => tile({ cm: `effects.${t}`, name: BANDS[t].label, title: S.fx?.effects[t], on: list.some((c) => effectOf(c, t)), art: cat === "sound" ? h("div", { class: "tile-ph" }, icon("speaker")) : sample(url, `fx-${t}`), add: () => apply(t, targets(cat !== "sound")), drop: (o) => (o.clip ? apply(t, [o.clip]) : toast("Drop an effect onto a clip.", true)) })));
}
function renderTransitions() {
  loadFx(); const cat = cats("transitions", [["all", "All"], ["soft", "Soft"], ["moving", "Moving"], ["bold", "Bold"]]), list = targets(), url = sampleUrl(list);
  $("#trTarget").textContent = list.length ? `${targetLine(list)}, where it starts` : targetLine(list);
  const group = (k) => (/dissolve|fade|blur|burn/.test(k) ? "soft" : /slide|whip|wipe|zoom/.test(k) ? "moving" : "bold");
  const apply = (k, l) => applyTo(l, (ids) => run("transition_apply", { clip_ids: ids, kind: k, duration: clamp(+$("#trLen").value || 0.4, 0.05, 5) }, `${words(k)} added`));
  fill($("#trGrid"), ...[{ kind: "cut", use: "A straight cut. Removes the transition." }, ...(S.fx?.transitions || [])].filter((t) => cat === "all" || group(t.kind) === cat).map((t) => tile({ cm: `transitions.${t.kind}`, name: words(t.kind), title: t.use, on: list.some((c) => (c.raw.transition_in?.kind || "cut") === t.kind), art: h("div", { class: `tile-tr tr-${t.kind}` }, h("i", { class: "a" }), h("i", { class: "b" }, url ? h("img", { src: url, alt: "", draggable: "false" }) : null)), add: () => apply(t.kind, targets()), drop: (o) => (o.clip ? apply(t.kind, [o.clip]) : toast("Drop a transition onto the clip it should lead into.", true)) })));
}
// Rough CSS stand-ins, for telling looks apart in the grid. The player shows the real grade.
const LOOK_CSS = { teal_orange: "saturate(1.25) contrast(1.1) sepia(.18) hue-rotate(-8deg)", warm_film: "sepia(.3) saturate(1.1) brightness(1.05)", cool_night: "saturate(.8) hue-rotate(18deg) brightness(.82) contrast(1.1)", bleach_bypass: "saturate(.35) contrast(1.35)", noir: "grayscale(1) contrast(1.35)", vintage_fade: "sepia(.35) contrast(.85) brightness(1.08)", vibrant_pop: "saturate(1.6) contrast(1.1)", matte_pastel: "saturate(.75) contrast(.8) brightness(1.12)", golden_hour: "sepia(.45) saturate(1.5) brightness(1.05)", moody_green: "sepia(.3) hue-rotate(45deg) saturate(.8) brightness(.85)", clean_doc: "contrast(1.04)", neon_cyber: "saturate(1.7) hue-rotate(-25deg) contrast(1.15)" };
const LOOK_GROUPS = { all: [], cinema: ["teal_orange", "bleach_bypass", "noir", "moody_green", "cool_night"], warm: ["warm_film", "golden_hour", "vintage_fade"], clean: ["clean_doc", "vibrant_pop", "matte_pastel", "neon_cyber"] };
function renderLooks() {
  loadFx(); const cat = cats("looks", [["all", "All"], ["cinema", "Cinema"], ["warm", "Warm"], ["clean", "Clean and bright"]]), list = targets(), url = sampleUrl(list), amount = () => +$("#lookAmt").value;
  $("#lookTarget").textContent = targetLine(list);
  const apply = (n, l) => applyTo(l, (ids) => run("fx_apply_look", { name: n, clip_ids: ids, strength: amount() }));
  fill($("#lookGrid"), h("li", { class: "tile" + (list.length && !list.some((c) => effectOf(c, "look")) ? " on" : ""), "data-cm": "looks.none" }, h("div", { class: "tile-art" }, sample(url, ""), h("button", { class: "tile-add", type: "button", "data-cm": "looks.none.add", "aria-label": "Remove the look", title: "Remove the look", onclick: () => applyTo(targets(), (ids) => run("fx_remove", { clip_ids: ids, type: "look" }, "Look removed")) }, icon("reset"))), h("b", {}, "None")),
    ...looks().filter((l) => cat === "all" || LOOK_GROUPS[cat].includes(l.name)).map((l) => tile({ cm: `looks.${l.name}`, name: words(l.name), title: l.use, on: list.some((c) => effectOf(c, "look")?.name === l.name), art: sample(url, "", `filter:${LOOK_CSS[l.name] || "none"}`), add: () => apply(l.name, targets()), drop: (o) => (o.clip ? apply(l.name, [o.clip]) : toast("Drop a look onto a clip.", true)) })));
}
$("#lookAmt").addEventListener("input", (e) => ($("#lookOut").textContent = `${Math.round(e.target.value * 100)}%`));
function renderAdjust() {
  loadFx(); const cat = cats("adjust", [["one", "This clip"], ["all", "Whole video"]]), main = (mainTrack()?.clips || []), list = cat === "all" ? main : targets();
  fill($("#adjustView"), h("p", { class: "target" }, cat === "all" ? `Applies to all ${plural(main.length, "clip")} on the main track` : targetLine(list)), ...(list.length ? adjustTab(list[0], list, "adjust").filter(Boolean) : []));
}

// ================================================================= project pages
function renderBrief() {
  const b = S.p?.brief || {}, f = $("#briefForm");
  for (const k of ["goal", "platform", "tone", "audience"]) if (document.activeElement !== f[k]) f[k].value = b[k] || "";
  if (document.activeElement !== f.target_duration) f.target_duration.value = b.target_duration ? Math.round(parseRat(b.target_duration)) : "";
  fill($("#planView"), ...(S.plan ? [h("h3", {}, "Edit plan"), h("p", {}, S.plan)] : [])); renderRefs();
}
let refSig = "";
async function renderRefs() {
  const list = $("#refList"), sig = [...S.assets.values()].filter(isRef).map((a) => a.id).join(); if (!sig) { refSig = ""; return list.replaceChildren(); } if (sig === refSig && list.firstChild) return;
  let refs; try { refs = (await tool("reference_list")).data.references; } catch { return; } refSig = refs.every((r) => r.profile) ? sig : "";
  list.replaceChildren(...refs.map((r) => h("li", { "data-cm": `brief.reference.${r.asset_id}` }, h("strong", {}, r.name.replace(/^Reference: /, "")), h("p", {}, r.profile?.description || "Measuring…"),
    h("div", { class: "row" }, askBtn("Match my edit to it", `Study the reference "${r.name}" (reference_list) and re-cut this project to follow its pacing and rhythm, then run review_compare_reference and the critic.`)))));
}
$("#refForm").addEventListener("submit", (e) => {
  e.preventDefault(); const src = e.target.source.value.trim(); if (!src) return; if (!S.open) return toast("Open or create a project first.", true);
  toast("Studying the reference. Long videos take a minute."); busy(e.submitter, async () => { await run("reference_add", { source: src }); e.target.source.value = ""; refresh(); });
});
function briefArgs() {
  const f = $("#briefForm"), a = { goal: f.goal.value.trim() };
  if (f.platform.value) a.platform = f.platform.value; if (f.target_duration.value) a.target_duration = +f.target_duration.value; if (f.tone.value.trim()) a.tone = f.tone.value.trim(); if (f.audience.value.trim()) a.audience = f.audience.value.trim(); return a;
}
$("#briefForm").addEventListener("submit", (e) => { e.preventDefault(); const a = briefArgs(); if (!a.goal) return toast("Write the goal first: what must the video do?", true); busy(e.submitter || $("[data-cm='brief.save']"), () => run("project_set_brief", a, "Brief saved")); });
$("#briefDirect").onclick = async () => {
  const a = briefArgs(); if (!a.goal) return toast("Write the goal first: what must the video do?", true); if (S.open) await quiet(run("project_set_brief", a, false));
  sendToAgent(`Edit this project to the brief: ${a.goal}${a.platform ? ` for ${a.platform}` : ""}${a.target_duration ? `, about ${a.target_duration}s` : ""}${a.tone ? `, tone: ${a.tone}` : ""}. Plan first, then cut, review and fix until the critic passes.`);
};

// Panels are keyed by clip: an edit refetches only the pictures it changed.
const boards = new Map();
const seen = new IntersectionObserver((es) => { for (const e of es) if (e.isIntersecting) { const b = e.target._b; if (b && b.want !== b.have) { b.have = b.want; b.img.src = b.want; } } }, { root: $("#workBody"), rootMargin: "300px" });
function renderBoards() {
  const list = $("#boards"), clips = mainTrack()?.clips || []; $("#sbHint").textContent = clips.length ? `${plural(clips.length, "shot")} · ${secs(dur())}` : "";
  if (!clips.length) { boards.clear(); return list.replaceChildren(h("li", { class: "whole" }, emptyState("No shots yet. Each clip on the main track becomes a numbered panel here.", askBtn("Assemble a first cut", "Assemble a first cut from the imported media, then show me the storyboard.")))); }
  const keep = new Set(clips.map((c) => c.id)); for (const [id, b] of boards) if (!keep.has(id)) { seen.unobserve(b.el); boards.delete(id); }
  list.replaceChildren(...clips.map((c, i) => {
    let b = boards.get(c.id);
    if (!b) {
      const img = h("img", { alt: "", onload: (e) => e.target.parentNode.classList.remove("loading"), onerror: (e) => e.target.parentNode.classList.replace("loading", "failed") }), no = h("span", { class: "shotno" }), cap = h("div", { class: "board-cap" });
      b = { img, no, cap, el: h("li", { class: "board", tabindex: "0", role: "button" }, h("div", { class: "board-frame loading" }, img, no), cap) }; b.el._b = b; const go = () => { const x = S.clips.get(c.id); if (x) { select(x.id); seek(x.start); reveal(x.start, x.end); } };
      b.el.onclick = go; b.el.onkeydown = (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); e.stopPropagation(); go(); } }; boards.set(c.id, b);
    }
    const sig = JSON.stringify([c.raw, S.p.settings.width, S.p.settings.height]);
    if (b.sig !== sig) { b.sig = sig; b.want = `/api/frame?t=${onFrame(c.start + Math.min(c.duration / 2, 1.5)).toFixed(3)}&scale=0.3&h=${S.hash}`; seen.unobserve(b.el); seen.observe(b.el); }
    b.el.className = "board" + (S.sel.has(c.id) ? " selected" : "") + (S.touched.has(c.id) ? " touched" : ""); b.el.dataset.cm = `board.${i + 1}`; b.el.setAttribute("aria-label", `Shot ${i + 1}: ${clipName(c)}`); b.no.textContent = i + 1;
    b.cap.replaceChildren(h("b", {}, clipName(c)), h("span", {}, `${tc(c.start).slice(3)} · ${secs(c.duration)}${c.raw.transition_in ? " · " + words(c.raw.transition_in.kind) : ""}`)); return b.el;
  }));
}

let editWord = null;
function renderCaptions() {
  const box = $("#captionsView"), caps = S.p?.captions || []; if (editWord && box.contains(document.activeElement) && document.activeElement.matches(".word-edit input")) return;
  if (!caps.length) return fill(box, emptyState("No captions yet. Speech becomes captions timed to each word.", askBtn("Transcribe and caption", "Transcribe the speech in this project and add karaoke captions inside the caption-safe area.")));
  fill(box, ...caps.map((ct) => {
    const st = ct.style || {}, style = (args, msg) => quiet(run("text_style_captions", { captions_id: ct.id, ...args }, msg || "Captions changed"));
    const save = (list, msg) => quiet(run("text_set_words", { captions_id: ct.id, words: list.map((w) => ({ text: w.text, start: w.start, end: w.end })) }, msg));
    return h("div", { class: "cap-track" }, h("h3", {}, `${ct.name}, ${plural(ct.words.length, "word")}`),
      h("div", { class: "pillset" }, ...(S.fx?.caption_presets || ["karaoke", "pop", "phrase", "bold_box"]).map((p) => h("button", { class: "pill", type: "button", "aria-pressed": String(p === st.preset), "data-cm": `captions.preset.${p}`, onclick: () => style({ preset: p }) }, words(p)))),
      section(`cap_${ct.id}`, "Style", st.size != null ? ctl({ id: "captions.size", label: "Size", min: 0.02, max: 0.12, step: 0.002, value: st.size, def: 0.05, scale: 100, commit: (v) => style({ size: v }) }) : null, colour("captions.color", "Colour", st.color, (v) => v && style({ color: v })), colour("captions.highlight", "Spoken word", st.highlight_color, (v) => v && style({ highlight_color: v })), toggleRow(["captions.uppercase", "Capitals", st.uppercase, (v) => style({ uppercase: v })], ["captions.hidden", "Hidden", ct.hidden, (v) => style({ hidden: v })])),
      h("p", { class: "fine" }, "Click a word to go to it. Double-click, or press Enter on it, to correct it."),
      h("div", { class: "words", "data-cm": `captions.words.${ct.id}` }, ...ct.words.map((w, i) => {
        const s = parseRat(w.start), key = `${ct.id}:${i}`;
        if (editWord === key) { const inp = h("input", { value: w.text, "aria-label": "Correct this word", "data-cm": "captions.word_input" }); const done = (ok) => { if (editWord !== key) return; editWord = null; const v = inp.value.trim(); if (ok && v !== w.text) save(v ? ct.words.map((x, j) => (j === i ? { ...x, text: v } : x)) : ct.words.filter((_, j) => j !== i), v ? "Word corrected" : "Word removed"); renderCaptions(); }; inp.onkeydown = (e) => { e.stopPropagation(); if (e.key === "Enter") done(true); else if (e.key === "Escape") done(false); }; inp.onblur = () => done(true); setTimeout(() => { inp.focus(); inp.select(); }); return h("span", { class: "word-edit" }, inp); }
        const edit = () => { editWord = key; renderCaptions(); };
        return h("button", { class: "word" + (S.t >= s && S.t < parseRat(w.end) ? " now" : ""), type: "button", title: tc(s), "data-cm": `captions.word.${i}`, onclick: () => seek(s + 0.01), ondblclick: edit, onkeydown: (e) => { if (e.key === "Enter") { e.preventDefault(); e.stopPropagation(); edit(); } } }, w.text);
      })));
  }));
}

function renderCritic() {
  const box = $("#criticView"), r = S.critic;
  if (!r) return fill(box, emptyState("The critic measures pacing, the hook, caption safety, loudness, licences and platform rules, and says how to fix each finding."));
  const cells = Object.entries(r.metrics || {}).filter(([, v]) => typeof v === "number" || typeof v === "string").slice(0, 12);
  fill(box, h("div", { class: "critic-score" }, h("span", { class: "big" }, r.score), h("span", { class: "verdict " + (r.passed ? "pass" : "fail") }, r.passed ? "Passes" : "Needs work"), h("span", { class: "fine" }, plural(r.findings.length, "finding"))),
    h("ul", { class: "findings", "data-cm": "critic.findings" }, ...(r.findings.length ? r.findings.map((f, i) => h("li", { class: "finding", "data-cm": `critic.finding.${i}` }, h("span", { class: "sev " + f.severity }, f.severity), h("p", {}, f.message), h("p", { class: "fix" }, f.fix),
      h("div", { class: "row" }, f.time != null ? h("button", { class: "btn btn-quiet", type: "button", "data-cm": `critic.finding.${i}.go`, onclick: () => { seek(f.time); reveal(f.time); if (phone.matches) setFrame("preview"); } }, `Go to ${tc(f.time).slice(3)}`) : null, askBtn("Fix with director", `Fix this critic finding, then re-run the critic: [${f.code}] ${f.message} Suggested fix: ${f.fix}`)))) : [h("li", {}, emptyState("Nothing to fix."))])),
    cells.length ? h("dl", { class: "facts" }, ...cells.flatMap(([k, v]) => [h("dt", {}, words(k)), h("dd", {}, typeof v === "number" ? Math.round(v * 100) / 100 : v)])) : null);
}
function setCritic(r) {
  S.critic = r; const b = $("#scoreBtn"); b.hidden = false; $("#scoreNum").textContent = r.score; b.classList.toggle("pass", r.passed); b.classList.toggle("fail", !r.passed); if (S.lib === "critic") renderCritic();
}
$("#runCritic").onclick = (e) => busy(e.currentTarget, async () => { const r = await run("review_run_critic", { render: $("#criticRender").checked }); setCritic(r.data); });

function renderExports() {
  fill($("#exports"), ...S.exports.map((f) => { const path = String(f.path); return h("li", { class: "export-item" }, h("div", {}, h("b", {}, path.split(/[\\/]/).pop()), h("span", {}, `${f.width}×${f.height} · ${secs(f.duration)} · rendered in ${secs(f.seconds_taken)}`), h("span", { class: "export-path" }, `Saved to ${path}`)),
    h("button", { class: "btn", type: "button", "data-cm": "export.reveal", onclick: (e) => busy(e.currentTarget, () => run("export_reveal", { path })) }, "Show in folder")); }));
}
$("#exportForm").addEventListener("submit", (e) => {
  e.preventDefault(); const f = e.target;
  busy(e.submitter, async () => { const r = await run("export_render", { quality: f.quality.value, codec: f.codec.value, all_aspects: f.all_aspects.checked || undefined }); addExports(r.data.files); });
});
function addExports(files) { const have = new Set(S.exports.map((f) => f.path)); S.exports = [...(files || []).filter((f) => !have.has(f.path)), ...S.exports]; if (S.lib === "export") renderExports(); }

/** Offer the models the provider has today, from its own list. */
const Models = { from: "", list: [], blind: [], error: "" };
async function offerModels(k) {
  const here = ["lmstudio", "ollama", "custom"].includes(k.provider), from = [k.provider, k.configured, k.base_url, k.source].join(), say = (t) => { const n = $("#modelNote"); n.textContent = t; n.hidden = !t; };
  if (here || Models.from !== from) {
    if (!k.configured) { Models.from = ""; $("#modelList").replaceChildren(); return say(""); }
    if (Models.from !== from) { say("Looking up the models…"); $("#modelList").replaceChildren(); }
    let r; try { r = await api("/api/models"); } catch (e) { r = { error: e.message }; }
    if (S.key?.provider !== k.provider) return;
    Object.assign(Models, { from: r.error ? "" : from, list: r.models || [], blind: r.blind || [], error: r.error || "" }); fill($("#modelList"), ...Models.list.map((v) => h("option", { value: v }, Models.blind.includes(v) ? "Cannot see pictures" : null)));
  }
  const m = Models.list, want = S.key.model, has = m.some((v) => v === want || v === `${want}:latest`);
  if (here) return say(!m.length ? "No models found at that address. Start the server, and install a model that can use tools." : has ? "The model must be able to use tools, with room for a long conversation (32k or more)." : `Installed: ${m.join(", ")}. Choose one that can use tools.`);
  say(!m.length ? `Type the model's id${Models.error ? `. The list could not be read: ${Models.error}` : "."}` : !want ? `Choose one of ${plural(m.length, "model")}: click the box, or type part of a name.` : !has ? `${want} is not among the ${plural(m.length, "model")} this provider lists. Check the name if it does not answer.` : Models.blind.includes(want) ? `${want} cannot see pictures, so the director works from measurements instead of looking at frames. ${plural(m.length, "model")} to choose from.` : `${plural(m.length, "model")} to choose from. Clear the box to see them all.`);
}
/** Who an edit came from: "mcp:Codex" is Codex, "agent" the built-in director. */
const whoIs = (actor) => (actor === "agent" ? "Director" : String(actor || "").startsWith("mcp:") ? actor.slice(4) : "Connected agent");
const short = (n) => (n < 1000 ? String(n) : n < 1e6 ? `${(n / 1000).toFixed(n < 1e4 ? 1 : 0)}k` : `${(n / 1e6).toFixed(1)}M`);
function ago(ms) { const s = Math.max(0, (Date.now() - ms) / 1000); return s < 60 ? "just now" : s < 3600 ? `${Math.floor(s / 60)} min ago` : s < 86400 ? `${Math.floor(s / 3600)} h ago` : `${Math.floor(s / 86400)} d ago`; }
/** The agents: which ones can edit here, and what each has done. */
const Agents = {
  usage: [], clients: [], timer: 0,
  soon() { clearTimeout(Agents.timer); Agents.timer = setTimeout(Agents.load, 500); },
  async load() {
    let r; try { r = await api("/api/agents"); } catch { return; }
    Agents.usage = r.usage || []; Agents.clients = r.clients || []; $("#mcpJson").textContent = JSON.stringify(r.snippet, null, 2); $("#mcpAsk").textContent = r.ask;
    const u = Agents.usage[0], b = $("#usageBtn"); b.hidden = !u; if (u) { $("#usageText").textContent = u.calls ? `${u.name}: ${plural(u.calls, "step")}` : `${u.name} is here`; $("#usageMore").textContent = u.tokens_in ? `${short(u.tokens_in + u.tokens_out)} tokens used` : ""; }
    if (u?.tokens_in && u.name === "Director") Agents.credit();
    if (S.frame === "settings") Agents.draw();
  },
  /** What the key has spent, when the provider tells apps; else where to see it. */
  async credit() {
    const d = Agents.usage.find((u) => u.name === "Director");
    $("#usageLine").textContent = d?.tokens_in ? `Since RustCut opened: ${plural(d.calls, "step")}, ${short(d.tokens_in)} tokens read and ${short(d.tokens_out)} written.` : "Nothing used yet since RustCut opened.";
    if (!S.key?.configured) { $("#creditNote").textContent = ""; $("#creditBar").hidden = $("#usageBar").hidden = true; return; }
    const for_ = S.key.provider; if (Agents.asked === for_ && Date.now() - Agents.askedAt < 20000) return; Agents.asked = for_; Agents.askedAt = Date.now();
    let c; try { c = await api("/api/credit"); } catch { return; }
    if (S.key.provider !== for_) return;
    const local = ["lmstudio", "ollama"].includes(for_), known = c.used != null, part = known && c.limit ? Math.min(1, c.used / c.limit) : null, usd = (n) => `$${n.toFixed(2)}`;
    for (const el of [$("#creditBar"), $("#usageBar")]) { el.hidden = part == null; el.classList.toggle("low", part > 0.85); el.firstElementChild.style.width = `${(part || 0) * 100}%`; }
    $("#creditBar").setAttribute("aria-label", part == null ? "" : `${Math.round(part * 100)}% of the credit is used`);
    $("#creditNote").textContent = local ? "This model runs on your computer, so it costs nothing." : part != null ? `${usd(c.used)} of ${usd(c.limit)} used on this key.` : `${known ? `${usd(c.used)} spent on this key, which has no limit. ` : for_ === "openrouter" ? "The credit on this key could not be read. " : `${c.provider} does not tell apps how much credit is left. `}See it at ${String(c.url).replace(/^https?:\/\//, "")}.`;
  },
  did(u) {
    if (!u.calls && !u.tokens_in) return `Joined ${ago(u.first)}, no edits yet`;
    return [plural(u.calls, "step") + (u.failed ? ` (${u.failed} failed)` : ""), u.tokens_in ? `${short(u.tokens_in)} tokens read, ${short(u.tokens_out)} written` : null, ago(u.last)].filter(Boolean).join(" · ");
  },
  row(name, note, c) {
    const label = c?.other ? "Update" : "Connect", b = c && !c.connected && c.found ? h("button", { class: "btn", type: "button", "data-cm": `settings.agent.${c.id}.connect`, "aria-label": `${label} ${name}`, title: `Adds RustCut to ${c.file}`, onclick: (e) => busy(e.currentTarget, async () => { try { toast((await api("/api/agents/connect", { id: c.id })).summary); } catch (err) { toast(err.message, true); } await Agents.load(); }) }, label) : null;
    return h("li", { class: "agent-row" + (c?.connected ? " on" : ""), "data-cm": `settings.agent.${c?.id || name}` }, h("i", { class: "led" }), h("div", {}, h("b", {}, name), h("span", {}, note)), b);
  },
  draw() {
    const seen = new Map(Agents.usage.map((u) => [u.name, u])), rows = [];
    for (const c of Agents.clients) {
      const u = seen.get(c.name); seen.delete(c.name); if (!c.found && !u) continue;
      rows.push(Agents.row(c.name, u ? Agents.did(u) : c.connected ? "Connected, not used yet" : c.other ? "Connected to another copy of RustCut" : "Not connected", c));
    }
    for (const u of seen.values()) rows.unshift(Agents.row(u.name, Agents.did(u)));
    fill($("#agentList"), ...rows); $("#connectAll").hidden = Agents.clients.filter((c) => c.found && !c.connected).length < 2;
    const away = Agents.clients.filter((c) => !c.found).map((c) => c.name); $("#agentsAway").hidden = !away.length; $("#agentsAway").textContent = `Also works with ${away.join(", ")}, once installed.`;
  },
};
$("#connectAll").onclick = (e) => busy(e.currentTarget, async () => {
  const bad = []; let n = 0;
  for (const c of Agents.clients.filter((c) => c.found && !c.connected)) { try { await api("/api/agents/connect", { id: c.id }); n++; } catch (err) { bad.push(`${c.name}: ${err.message}`); } }
  if (n) toast(`${plural(n, "agent")} connected. Restart them, or start a new chat, and ask them to edit with RustCut.`); if (bad.length) toast(bad.join("\n"), true);
  await Agents.load();
});
$("#usageBtn").onclick = () => { setFrame("settings"); $("#usageSection").scrollIntoView({ block: "start" }); };
/** The person's own playbooks, from ~/.rustcut/skills. */
async function ownSkills() {
  let r; try { r = await api("/api/skills"); } catch { return; }
  const own = r.skills.filter((s) => s.own);
  fill($("#ownSkills"), ...(own.length ? own.map((s) => h("li", { class: "own-skill", title: s.description }, h("b", {}, s.name), h("span", {}, s.description))) : [h("li", { class: "own-skill" }, h("span", {}, "None yet."))]));
}
$("#openSkills").onclick = (e) => busy(e.currentTarget, async () => { try { await api("/api/skills/open", {}); } catch (err) { toast(err.message, true); } });
addEventListener("focus", () => { if (S.frame === "settings") ownSkills(); });
document.querySelectorAll("[data-copy-from]").forEach((b) => b.addEventListener("click", async () => {
  const from = document.getElementById(b.dataset.copyFrom);
  try { await navigator.clipboard.writeText(from.textContent); toast("Copied"); }
  catch { getSelection().selectAllChildren(from); toast("Selected. Press Ctrl+C to copy.", true); }
}));
let offering;
async function renderSettings() {
  try { const r = await api("/api/settings"); S.key = r.agent; } catch { return; }
  Agents.load(); Agents.credit(); ownSkills();
  const k = S.key, sel = $("#providerSelect"), prov = (k.providers || []).find((p) => p.id === k.provider) || {}, where = k.source === "config" ? "this machine's settings" : k.source;
  if (sel.options.length !== (k.providers || []).length) sel.replaceChildren(...(k.providers || []).map((p) => h("option", { value: p.id }, p.name)));
  if (document.activeElement !== sel) sel.value = k.provider;
  $("#keyStatus").textContent = k.configured && !k.model ? `Choose a model for ${k.provider_name} below.` : k.configured ? `Ready. ${k.provider_name} with ${k.model}${prov.needs_key && where ? `, key from ${where}` : ""}.` : `Add a ${prov.name || "provider"} key to let the built-in director edit. Agents connected over MCP work without one.`;
  $("#keyForm").hidden = !prov.needs_key && prov.id !== "custom"; $("#keyForm").key.placeholder = prov.needs_key ? `${prov.name} API key${prov.has_key ? " (set)" : ""}` : "API key (optional)";
  $("#keyFine").textContent = `Stored only on this machine in ~/.rustcut/config.json, never shown again and sent only to ${prov.name || "the provider"}.${prov.key_url ? " Get a key at " + prov.key_url.replace(/^https?:\/\//, "") + "." : ""}`;
  $("#modelInput").placeholder = prov.default_model || "model id"; if (document.activeElement !== $("#modelInput")) $("#modelInput").value = k.model || "";
  $("#baseField").hidden = !["lmstudio", "ollama", "custom"].includes(k.provider); offering = offerModels(k); if (document.activeElement !== $("#baseInput")) $("#baseInput").value = k.base_url || "";
  Chat.keyNote();
}
/** Try a model once, as soon as it is chosen, so a bad one shows here and not mid-edit. */
async function checkModel() {
  const k = S.key; if (!k?.configured || !k.model) return;
  await offering; const n = $("#modelNote"), mine = `${k.provider} ${k.model}`; n.hidden = false; n.classList.remove("err"); n.textContent = `Checking ${k.model}…`;
  let r; try { r = await api("/api/models/check", {}); } catch (e) { r = { error: e.message }; }
  if (mine !== `${S.key.provider} ${S.key.model}`) return;
  if (r.ok) { n.textContent = `${k.model} works.`; return; }
  Models.from = ""; await offerModels(S.key); n.classList.add("err"); n.hidden = false; n.textContent = r.error;
}
const saveSetting = async (body, msg) => { try { await api("/api/settings", body); if (msg) toast(msg); await renderSettings(); if (body.model || body.api_key) checkModel(); } catch (err) { toast(err.message, true); } };
$("#providerSelect").addEventListener("change", (e) => saveSetting({ provider: e.target.value }, "Provider saved"));
$("#keyForm").addEventListener("submit", (e) => { e.preventDefault(); const v = e.target.key.value.trim(); if (!v) return; busy(e.submitter, async () => { await saveSetting({ provider: $("#providerSelect").value, api_key: v }, "Key saved on this machine"); e.target.key.value = ""; }); });
$("#keyClear").onclick = () => saveSetting({ provider: $("#providerSelect").value, api_key: "" }, "Stored key removed");
$("#modelInput").addEventListener("change", (e) => saveSetting({ provider: $("#providerSelect").value, model: e.target.value.trim() }, "Model saved"));
$("#baseInput").addEventListener("change", (e) => saveSetting({ provider: $("#providerSelect").value, base_url: e.target.value.trim() }, "Server address saved"));
$("#demoBtn").onclick = (e) => busy(e.currentTarget, async () => { try { await api("/api/demo", {}); toast("Building the demo. Watch the director work."); } catch (err) { toast(err.message, true); } });
$("#newForm").addEventListener("submit", (e) => { e.preventDefault(); const f = e.target; busy(e.submitter, () => run("project_create", { name: f.name.value.trim(), aspect: f.aspect.value })); });
$("#openForm").addEventListener("submit", (e) => { e.preventDefault(); const p = e.target.path.value.trim(); if (p) busy(e.submitter, () => run("project_open", { path: p })); });

// ================================================================= the director chat
/* A conversation with attachments. Tool work folds into one "steps" row per
   stretch of work, so the chat stays readable. All text from the model, files
   and history is placed as text nodes, never as HTML.

   Server routes: POST /api/upload?purpose=chat, attachments and context on
   POST /api/agent, GET /api/agent/history. A server without them still works:
   links, project media and context are written into the message instead, and
   files say why they can't be sent. */
const log = $("#log"), URLISH = /^https?:\/\/\S+$/i;
const Chat = {
  att: [], ctx: { playhead: true, selection: true, range: true }, rich: null, steps: null, acts: new Map(), last: null, wait: null, turn: null, depth: null,
  append(el) { const stick = log.scrollHeight - log.scrollTop - log.clientHeight < 90; Chat.wait && el !== Chat.wait ? log.insertBefore(el, Chat.wait) : log.append(el); while (log.children.length > 300) log.firstChild.remove(); if (stick) log.scrollTop = log.scrollHeight; Chat.empty(); return el; },

  // ------------------------------------------------ messages
  user(text, atts, state) {
    Chat.close(); const el = h("li", { class: "msg user" + (state ? " " + state : "") }, atts?.length ? h("div", { class: "msg-att" }, ...atts.map(Chat.attView)) : null, text ? h("p", {}, text) : null); return Chat.append(el);
  },
  attView(a) {
    const pic = safeImg(a.thumbnail) || (a.kind === "image" && safeImg(a.url)), link = !a.kind || a.kind === "link", name = (link && hostOf(a.url)) || a.name || a.url || "Attachment";
    const kids = [pic ? picture(pic, a.kind === "image" && safeImg(a.url)) : icon(link ? "link" : a.kind === "audio" ? "audio" : a.kind === "text" ? "text" : "film"), h("span", {}, name)];
    return link && URLISH.test(a.url || "") ? h("a", { class: "att", "data-cm": "agent.message.link", href: a.url, target: "_blank", rel: "noopener noreferrer", title: a.url }, ...kids) : h("span", { class: "att", title: name }, ...kids);
  },
  agent(text) { Chat.close(); return Chat.append(h("li", { class: "msg agent" }, ...prose(text))); },
  error(text) {
    Chat.close(); const again = Chat.last; return Chat.append(h("li", { class: "msg err", role: "alert" }, h("button", { class: "icon-btn err-close", type: "button", title: "Close this message", "aria-label": "Close this message", "data-cm": "agent.error_close", onclick: (e) => { e.currentTarget.closest("li").remove(); Chat.empty(); $("#prompt").focus(); } }, icon("close")), h("p", {}, text), h("div", { class: "row" }, again ? h("button", { class: "btn", type: "button", "data-cm": "agent.retry", onclick: (e) => { e.currentTarget.closest("li").remove(); Chat.post(again); } }, icon("reset"), "Retry") : null, /key|auth|401|credential|settings|free plan/i.test(text) ? h("button", { class: "btn btn-quiet", type: "button", "data-cm": "agent.open_settings", onclick: () => setFrame("settings") }, "Open Settings") : null)));
  },
  /** One row for a stretch of tool calls, open while it runs if you like. */
  group(actor) {
    if (Chat.steps && Chat.steps.actor === actor) return Chat.steps;
    Chat.close(); const sum = h("span", { class: "steps-now" }), n = h("span", { class: "steps-n" }), list = h("ol", {}), d = h("details", { class: "steps" }, h("summary", {}, icon("chev"), sum, n), list);
    Chat.steps = { actor, sum, n, list, count: 0, bad: 0, box: d }; Chat.append(h("li", { class: `steps-row ${actor.split(":")[0]}` }, d)); return Chat.steps;
  },
  close() { const g = Chat.steps; Chat.steps = null; if (g) { g.sum.textContent = g.count ? `${g.actor === "agent" ? "" : `${whoIs(g.actor)}: `}${plural(g.count, "step")}${g.bad ? `, ${g.bad} failed` : ""}` : "Thought about it"; g.n.textContent = ""; } },
  step(name, input, actor) {
    const g = Chat.group(actor), brief = name === "project_batch" ? plural((input?.calls || []).length, "change") : input && typeof input === "object" ? Object.entries(input).filter(([, v]) => v != null && typeof v !== "object").map(([k, v]) => `${words(k)} ${String(v).slice(0, 40)}`).slice(0, 3).join(", ") : "";
    const el = h("li", { class: `act ${actor.split(":")[0]}` }, h("i", { class: "dot" }), h("div", {}, h("b", {}, stepName(name, input)), brief ? h("span", {}, " " + brief) : null, h("p", {}, "Working…")));
    g.count++; g.sum.textContent = `${actor === "agent" ? "" : `${whoIs(actor)}: `}${stepName(name, input)}`; g.n.textContent = plural(g.count, "step"); g.list.append(el); Chat.pill(stepName(name, input)); return el;
  },
  done(el, ok, summary) { el.classList.add(ok ? "ok" : "fail"); el.querySelector("p").textContent = summary || ""; if (!ok && Chat.steps) Chat.steps.bad++; },
  think(text) { const g = Chat.group("agent"); g.list.append(h("li", { class: "think" }, text.length > 400 ? text.slice(0, 400) + "…" : text)); if (!g.count) g.sum.textContent = "Thinking"; },

  // ------------------------------------------------ working state
  busy(on) {
    const was = S.agentBusy; S.agentBusy = on; app.classList.toggle("agent-working", on);
    if (on !== was) $("#agentStatus").textContent = on ? "Working" : "Ready"; $("#sendBtn").hidden = on; $("#stopBtn").hidden = !on; Chat.pill(on ? "Working" : null);
    if (on && !was) { Chat.wait = h("li", { class: "msg wait", "aria-hidden": "true" }, h("i"), h("i"), h("i")); log.append(Chat.wait); log.scrollTop = log.scrollHeight; const f = Frames.shown; /* A turn started elsewhere has no known beginning, so it gets no undo. */ Chat.turn ||= { start: null, foreign: true }; Object.assign(Chat.turn, { t: f?.t, before: f && f.hash === S.hash ? fetch(f.url).then((r) => r.blob()).catch(() => null) : null }); }
    if (!on) { Chat.wait?.remove(); Chat.wait = null; Chat.close(); if (was) setTimeout(Chat.finish, 60); } Chat.empty();
  },
  pill(text) { $("#pillText").textContent = S.agentBusy ? text || "Working" : "Director"; },
  /** The project right now, straight from the server: how many undo steps it
      has and what it contains. Null when that can't be known (an older server,
      or a history at its 500-step limit, where old steps fall off the end). */
  async now() {
    try { const r = await api("/api/project"), d = r.undo_depth; if (!r.open || !Number.isInteger(d) || d >= 500) return null; return { depth: d, dir: r.dir, print: JSON.stringify([r.project.id, r.project.tracks, r.project.markers, r.project.captions, r.project.brief, Object.keys(r.project.assets || {}).sort(), r.project.name, r.project.fps, r.project.width, r.project.height]) }; } catch { return null; }
  },
  /** After a turn that edited: undo all of it at once, or compare with before.
      Offered only when both ends of the turn are known and nobody else edited. */
  async finish() {
    const t = Chat.turn; if (!t) return; const end = t.start && !t.foreign ? await Chat.now() : null; if (Chat.turn === t) Chat.turn = null;
    if (!end || t.foreign || end.dir !== t.start.dir || end.depth <= t.start.depth) return;
    const n = end.depth - t.start.depth, note = (text) => row.replaceChildren(h("span", { class: "fine" }, text));
    const undo = h("button", { class: "btn", type: "button", "data-cm": "agent.undo_turn", onclick: (e) => busy(e.currentTarget, async () => {
      let at = await Chat.now(), done = 0;
      if (!at || at.print !== end.print || at.depth !== end.depth) { note("The project has changed since. Use Undo to step back."); return; }
      // One step at a time, looking after each one. Never past where the turn began.
      while (at.depth > t.start.depth) {
        const want = at.depth - 1; await tool("project_undo"); done++; at = await Chat.now();
        if (!at || at.depth !== want || at.dir !== t.start.dir) { note(`Stopped after undoing ${plural(done, "edit")}, because the project changed meanwhile.`); return; }
      }
      note(at.print === t.start.print ? `Undone, ${plural(done, "edit")}. Redo brings them back.` : `Undid ${plural(done, "edit")}. Some of it may remain; check the timeline.`); toast("The director's changes are undone");
    }) }, icon("undo"), "Undo these changes");
    const row = h("li", { class: "turn-end" }, h("span", { class: "fine" }, plural(n, "edit")), undo); Chat.append(row);
    t.before?.then((blob) => { if (!blob || !undo.isConnected) return; const b = h("button", { class: "btn btn-quiet", type: "button", "aria-pressed": "false", "data-cm": "agent.compare", title: "Show this frame as it was before", onclick: () => Chat.compare(b, blob, t.t) }, "Show before"); row.append(b); });
  },
  async compare(b, blob, t) {
    const on = b.getAttribute("aria-pressed") !== "true"; b.setAttribute("aria-pressed", String(on)); b.textContent = on ? "Show after" : "Show before"; if (S.playing) stopPlay(); if (Math.abs(S.t - t) > 1e-3) { seek(t); reveal(t); } if (!on) { near.hidden = true; Frames.comparing = false; $("#frameTip").hidden = true; return Frames.refresh(); }
    const img = await createImageBitmap(blob); near.width = img.width; near.height = img.height; near.getContext("2d").drawImage(img, 0, 0); Frames.comparing = true; near.hidden = false; frameTip("Before");
  },
  keyNote() {
    const el = $("#nokey"), need = S.key && !S.key.configured; el.hidden = !need; if (need && !el.firstChild) el.append("The director needs an API key: Claude, OpenAI, Gemini, OpenRouter or a local model.", h("div", { class: "row" }, h("button", { class: "btn btn-primary", type: "button", "data-cm": "agent.add_key", onclick: () => setFrame("settings") }, "Add a key")), h("span", { class: "fine" }, "Or connect Claude Code with ", h("code", {}, "rustcut mcp"), "."));
    Chat.empty();
  },

  // ------------------------------------------------ empty state
  empty() {
    const box = $("#chatEmpty"), show = !log.children.length; log.hidden = show; box.hidden = !show; if (!show || !S.loaded) return;
    fill(box, h("h3", {}, "Tell the director what you want"), h("p", {}, "It plans, cuts, looks at its own frames and fixes what the critic finds. Attach a clip, a picture or a link to show what you mean."), h("div", { class: "suggest" }, ...suggestions().map(([label, msg], i) => h("button", { type: "button", "data-cm": `agent.suggestion.${i}`, onclick: () => { $("#prompt").value = msg; Chat.grow(); $("#prompt").focus(); } }, label))));
  },

  // ------------------------------------------------ context and attachments
  context() {
    const c = {}; if (!S.open) return c; if (Chat.ctx.playhead) c.playhead = +S.t.toFixed(3); if (Chat.ctx.selection) c.selection = [...S.sel]; if (Chat.ctx.range && (S.in != null || S.out != null)) c.range = range().map((x) => +x.toFixed(3)); return c;
  },
  drawContext: perFrame(() => {
    const sel = selected(), chip = (k, label, ic) => h("span", { class: "chip-x" }, icon(ic), label, h("button", { type: "button", "aria-label": `Leave out ${label}`, title: "Leave this out", "data-cm": `agent.context.${k}`, onclick: () => { Chat.ctx[k] = false; Chat.drawContext(); } }, icon("close")));
    const kids = !S.open ? [] : [Chat.ctx.playhead && chip("playhead", `At ${tc(S.t).slice(3)}`, "timeline"), Chat.ctx.selection && sel.length && chip("selection", sel.length === 1 ? clipName(sel[0]) : plural(sel.length, "clip"), "select"), Chat.ctx.range && (S.in != null || S.out != null) && chip("range", `${clock2(range()[0])} to ${clock2(range()[1])}`, "in")];
    const off = S.open && Object.values(Chat.ctx).some((v) => !v); fill($("#ctxChips"), ...kids, off && h("button", { class: "chip-add", type: "button", "data-cm": "agent.context.restore", onclick: () => { Chat.ctx = { playhead: true, selection: true, range: true }; Chat.drawContext(); } }, "Add context"));
  }),
  drawAtt: perFrame(() => fill($("#attChips"), ...Chat.att.map((a, i) => h("span", { class: `chip-x att-chip ${a.state}`, title: a.error || a.name }, a.thumb ? picture(a.thumb) : icon(a.ref?.url ? "link" : a.kind === "audio" ? "audio" : a.kind === "text" ? "text" : "film"), h("span", { class: "nm" }, a.name),
    a.state === "sending" ? h("progress", { max: 1, value: a.p, "aria-label": `Uploading ${a.name}` }) : a.state === "failed" ? h("span", { class: "err" }, a.error) : null, a.state === "failed" && a.file && !a.final ? h("button", { type: "button", "aria-label": `Retry ${a.name}`, title: "Retry", onclick: () => Chat.upload(a) }, icon("reset")) : null, h("button", { type: "button", "aria-label": `Remove ${a.name}`, title: "Remove", "data-cm": `agent.attachment.${i}.remove`, onclick: () => Chat.drop(a) }, icon("close")))))),
  drop(a) { a.stop?.abort(); if (a.local) URL.revokeObjectURL(a.thumb); Chat.att = Chat.att.filter((x) => x !== a); Chat.drawAtt(); },
  room(n = 1) { const left = MAX_ATT - Chat.att.length; if (left < n) toast(`One message takes up to ${MAX_ATT} attachments.`, true); return Math.max(0, left); },
  attachFiles(files) {
    files = [...files]; files = files.slice(0, Chat.room(files.length));
    if (S.dock !== "director" || !S.dockOpen) setFrame("agent"); Chat.menu(false);
    for (const file of files) { const kind = file.type.split("/")[0], a = { name: file.name || "Pasted image.png", kind: ["image", "video", "audio"].includes(kind) ? kind : "text", file, state: "sending", p: 0 }; if (kind === "image") { a.thumb = URL.createObjectURL(file); a.local = true; } Chat.att.push(a); Chat.upload(a); } $("#prompt").focus();
  },
  async upload(a) {
    a.state = "sending"; a.p = 0; a.stop = new AbortController(); Chat.drawAtt();
    try { const named = a.file.name ? a.file : new File([a.file], a.name, { type: a.file.type }); const r = (await sendFile(named, "&purpose=chat", (p) => { a.p = p; Chat.drawAtt(); }, a.stop.signal)).attachment; if (!r?.id) throw Object.assign(new Error("This server can't take attachments yet."), { missing: true }); Object.assign(a, { ref: { id: r.id }, kind: r.kind || a.kind, name: r.name || a.name, state: "ready", meta: r }); if (safeImg(r.thumbnail) && !a.local) a.thumb = r.thumbnail; }
    catch (e) { a.state = "failed"; a.final = !!e.missing || e.status === 413 || e.status === 415 || /not readable|not UTF-8|not a text/.test(e.message); a.error = e.missing ? "This server can't take files yet. Import it in Media, then attach it from there." : e.message; } Chat.drawAtt();
  },
  attachAsset(a) { if (Chat.att.some((x) => x.ref?.asset_id === a.id) || !Chat.room()) return; Chat.att.push({ name: a.name, kind: a.kind, thumb: a.analysis?.thumbnail ? `/files/${a.analysis.thumbnail}` : null, ref: { asset_id: a.id }, state: "ready" }); Chat.drawAtt(); },
  attachUrl(url) { url = url.trim(); if (!URLISH.test(url)) return toast("That isn't a web link. It should start with https://", true); if (!Chat.room()) return; Chat.att.push({ name: hostOf(url) || url, url, ref: { url }, state: "ready" }); Chat.drawAtt(); return true; },
  menu(on) { const p = $("#attachPop"); on ??= p.hidden; p.hidden = !on; $("#attachBtn").setAttribute("aria-expanded", String(on)); if (!on) return; const list = [...S.assets.values()]; fill($("#attachMedia"), ...(list.length ? list.map((a) => h("li", {}, h("button", { type: "button", "data-cm": `agent.attach.${a.id}`, onclick: () => { Chat.attachAsset(a); Chat.menu(false); $("#prompt").focus(); } }, a.analysis?.thumbnail ? h("img", { src: `/files/${a.analysis.thumbnail}`, alt: "", loading: "lazy" }) : icon(a.kind === "audio" ? "audio" : "film"), h("span", {}, a.name)))) : [h("li", { class: "fine" }, "No media in this project yet.")])); $("#attachFiles").focus({ preventScroll: true }); },
  grow() { const t = $("#prompt"); t.style.height = "auto"; t.style.height = Math.min(t.scrollHeight + 2, innerHeight * 0.32) + "px"; },

  // ------------------------------------------------ sending
  send() {
    if (Chat.mine && !S.agentBusy) return;
    const text = $("#prompt").value.trim(), ready = Chat.att.filter((a) => a.state === "ready"); if (!text && !ready.length) return;
    if (S.agentBusy) return toast("The director is working. Stop it first, or wait.", true);
    if (Chat.att.some((a) => a.state === "sending")) return toast("An attachment is still uploading.", true);
    if (Chat.att.some((a) => a.state === "failed")) return toast("Remove or retry the attachment that failed first.", true);
    const out = { message: text, attachments: ready.map((a) => a.ref), context: Chat.context(), show: ready.map((a) => ({ name: a.name, kind: a.ref.url ? "link" : a.kind, url: a.url || a.meta?.url, thumbnail: a.thumb })) };
    $("#prompt").value = ""; Chat.att = []; Chat.drawAtt(); Chat.menu(false); Chat.grow(); return Chat.post(out);
  },
  async post(out) {
    if (S.dock !== "director" || !S.dockOpen || phone.matches) setFrame("agent"); Chat.last = out;
    out.el?.remove(); const el = out.el = Chat.user(out.message, out.show, "sending"); Chat.mine = el; log.scrollTop = log.scrollHeight;
    try { if (Chat.rich === null) await Chat.history(true);
      // Where the turn begins is read before the director is asked to do anything.
      const turn = Chat.turn = { start: null, foreign: false }; turn.start = await Chat.now(); await api("/api/agent", Chat.rich ? { message: out.message, attachments: out.attachments, context: out.context } : { message: Chat.plain(out) }); el.classList.remove("sending"); /* The turn's own events may have come first, even its end. */ if (Chat.mine === el) Chat.busy(true); }
    catch (e) { el.classList.remove("sending"); Chat.mine = Chat.turn = null; Chat.error(e.message); }
  },
  /** For a server that takes only text: say the same things in words. */
  plain({ message, attachments, context, show }) {
    const lines = attachments.map((a, i) => (a.url ? `Link: ${a.url}` : a.asset_id ? `Project media: ${show[i].name} (asset ${a.asset_id})` : "")).filter(Boolean);
    if (context.selection?.length) lines.push(`Selected clips: ${context.selection.join(", ")}`); if (context.range) lines.push(`In/out range: ${context.range[0]}s to ${context.range[1]}s`); if (context.playhead != null) lines.push(`Playhead: ${context.playhead}s`);
    message ||= "Have a look at what I attached."; return lines.length ? `${message}\n\n[${lines.join("; ")}]` : message;
  },
  async history(quietly) {
    let r; try { r = await fetch("/api/agent/history"); } catch { return; } Chat.rich = r.status !== 404; if (!r.ok || quietly || S.agentBusy) return;
    const list = (await r.json().catch(() => ({}))).messages || []; if (!list.length && log.children.length) return; log.replaceChildren(); Chat.steps = null; for (const m of list) if (!m.error) m.role === "user" ? Chat.user(m.text, m.attachments) : m.text && Chat.agent(m.text); log.scrollTop = log.scrollHeight; Chat.empty();
  },

  // ------------------------------------------------ events
  event(ev) {
    switch (ev.kind) {
      case "user": if (Chat.mine) { Chat.mine.classList.remove("sending"); Chat.mine = null; } else Chat.user(ev.text, ev.attachments); Chat.busy(true); break;
      case "thinking": Chat.think(ev.text); break;
      case "text": Chat.agent(ev.text); break;
      case "tool": if (!ev.name.startsWith("ui_")) Chat.acts.set(ev.id, Chat.step(ev.name, ev.input, "agent")); break;
      case "tool_result": { const el = Chat.acts.get(ev.id); if (el) { Chat.done(el, ev.ok, ev.summary); Chat.acts.delete(ev.id); } break; }
      case "error": Chat.busy(false); Chat.error(ev.text); break;
      case "done": if (ev.stop_reason && /refusal|max_steps/.test(ev.stop_reason) && ev.text) Chat.agent(ev.text); Chat.busy(false); hideNib(1800); break;
    }
  },
  activity(ev) {
    if (ev.actor === "user") { if (Chat.turn && !/^(ui_|review_|project_inspect|project_history|project_save_version|assets_list|fx_list|reference_list|skills_|export_|stock_search|assets_search)/.test(ev.tool)) Chat.turn.foreign = true; return; }
    markTouched(ev); if (ev.actor === "agent" || ev.tool.startsWith("ui_")) return;
    if (Chat.turn) Chat.turn.foreign = true; Chat.done(Chat.step(ev.tool, ev.args, ev.actor), ev.ok, ev.summary);
  },
};
const MAX_ATT = 10, hostOf = (u) => { try { return new URL(u).hostname.replace(/^www\./, ""); } catch { return ""; } };
const picture = (src, next) => h("img", { src, alt: "", onerror: (e) => { if (next && next !== src) { e.target.src = next; next = null; } else e.target.replaceWith(icon("film")); } });
const safeImg = (u) => (typeof u === "string" && /^(\/(?!\/)|blob:)/.test(u) ? u : null);
const STEP = { timeline: "Timeline", fx: "Effect", text: "Text", audio: "Audio", assets: "Media", review: "Review", project: "Project", export: "Export", transition: "Transition", reference: "Reference", skills: "Craft notes" };
/** "timeline_add_clip" reads as "Timeline: add clip". */
function stepName(n, input) { if (n === "project_batch") return String(input?.label || "").trim().slice(0, 80) || "Several edits at once"; const [a, ...r] = String(n).split("_"); return STEP[a] && r.length ? `${STEP[a]}: ${r.join(" ")}` : words(n); }
/** Light formatting for the director's replies: paragraphs, lists, bold, code. */
function prose(text) {
  const inline = (s) => s.split(/(\*\*[^*]+\*\*|`[^`]+`)/g).filter(Boolean).map((p) => (/^\*\*.+\*\*$/.test(p) ? h("b", {}, p.slice(2, -2)) : /^`.+`$/.test(p) ? h("code", {}, p.slice(1, -1)) : p));
  const out = []; let list = null, para = null;
  for (const line of String(text).split("\n")) {
    const li = line.match(/^\s*(?:[-*•]|(\d+)[.)])\s+(.*)/), hd = line.match(/^#{1,4}\s+(.*)/);
    if (li) { const tag = li[1] ? "OL" : "UL"; if (list?.tagName !== tag) out.push((list = h(tag.toLowerCase()))); list.append(h("li", {}, ...inline(li[2]))); para = null; }
    else if (!line.trim()) { para = list = null; } else if (hd) { out.push(h("p", {}, h("b", {}, ...inline(hd[1])))); para = list = null; }
    else { list = null; if (!para) out.push((para = h("p"))); else para.append(h("br")); para.append(...inline(line)); }
  }
  return out;
}
function suggestions() {
  const a = [...S.assets.values()], main = mainTrack()?.clips || [], caps = S.p?.captions?.length, music = S.tracks.some((t) => t.kind === "audio" && t.clips.length), out = [], sel = selected();
  if (!S.open) return [["Plan a 30-second reel", "Help me plan a 30-second reel. Ask me what it is about first."]];
  if (!a.length && !main.length) return [["Find footage for an idea", "Find free stock footage and music for a short video about "], ["Plan the video first", "Write a brief and an edit plan for a short video about "], ["Match a video I like", "I'll attach a video or a link. Study its pacing and look, and plan mine to match."]];
  if (!main.length) out.push([`Cut a first version from ${plural(a.length, "file")}`, `Assemble a first cut from the ${plural(a.length, "imported file")}, about 30 seconds, strongest shot first.`]);
  if (sel.length) out.push([`Improve ${sel.length === 1 ? clipName(sel[0]).slice(0, 28) : "the selected clips"}`, "Improve the selected clips: tighten them, fix the framing and match the colour to the shots around them."]);
  if (main.length) out.push(["Tighten the pacing", "Tighten the pacing: trim slow starts and ends, and keep the story clear."], ["Make the first 3 seconds stronger", "Make the first 3 seconds stronger so people keep watching. Show me the options you considered."]);
  if (main.length && !caps) out.push(["Add captions", "Transcribe the speech and add captions inside the caption-safe area."]);
  if (main.length && !music) out.push(["Add music that fits", "Find free music that fits the mood, lay it under the edit and cut to the beat."]);
  if (main.length) out.push(["Run the critic and fix it", "Run the critic, fix every finding you can, and tell me what is left."]);
  return out.slice(0, 4);
}
const sendToAgent = (msg) => (S.agentBusy || Chat.mine ? toast("The director is working. Stop it first, or wait.", true) : Chat.post({ message: msg, attachments: [], context: Chat.context(), show: [] }));
function markTouched(ev) { if (!ev.ok) return; const d = ev.data || {}; for (const a of [ev.args || {}, ...(ev.tool === "project_batch" ? (ev.args?.calls || []).map((c) => c.args || {}) : [])]) for (const i of [a.clip_id, d.clip_id, ...(Array.isArray(a.clip_ids) ? a.clip_ids : [])]) if (i && i !== "all") S.touched.add(i); drawTimeline(); }
$("#composer").addEventListener("submit", (e) => { e.preventDefault(); Chat.send(); });
$("#prompt").addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); Chat.send(); } });
$("#prompt").addEventListener("input", () => Chat.grow());
$("#director").addEventListener("paste", (e) => {
  const files = [...(e.clipboardData?.files || [])]; if (files.length) { e.preventDefault(); return Chat.attachFiles(files); }
  const t = e.clipboardData?.getData("text")?.trim() || ""; if (e.target.id === "prompt" && URLISH.test(t)) { e.preventDefault(); Chat.attachUrl(t); }
});
$("#attachBtn").onclick = () => Chat.menu(); $("#attachFiles").onclick = () => $("#attachInput").click(); $("#attachInput").onchange = (e) => { Chat.attachFiles(e.target.files); e.target.value = ""; };
const linkUp = () => { if (Chat.attachUrl($("#attachUrl").value)) { $("#attachUrl").value = ""; Chat.menu(false); $("#prompt").focus(); } };
$("#attachUrlBtn").onclick = linkUp; $("#attachUrl").addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); linkUp(); } });
$("#attachPop").addEventListener("keydown", (e) => { if (e.key === "Escape") { e.stopPropagation(); Chat.menu(false); $("#attachBtn").focus(); } });
$("#stopBtn").onclick = () => { $("#agentStatus").textContent = "Stopping after this step"; api("/api/agent/stop", {}).catch((e) => { if (S.agentBusy) $("#agentStatus").textContent = "Working"; toast(e.message, true); }); };
$("#agentReset").onclick = async () => { try { await api("/api/agent/reset", {}); log.replaceChildren(); Chat.steps = Chat.last = null; Chat.empty(); } catch (e) { toast(e.message, true); } };
$("#chatWide").onclick = (e) => { const on = app.classList.toggle("chat-wide"); e.currentTarget.setAttribute("aria-pressed", String(on)); remember({ chatWide: on }); layoutChanged(); };

// ================================================================= actions
/* One list feeds the keyboard, the palette, the menus and the shortcut sheet,
   so nothing works in one and not the others. keys: [group, label, keys, run]. */
const press2 = (id) => () => $(id).click();
const oneClip = (fn) => () => { const s = selected(); return s.length ? fn(s) : toast("Select a clip first.", true); };
const flipClips = (s) => patchClips(s, { transform: { flip_h: !s[0].raw.transform?.flip_h } }, "Mirrored");
const reverseClips = (s) => patchClips(s, { reverse: !s[0].raw.reverse }, s[0].raw.reverse ? "Playing forwards" : "Playing backwards");
const rotateClip = (s) => setProps(s[0], { rotation: ((valueAt(s[0], "rotation") + 90 + 180) % 360) - 180 }, "Rotated a quarter turn");
const muteClips = (s) => patchClips(s, { mute: !s[0].raw.mute }, s[0].raw.mute ? "Sound on" : "Muted");
function inspect(tab, sec) { S.itab = tab; if (sec) { S.isub = { ...S.isub, [tab]: sec }; } setFrame("motion"); }
function toggleSnap() { S.snap = !S.snap; remember({ snap: S.snap }); syncToggles(); toast(S.snap ? "Snapping on" : "Snapping off"); }
function toggleRipple() { S.ripple = !S.ripple; remember({ ripple: S.ripple }); syncToggles(); toast(S.ripple ? "Ripple on: later clips move to stay together" : "Ripple off: gaps stay"); }
function toggleSkim() { S.skim = !S.skim; remember({ skim: S.skim }); syncToggles(); if (!S.skim) Frames.refresh(); }
function toggleLoop() { S.loop = !S.loop; syncToggles(); toast(S.loop ? `Looping ${S.in != null || S.out != null ? "the in/out range" : "the whole video"}` : "Loop off"); }
function syncToggles() { for (const [id, on] of [["#snapBtn", S.snap], ["#rippleBtn", S.ripple], ["#skimBtn", S.skim], ["#loopBtn", S.loop]]) $(id).setAttribute("aria-pressed", String(!!on)); }
async function step(name) { try { const r = await tool(name); toast(r.summary); } catch (e) { toast(e.message, true); } }
const undo = () => (S.undo ? step("project_undo") : toast("Nothing to undo.")), redo = () => (S.redo ? step("project_redo") : toast("Nothing to redo."));

const ACTIONS = [
  ["Play", "Play or pause", "Space", () => togglePlay()], ["Play", "Play backwards, again for faster", "J", () => shuttle(-1)], ["Play", "Stop", "K", () => shuttle(0)], ["Play", "Play forwards, again for faster", "L", () => shuttle(1)],
  ["Play", "Back one frame", "ArrowLeft", () => stepBy(-1)], ["Play", "Forward one frame", "ArrowRight", () => stepBy(1)], ["Play", "Back one second", "Shift+ArrowLeft", () => stepBy(-Math.round(S.fps))], ["Play", "Forward one second", "Shift+ArrowRight", () => stepBy(Math.round(S.fps))],
  ["Play", "Previous cut", "ArrowUp", () => toCut(-1)], ["Play", "Next cut", "ArrowDown", () => toCut(1)], ["Play", "Go to start", "Home", () => { seek(0); reveal(0); }], ["Play", "Go to end", "End", () => { seek(dur()); reveal(dur()); }],
  ["Play", "Loop", "Shift+L", toggleLoop], ["Play", "Full screen", "F", fullscreen],
  ["Tools", "Select tool", "V", () => setTool("select")], ["Tools", "Blade tool", "B", () => setTool("blade")], ["Tools", "Slip tool", "Y", () => setTool("slip")], ["Tools", "Snapping", "N", toggleSnap], ["Tools", "Ripple", "R", toggleRipple], ["Tools", "Preview under the pointer", "Shift+S", toggleSkim],
  ["Edit", "Undo", "Ctrl+Z", undo], ["Edit", "Redo", "Ctrl+Shift+Z", redo], ["Edit", "Split at the playhead", "S", splitAtPlayhead], ["Edit", "Trim the start to the playhead", "Q", () => trimToPlayhead("start")], ["Edit", "Trim the end to the playhead", "W", () => trimToPlayhead("end")],
  ["Edit", "Delete", "Delete", deleteSelection], ["Edit", "Delete, opposite ripple", "Shift+Delete", () => removeClips(selected(), !S.ripple)],
  ["Edit", "Copy", "Ctrl+C", copySelection], ["Edit", "Cut", "Ctrl+X", cutSelection], ["Edit", "Paste at the playhead", "Ctrl+V", paste], ["Edit", "Duplicate", "Ctrl+D", duplicate],
  ["Edit", "Nudge left one frame", "Alt+ArrowLeft", () => nudge(-1)], ["Edit", "Nudge right one frame", "Alt+ArrowRight", () => nudge(1)], ["Edit", "Close gaps on this track", "G", () => closeGaps()], ["Edit", "Punch in at the playhead", "", punchIn], ["Edit", "Hide jump cuts", "", hideJumpCuts], ["Edit", "Add sound effects to the whole edit", "", () => quiet(run("audio_add_sfx", { auto: true }))],
  ["Select", "Select all clips", "Ctrl+A", () => selectMany(S.clips.keys())], ["Select", "Previous clip", "[", () => selectNext(-1)], ["Select", "Next clip", "]", () => selectNext(1)], ["Select", "Clear the selection", "Escape", () => { if (pageOpen() && !S.sel.size) return closePage(); select(null); setTool("select"); }],
  ["Mark", "Add a marker", "M", () => addMarker()], ["Mark", "Set the in point", "I", () => setRange(S.t, S.out)], ["Mark", "Set the out point", "O", () => setRange(S.in, S.t)], ["Mark", "Clear in and out", "Shift+X", () => setRange(null, null)], ["Mark", "Cut the in/out range from every track", "Shift+C", extractRange],
  ["View", "Zoom in", "=", () => zoomTo(S.pps * 1.4)], ["View", "Zoom out", "-", () => zoomTo(S.pps / 1.4)], ["View", "Zoom to fit", "Shift+Z", () => zoomFit()], ["View", "Tall timeline", "Shift+T", () => setFrame(S.frame === "timeline" ? "preview" : "timeline")],
  ["View", "Inspector", "Shift+I", () => toggleDock("inspector")], ["View", "Director chat", "Shift+D", () => toggleDock("director")], ["View", "Message the director", "Ctrl+Enter", () => { setFrame("agent"); $("#prompt").focus(); }],
  ["View", "Find an action", "Ctrl+K", () => openPalette()], ["View", "Keyboard shortcuts", "?", () => openShortcuts()], ["View", "Export", "Ctrl+E", () => setFrame("export")],
  ["Clip", "Mirror", "", oneClip(flipClips)], ["Clip", "Play backwards", "", oneClip(reverseClips)], ["Clip", "Rotate a quarter turn", "", oneClip(rotateClip)], ["Clip", "Mute or unmute", "", oneClip(muteClips)], ["Clip", "Change speed", "", oneClip(() => inspect("speed"))],
  ["Go to", "Media", "", () => setFrame("assets")], ["Go to", "Brief", "", () => setFrame("brief")], ["Go to", "Storyboard", "", () => setFrame("storyboard")], ["Go to", "Critic", "", () => setFrame("critic")], ["Go to", "Captions", "", () => setFrame("captions")], ["Go to", "Audio mixer", "", () => { chosen.audio = "mixer"; setFrame("audio"); }], ["Go to", "Settings", "", () => setFrame("settings")],
  ["Project", "Run the critic", "", () => { setFrame("critic"); $("#runCritic").click(); }], ["Project", "Import files", "", () => $("#fileInput").click()],
].map(([group, label, keys, run]) => ({ group, label, keys, run }));
const nice = (k) => k.replace("ArrowLeft", "←").replace("ArrowRight", "→").replace("ArrowUp", "↑").replace("ArrowDown", "↓").replace("Delete", "Del").replace("Escape", "Esc");
const byKey = new Map(ACTIONS.filter((a) => a.keys).map((a) => [a.keys.toLowerCase(), a]));
const keyOf = (e) => { let k = e.key === " " ? "space" : e.key.toLowerCase(); if (k === "backspace") k = "delete"; if (k === "+") k = "="; const shift = e.shiftKey && (k.length > 1 || /[a-z]/.test(k)); return `${e.ctrlKey || e.metaKey ? "ctrl+" : ""}${e.altKey ? "alt+" : ""}${shift ? "shift+" : ""}${k}`; };
addEventListener("keydown", (e) => {
  const el = e.target.closest ? e.target : document.body, typing = el.closest("textarea, select, [contenteditable], input:not([type=range]):not([type=checkbox]):not([type=color])"), k = keyOf(e);
  if (!$("#menu").hidden || !$("#palette").hidden || !$("#shortcuts").hidden) return; // they handle their own keys
  if (k === "escape" && (dragging || typing)) { dragging ? dragging.stop() : el.blur(); return; }
  if (k === "escape" && !$("#moreSheet").hidden) { $("#moreSheet").hidden = true; return; }
  if (typing && !["ctrl+k", "ctrl+enter"].includes(k)) return;
  if ((k === "space" || k === "enter") && el.closest("button, a, summary, [role=button]:not(.clip), input[type=checkbox]")) return;
  if (el.closest("[role=separator], input[type=range]") && /^(shift\+)?(arrow|home|end)/.test(k)) return;
  if (k === "enter" && el.closest(".clip")) { e.preventDefault(); inspect(S.itab); $("#inspector input")?.focus(); return; }
  if (k === "contextmenu" || k === "shift+f10") { if (S.open) { e.preventDefault(); openTimelineMenu(); } return; }
  const a = byKey.get(k === "ctrl+y" ? "ctrl+shift+z" : k); if (!a) return;
  if (!S.open && !["ctrl+k", "?"].includes(k)) return;
  if (k === "ctrl+c" && getSelection()?.toString()) return;
  e.preventDefault(); quiet(a.run());
});

// ---------------------------------------------------------------- menus
const menuEl = $("#menu"); let menuBack = null;
/** items: {label, keys, run, off, on} or null for a divider. */
function openMenu(x, y, items) {
  menuBack = document.activeElement; items = items.filter((it, i, a) => it || (i && a[i - 1] && i < a.length - 1));
  menuEl.replaceChildren(...items.map((it) => (it ? h("button", { type: "button", role: it.on != null ? "menuitemcheckbox" : "menuitem", "aria-checked": it.on != null ? String(!!it.on) : null, tabindex: "-1", disabled: it.off, "data-cm": `menu.${it.label.toLowerCase().replace(/[^a-z0-9]+/g, "_")}`, onclick: () => { closeMenu(); quiet(it.run()); } }, h("span", {}, it.label), it.keys ? h("kbd", {}, nice(it.keys)) : null) : h("hr"))));
  menuEl.hidden = false; const r = menuEl.getBoundingClientRect(); menuEl.style.left = clamp(x, 6, innerWidth - r.width - 6) + "px"; menuEl.style.top = clamp(y, 6, Math.max(6, innerHeight - r.height - 6)) + "px"; $("button:not(:disabled)", menuEl)?.focus();
}
function closeMenu() { if (menuEl.hidden) return; menuEl.hidden = true; if (menuBack?.isConnected) menuBack.focus({ preventScroll: true }); }
menuEl.addEventListener("keydown", (e) => {
  const list = $$("button:not(:disabled)", menuEl), i = list.indexOf(document.activeElement), go = (n) => list[(n + list.length) % list.length]?.focus();
  if (e.key === "ArrowDown") go(i + 1); else if (e.key === "ArrowUp") go(i - 1); else if (e.key === "Home") go(0); else if (e.key === "End") go(-1); else if (e.key === "Escape" || e.key === "Tab") closeMenu(); else if (e.key.length === 1) { const n = [...list.slice(i + 1), ...list].find((b) => b.textContent.toLowerCase().startsWith(e.key.toLowerCase())); n?.focus(); return; } else return;
  e.preventDefault(); e.stopPropagation();
});
addEventListener("pointerdown", (e) => { if (!menuEl.hidden && !e.target.closest("#menu")) closeMenu(); if (!$("#attachPop").hidden && !e.target.closest("#attachPop, #attachBtn")) Chat.menu(false); if (!$("#moreSheet").hidden && !e.target.closest("#moreSheet, #moreBtn")) $("#moreSheet").hidden = true; }, true);
const act = (label, over) => { const a = ACTIONS.find((x) => x.label === label); return { label, keys: a.keys, run: a.run, ...over }; };
function timelineMenu(x, y, c, track, time) {
  const sel = selected(), items = [];
  if (c || (time == null && sel.length && !track)) {
    const one = sel.length === 1;
    items.push(act("Split at the playhead"), act("Trim the start to the playhead"), act("Trim the end to the playhead"), null, act("Copy"), act("Cut"), act("Duplicate"), act("Delete"), null);
    if (sel.some((s) => isPicture(s.track.kind))) items.push(act("Mirror", { on: !!sel[0].raw.transform?.flip_h }), act("Play backwards", { on: !!sel[0].raw.reverse }), one && act("Rotate a quarter turn"));
    if (sel.some(hasSound)) items.push(act("Mute or unmute", { label: sel[0].raw.mute ? "Unmute" : "Mute" })); items.push({ label: "Open in the inspector", keys: "Enter", run: () => inspect(S.itab) }, { label: "Ask the director about this", run: () => { Chat.ctx.selection = true; setFrame("agent"); } }, null);
  }
  const at = time ?? S.t, gap = track && time != null && !c && track.kind !== "captions" && track.clips.some((k) => k.start > at) && !track.clips.some((k) => k.start <= at && k.end > at);
  if (gap) items.push({ label: "Close this gap", run: () => closeGapAt(track, at) });
  items.push({ ...act("Paste at the playhead"), label: time != null && !c ? "Paste here" : "Paste at the playhead", off: !clipboard, run: () => (time != null && !c ? putCopies(clipboard, at, `paste ${plural(clipboard.length, "clip")}`) : paste()) }, { label: "Add a marker here", keys: time == null ? "M" : "", run: () => addMarker(at) });
  if (track && track.kind !== "captions") items.push(null, { label: `Select everything on ${track.name}`, run: () => selectMany(track.clips.map((k) => k.id)) }, { label: "Close gaps on this track", keys: "G", run: () => closeGaps(track) }, { label: "Lock track", on: !!track.locked, run: () => setTrack(track, { locked: !track.locked }) }, track.kind !== "text" && { label: "Mute track", on: !!track.muted, run: () => setTrack(track, { muted: !track.muted }) }, track.kind !== "audio" && { label: "Hide track", on: !!track.hidden, run: () => setTrack(track, { hidden: !track.hidden }) });
  if (S.in != null || S.out != null) items.push(null, act("Cut the in/out range from every track"), act("Clear in and out"));
  const m = (S.p?.markers || []).find((k) => Math.abs(parseRat(k.time) - S.t) < 0.5 / S.fps); if (m) items.push({ label: `Delete marker ${m.label || ""}`.trim(), run: () => markerOps("delete marker", [{ op: "remove_marker", marker_id: m.id }]) });
  if (!c) items.push(null, ...["video", "overlay", "text", "audio"].map((k) => ({ label: `Add ${k === "audio" ? "an audio" : k === "overlay" ? "an overlay" : `a ${k}`} track`, run: () => quiet(run("timeline_add_track", { kind: k })) })));
  openMenu(x, y, items.filter((i) => i !== false && i !== undefined));
}
function openTimelineMenu() { const c = selected()[0], n = c && T.nodes.get(c.id)?.el, r = (n || $("#tlMenuBtn")).getBoundingClientRect(); timelineMenu(n ? clamp(r.left + 16, T.headW, innerWidth - 240) : r.left, n ? r.top + 24 : r.bottom + 4, c, c?.track || mainTrack(), null); }

// ---------------------------------------------------------------- palette and shortcuts
let palItems = [], palAt = 0, overBack = null;
function overlay(el, on) { $("#scrim").hidden = !on; el.hidden = !on; if (on) overBack = document.activeElement; else if (overBack?.isConnected) overBack.focus({ preventScroll: true }); }
function openPalette() { closeMenu(); overlay($("#palette"), true); const i = $("#paletteInput"); i.value = ""; loadFx(); searchPalette(); i.focus(); }
function searchPalette() {
  const q = $("#paletteInput").value.trim().toLowerCase(), more = [];
  if (q) {
    for (const l of looks()) more.push({ group: "Look", label: words(l.name), run: () => applyTo(targets(), (ids) => run("fx_apply_look", { name: l.name, clip_ids: ids })) });
    for (const t of Object.keys(S.fx?.effects || {})) if (BANDS[t] && !["look", "lut", "color_grade"].includes(t)) more.push({ group: "Effect", label: BANDS[t].label, run: () => applyTo(targets(), (ids) => run("fx_apply", { clip_ids: ids, effect: { ...defaults(t), type: t } })) });
    for (const t of S.fx?.transitions || []) more.push({ group: "Transition", label: words(t.kind), run: () => applyTo(targets(), (ids) => run("transition_apply", { clip_ids: ids, kind: t.kind })) });
    (mainTrack()?.clips || []).forEach((c, i) => more.push({ group: "Shot", label: `${i + 1} ${clipName(c)}`, run: () => focusClip(c) }));
    more.push({ group: "Director", label: `Ask: ${$("#paletteInput").value.trim()}`, last: true, run: () => { setFrame("agent"); $("#prompt").value = $("#paletteInput").value.trim(); Chat.grow(); $("#prompt").focus(); } });
  }
  const parts = q.split(/\s+/), score = (a) => { const l = a.label.toLowerCase(), g = `${l} ${a.group.toLowerCase()}`; return a.last ? 0.1 : !parts.every((p) => g.includes(p)) ? 0 : l.startsWith(q) ? 3 : l.includes(q) ? 2 : 1; };
  const pool = [...ACTIONS, ...more]; palItems = q ? pool.map((a) => [score(a), a]).filter((x) => x[0]).sort((a, b) => b[0] - a[0]).slice(0, 40).map((x) => x[1]) : ACTIONS.filter((a) => a.group !== "Play").slice(0, 40); palAt = 0; drawPalette();
}
function drawPalette() {
  $("#paletteList").replaceChildren(...palItems.map((a, i) => h("li", { role: "option", id: `pal${i}`, "aria-selected": String(i === palAt), "data-cm": `palette.item.${i}`, onclick: () => runPalette(i), onpointermove: () => { if (palAt !== i) { palAt = i; markPalette(); } } }, h("span", { class: "grp" }, a.group), h("span", {}, a.label), a.keys ? h("kbd", {}, nice(a.keys)) : null))); markPalette();
}
function markPalette() { $$("#paletteList li").forEach((l, i) => l.setAttribute("aria-selected", String(i === palAt))); const el = $(`#pal${palAt}`); $("#paletteInput").setAttribute("aria-activedescendant", el ? el.id : ""); el?.scrollIntoView({ block: "nearest" }); }
function runPalette(i) { const a = palItems[i]; if (!a) return; overlay($("#palette"), false); quiet(a.run()); }
$("#paletteInput").addEventListener("input", searchPalette);
$("#palette").addEventListener("keydown", (e) => { const n = palItems.length; if (e.key === "ArrowDown") palAt = (palAt + 1) % n; else if (e.key === "ArrowUp") palAt = (palAt - 1 + n) % n; else if (e.key === "Enter") { e.preventDefault(); return runPalette(palAt); } else if (e.key === "Escape") { overlay($("#palette"), false); return e.stopPropagation(); } else if (e.key === "Tab") return e.preventDefault(); else return; e.preventDefault(); markPalette(); });
function openShortcuts() {
  const box = $("#shortcuts"), groups = [...new Set(ACTIONS.filter((a) => a.keys).map((a) => a.group))];
  box.replaceChildren(h("header", {}, h("h2", {}, "Keyboard shortcuts"), h("button", { class: "icon-btn", type: "button", "aria-label": "Close", "data-cm": "shortcuts.close", onclick: () => overlay(box, false) }, icon("close"))), h("div", { class: "keys" }, ...groups.map((g) => h("section", {}, h("h3", {}, g), h("dl", {}, ...ACTIONS.filter((a) => a.group === g && a.keys).flatMap((a) => [h("dt", {}, a.label), h("dd", {}, ...nice(a.keys).split("+").map((k) => h("kbd", {}, k || "+")))])))), h("section", {}, h("h3", {}, "While dragging"), h("dl", {}, h("dt", {}, "Turn snapping off or on"), h("dd", {}, h("kbd", {}, "Alt")), h("dt", {}, "Add to the selection"), h("dd", {}, h("kbd", {}, "Shift")), h("dt", {}, "Zoom the timeline"), h("dd", {}, h("kbd", {}, "Ctrl"), "wheel"), h("dt", {}, "Cancel"), h("dd", {}, h("kbd", {}, "Esc"))))));
  overlay(box, true); box.focus();
}
$("#shortcuts").addEventListener("keydown", (e) => { if (e.key === "Escape" || e.key === "?") { e.preventDefault(); e.stopPropagation(); overlay($("#shortcuts"), false); } else if (e.key === "Tab") { e.preventDefault(); $("button", $("#shortcuts")).focus(); } });
$("#scrim").onclick = () => { overlay($("#palette"), false); overlay($("#shortcuts"), false); };

// ---------------------------------------------------------------- buttons
const wire = { undoBtn: undo, redoBtn: redo, tlUndo: undo, tlRedo: redo, splitBtn: splitAtPlayhead, trimL: () => trimToPlayhead("start"), trimR: () => trimToPlayhead("end"), deleteBtn: deleteSelection, dupBtn: duplicate, gapsBtn: () => closeGaps(), markerBtn: () => addMarker(), inBtn: () => setRange(S.t, S.out), outBtn: () => setRange(S.in, S.t), snapBtn: toggleSnap, rippleBtn: toggleRipple, skimBtn: toggleSkim, loopBtn: toggleLoop, fitBtn: () => zoomFit(), zoomOut: () => zoomTo(S.pps / 1.4), zoomIn: () => zoomTo(S.pps * 1.4), playBtn: togglePlay, toStart: () => { seek(0); reveal(0); }, toEnd: () => { seek(dur()); reveal(dur()); }, stepBack: () => stepBy(-1), stepFwd: () => stepBy(1), fullBtn: fullscreen, paletteBtn: openPalette, helpBtn: openShortcuts, exportTop: () => setFrame("export"), scoreBtn: () => setFrame("critic"), inspectorBtn: () => toggleDock("inspector"), directorBtn: () => toggleDock("director"), dockClose: () => (narrow.matches ? setFrame("preview") : toggleDock(S.dock)), ctReverse: oneClip(reverseClips), ctMirror: oneClip(flipClips), ctRotate: oneClip(rotateClip), ctCrop: () => inspect("video", "fit"), ctSpeed: () => inspect("speed") };
for (const [id, fn] of Object.entries(wire)) $("#" + id).addEventListener("click", () => quiet(fn()));
$("#tlMenuBtn").addEventListener("click", (e) => { const r = e.currentTarget.getBoundingClientRect(), c = selected()[0]; timelineMenu(r.left, r.bottom + 4, c, c?.track || mainTrack(), null); });
for (const b of $$(".tl-tools [data-tool]")) b.addEventListener("click", () => setTool(b.dataset.tool));
for (const b of $$("[data-frame]")) if (b !== app) b.addEventListener("click", () => { const f = b.dataset.frame; if (PAGES.includes(f) && S.frame === f && !phone.matches) return closePage(); setFrame(f === "timeline" && S.frame === "timeline" && !phone.matches ? "preview" : f); });
$("#guidesToggle").onchange = (e) => $("#safeGuides").classList.toggle("on", e.target.checked);
$("#monZoom").onchange = (e) => setMonZoom(e.target.value);
$("#aspectSel").onchange = (e) => quiet(run("project_set_settings", { aspect: e.target.value }, `Aspect ratio ${e.target.value}`));
const goTc = (el) => { const t = parseTc(el.value); if (t == null) { toast("Type a time such as 12.5 or 0:12:10.", true); shownTime(); } else { seek(t); reveal(S.t); } };
$("#timecode").addEventListener("keydown", (e) => { if (e.key === "Enter") { const el = e.currentTarget; goTc(el); el.blur(); el.value = tc(S.t); } });
$("#timecode").addEventListener("blur", (e) => (e.target.value = tc(S.t))); $("#timecode").addEventListener("focus", (e) => e.target.select());
// Arrow keys move along a row of tabs, as people using a screen reader expect.
document.addEventListener("keydown", (e) => { const tab = e.target.closest?.("[role=tab], [role=radio]"), list = tab?.closest("[role=tablist], [role=radiogroup]"); if (!list || !/^Arrow/.test(e.key)) return; const all = $$("[role=tab], [role=radio]", list), n = all.indexOf(tab) + (/Right|Down/.test(e.key) ? 1 : -1); e.preventDefault(); e.stopPropagation(); const next = all[(n + all.length) % all.length], cm = next.dataset.cm; next.click(); $(`[data-cm="${CSS.escape(cm)}"]`)?.focus(); }, true);

// ---------------------------------------------------------------- layout
// Sizes are fractions of the window, so they survive a change of screen.
const SPLITS = { splitWork: ["--lib-w", "libw", 0.2, 0.45, "x"], splitDir: ["--dock-w", "dockw", 0.18, 0.45, "x"], splitTl: ["--tl-h", "tl", 0.2, 0.72, "y"] };
function applySplits() { for (const [v, key, lo, hi] of Object.values(SPLITS)) if (saved[key] > 0) app.style.setProperty(v, `${(clamp(saved[key], lo, hi) * 100).toFixed(2)}${v === "--tl-h" ? "vh" : "vw"}`); else app.style.removeProperty(v); }
for (const [id, [v, key, lo, hi, axis]] of Object.entries(SPLITS)) {
  const el = $("#" + id), full = () => (axis === "x" ? innerWidth : innerHeight), now = () => (id === "splitWork" ? $("#work").offsetWidth : id === "splitDir" ? $("#dock").offsetWidth : $("#timeline").offsetHeight) / full(), sign = id === "splitWork" ? 1 : -1;
  const set = (f) => { remember({ [key]: clamp(f, lo, hi) }); applySplits(); layoutChanged(); el.setAttribute("aria-valuenow", Math.round(saved[key] * 100)); };
  el.setAttribute("aria-valuemin", lo * 100); el.setAttribute("aria-valuemax", hi * 100); el.setAttribute("aria-valuenow", Math.round((saved[key] || 0.3) * 100));
  el.addEventListener("pointerdown", (e) => { if (e.button) return; e.preventDefault(); const f0 = now(); el.classList.add("on"); const off = () => el.classList.remove("on"); startDrag(e, { cursor: axis === "x" ? "col-resize" : "row-resize", slop: 1, move: (_, dx, dy) => set(f0 + (sign * (axis === "x" ? dx : dy)) / full()), end: off, cancel: off }); });
  el.addEventListener("dblclick", () => { remember({ [key]: null }); applySplits(); layoutChanged(); });
  el.addEventListener("keydown", (e) => { const d = { ArrowRight: 1, ArrowLeft: -1, ArrowUp: -1, ArrowDown: 1 }[e.key]; if (d && (axis === "x") === /Left|Right/.test(e.key)) { e.preventDefault(); set(now() + sign * d * 0.02); } });
}
const layoutChanged = perFrame(() => { measure2(); drawNow(); if (!S.playing) Frames.refresh(); });
new ResizeObserver(perFrame(() => { fitFrame(); measure2(); drawTimeline(); })).observe($("#timeline")); new ResizeObserver(perFrame(() => fitFrame())).observe($("#monitorWell"));
/** The largest frame that fits the player, whatever its shape. */
function fitFrame() { const w = $("#monitorWell"), b = $("#frameBox"); if (w.classList.contains("zoomed") || !S.p) return; const { width: W, height: H } = S.p.settings, a = W / H, cw = w.clientWidth - 16, ch = w.clientHeight - 16; if (cw < 10 || ch < 10) return; const width = Math.floor(Math.min(cw, ch * a)); b.style.width = width + "px"; }

/** Things that follow the selection outside the timeline. */
function selectionUi() {
  const s = selected(), pic = s.some((c) => isPicture(c.track.kind) && c.type === "media"), snd = s.some((c) => c.type === "media"); $("#clipTools").hidden = !snd;
  $("#ctMirror").hidden = $("#ctCrop").hidden = !pic; $("#ctRotate").hidden = !pic || s.length > 1; $("#ctReverse").hidden = $("#ctSpeed").hidden = !snd || s.every((c) => c.asset?.kind === "image");
  $("#ctReverse").setAttribute("aria-pressed", String(!!s[0]?.raw.reverse)); $("#ctMirror").setAttribute("aria-pressed", String(!!s[0]?.raw.transform?.flip_h)); Chat.drawContext();
}

// ================================================================= events
let es, lastHash = "", lostAt = 0;
function connect() {
  es = new EventSource("/api/events?client=editor");
  es.onopen = () => { $("#conn").hidden = true; if (lostAt) { lostAt = 0; /* Edits and the end of a turn may have been missed. */ if (Chat.turn) Chat.turn.foreign = true; refresh(); api("/api/agent").then((r) => { if (r.busy !== S.agentBusy) Chat.busy(!!r.busy); }).catch(() => {}); } };
  es.onmessage = (m) => {
    let ev; try { ev = JSON.parse(m.data); } catch { return; }
    switch (ev.type) {
      case "save_failed": Save.fail(ev.error); break;
      case "hello": Save.check(); S.key = ev.agent; Chat.keyNote(); refresh(); Agents.soon(); break;
      case "agent_joined": toast(`${whoIs(ev.actor)} connected`); Agents.soon(); break;
      case "project_changed":
        // A finished preview copy changes nothing you can see: what is loaded stays good.
        if (ev.why === "proxy ready") (S.same ||= new Set()).add(S.hash); else if (ev.info?.hash !== S.hash) S.same = null;
        flight.events++; S.hash = ev.info?.hash || String(Date.now()); Chat.depth = ev.info?.undo ?? Chat.depth;
        if (S.hash !== lastHash) { if (lastHash) Save.done(); lastHash = S.hash; refresh(); }
        break;
      case "proxy_ready": case "proxy_failed": prepared(ev); break;
      case "tool_started": Follow.start(ev); break;
      case "activity": if (ev.actor !== "user") Agents.soon(); ev.summary = Save.read(ev.summary); Chat.activity(ev); Follow.done(ev); if (/^project_(create|open)/.test(ev.tool) && ev.ok) { if (Chat.turn) Chat.turn.foreign = true; log.replaceChildren(); Chat.steps = null; Chat.empty(); refresh().then(() => Chat.history()); if (S.frame === "settings" || !S.open) setFrame("preview"); } break;
      case "agent": Chat.event(ev); break;
      case "critic": setCritic(ev.report); break;
      case "export_done": addExports(ev.files); break;
      case "demo": if (ev.state === "started") Chat.agent("Building the demo: generating footage and music, then editing, reviewing and exporting."); else toast(ev.state === "done" ? "Demo finished. Press play." : "Demo failed: " + ev.error, ev.state !== "done"); break;
      case "agent_say": say(ev.text); break;
      case "ui_command": execUi(ev); break;
    }
  };
  es.onerror = () => { es.close(); lostAt ||= Date.now(); setTimeout(() => { if (lostAt) $("#conn").hidden = false; }, 1200); setTimeout(connect, 1500); };
}

// ================================================================= the director's marker
// The agent operates this screen through ui_* tools. A command acts and
// answers at once; the marker plays behind it. It does one thing at a time, so
// a person can follow: glide to a place, outline it, say what happens, rest a
// moment, then go on. When edits come faster than that it skips to the newest
// ones rather than rushing, and the agent never waits for the picture.
const nib = $("#nib"), marks = $("#marks"), KEEP = 3, REST = 520;
const trail = [];
let nibPos = { x: innerWidth - 120, y: innerHeight - 120 }, nibHide, nibBusy = false, nibFrame = 0, nibRest = 0;
function showNib() { clearTimeout(nibHide); nib.classList.add("on"); }
function hideNib(ms = 2500) { clearTimeout(nibHide); nibHide = setTimeout(() => { nib.classList.remove("on"); $("#nibSay").classList.remove("on"); }, ms); }
function placeNib(x, y) {
  nibPos = { x, y }; nib.style.transform = `translate3d(${x}px, ${y}px, 0)`;
  // The label stays on the screen: it changes sides near an edge.
  nib.classList.toggle("flip", x > innerWidth - 340); nib.classList.toggle("lift", y > innerHeight - 60);
}
/** Queue a stop: {x, y} or `at`, which finds the place when the marker sets
    off (the timeline may scroll first) and returns nothing to skip it. */
function visit(stop) {
  if (document.hidden) { if (stop.x != null) placeNib(stop.x, stop.y); return; }
  trail.push(stop); while (trail.length > KEEP) trail.shift();
  if (!nibBusy) walk();
}
const trace = (x, y, mark, text) => visit({ x, y, mark, text });
function walk() {
  const stop = trail.shift();
  if (!stop) { nibBusy = false; hideNib(S.agentBusy ? 6000 : 2500); return; }
  if (stop.at) { const p = stop.at(); if (!p) return walk(); Object.assign(stop, p); }
  nibBusy = true; showNib(); if (stop.text) say(stop.text, 6000);
  const { x, y } = stop, from = { ...nibPos }, dx = x - from.x, dy = y - from.y, dist = Math.hypot(dx, dy), hurry = trail.length > 1;
  const d = reduced || dist < 6 ? 0 : clamp(260 + dist * 0.45, 300, 780) * (hurry ? 0.7 : 1);
  const arrive = () => { placeNib(x, y); press(); stop.mark?.(); nibRest = setTimeout(walk, hurry ? 200 : REST); };
  if (!d) return arrive();
  // Nearly straight, with the least bend: slow away, slow in.
  const cx = (from.x + x) / 2 + dy * 0.05, cy = (from.y + y) / 2 - dx * 0.05, t0 = performance.now();
  const f = (now) => {
    const k = clamp((now - t0) / d, 0, 1), e = k < 0.5 ? 4 * k * k * k : 1 - Math.pow(-2 * k + 2, 3) / 2, u = 1 - e;
    placeNib(u * u * from.x + 2 * u * e * cx + e * e * x, u * u * from.y + 2 * u * e * cy + e * e * y);
    if (k < 1) nibFrame = requestAnimationFrame(f); else arrive();
  };
  nibFrame = requestAnimationFrame(f);
}
// A tab hidden mid-stroke gets no animation frames: drop the trail, don't hang it.
document.addEventListener("visibilitychange", () => { if (document.hidden) { cancelAnimationFrame(nibFrame); clearTimeout(nibRest); trail.length = 0; nibBusy = false; marks.replaceChildren(); } });
function press() { nib.classList.remove("press"); void nib.offsetWidth; nib.classList.add("press"); }
function svgEl(tag, attrs) { const e = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v); return e; }
/** Show one mark. The one before it bows out, so only one place is ever lit. */
function fadeMark(el, after = 1300) {
  for (const old of marks.children) old.classList.add("fade");
  marks.append(el); setTimeout(() => el.classList.add("fade"), after); setTimeout(() => el.remove(), after + 400);
}
/** A clean outline around the thing being worked on, kept inside the window. */
function drawFrame(r) {
  const x = Math.max(2, r.left - 4), y = Math.max(2, r.top - 4), w = Math.min(innerWidth - 2, r.right + 4) - x, hh = Math.min(innerHeight - 2, r.bottom + 4) - y;
  if (w > 0 && hh > 0) fadeMark(svgEl("rect", { x, y, width: w, height: hh, rx: 7 }));
}
function drawArrow(x1, y1, x2, y2) {
  const mx = (x1 + x2) / 2, my = (y1 + y2) / 2 - Math.min(40, Math.hypot(x2 - x1, y2 - y1) * 0.2);
  const ang = Math.atan2(y2 - my, x2 - mx), L = 13;
  const g = svgEl("g", {});
  const body = svgEl("path", { d: `M${x1} ${y1} Q${mx} ${my} ${x2} ${y2}` });
  const head = svgEl("path", { d: `M${x2 - L * Math.cos(ang - 0.45)} ${y2 - L * Math.sin(ang - 0.45)} L${x2} ${y2} L${x2 - L * Math.cos(ang + 0.45)} ${y2 - L * Math.sin(ang + 0.45)}` });
  g.append(body, head); stroke(body); fadeMark(g, 1400);
}
function stroke(p) {
  if (reduced || !p.getTotalLength) return;
  requestAnimationFrame(() => { const L = p.getTotalLength(); p.style.strokeDasharray = L; p.style.strokeDashoffset = L; p.getBoundingClientRect(); p.style.transition = "stroke-dashoffset 360ms cubic-bezier(.16,1,.3,1)"; p.style.strokeDashoffset = 0; });
}

// ---- the director at work
// An agent's edits go straight to the engine, so by themselves they would just
// appear. This acts them out: the marker goes to each clip that changed, takes
// the playhead there so the player shows the result, and says what it did.
// It never holds the agent up, and it leaves the view alone while a person is
// using the editor.
const Follow = {
  on: saved.follow !== false, human: 0, before: null,
  // Work that changes no clip still happens somewhere: point at its tab.
  PLACES: [[/^review_|^export_/, null], [/caption/, "captions"], [/^audio_/, "audio"], [/^(assets|stock|analyze|reference)_/, "assets"], [/^transition/, "transitions"], [/look|color/, "looks"], [/^text_/, "text"], [/^fx_/, "effects"]],
  watching() { return Follow.on && S.open && performance.now() - Follow.human > 4000; },
  set(on) { Follow.on = on; remember({ follow: on }); $("#followBtn").setAttribute("aria-pressed", String(on)); },
  start(ev) {
    if (ev.actor === "user" || !S.open) return;
    // Every load makes a new map, so this one stays as it is now.
    Follow.before ||= S.clips;
    const quick = /^(project_|skills_|fx_list|assets_list|timeline_inspect|reference_list)/.test(ev.tool);
    if (Follow.on && !quick) Follow.point(ev.tool, `${whoIs(ev.actor)} · ${stepName(ev.tool)}`);
  },
  async done(ev) {
    if (ev.actor === "user" || ev.tool.startsWith("ui_")) return;
    const old = Follow.before; Follow.before = null;
    if (!ev.ok || !old || !Follow.on) { if (Follow.on && !ev.ok) say(`${whoIs(ev.actor)} · That didn't work, trying another way`, 2500); return; }
    try { await loading; } catch { return; }
    const text = `${whoIs(ev.actor)} · ${stepName(ev.tool, ev.args)}`, stops = Follow.changed(old);
    const at = Number.isFinite(+ev.args?.at) && ev.args?.at != null ? +ev.args.at : null;
    if (!stops.length) return;
    // The edit itself is the thing to see: skip a tab not yet visited.
    for (let i = trail.length; i--; ) if (trail[i].tab) trail.splice(i, 1);
    for (const id of stops) visit({ text, at: () => Follow.goTo(id, at), mark: () => { const el = T.nodes.get(id)?.el; if (el && visible(el)) drawFrame(Follow.inView(el)); } });
  },
  /** The part of a clip that shows: a long one runs past the timeline's edges. */
  inView(el) {
    const r = el.getBoundingClientRect(), box = T.scroll.getBoundingClientRect();
    return { left: Math.max(r.left, box.left + T.headW), right: Math.min(r.right, box.right), top: Math.max(r.top, box.top), bottom: Math.min(r.bottom, box.bottom) };
  },
  /** Clips that are new or different, at most three. One edit often pushes
      every later clip along; those only moved, so they come last. */
  changed(old) {
    const plain = (c) => JSON.stringify({ ...c.raw, start: 0 }), hit = [], moved = [];
    for (const [id, c] of S.clips) {
      const was = old.get(id); if (was === c) continue;
      if (!was || was.track.id !== c.track.id || plain(was) !== plain(c)) hit.push(c); else if (was.start !== c.start) moved.push(c);
    }
    const list = (hit.length ? hit : moved.slice(0, 1)).sort((a, b) => a.start - b.start);
    // Spread over a long list, so a pass over the whole edit looks like one.
    return (list.length > 3 ? [list[0], list[list.length >> 1], list.at(-1)] : list).map((c) => c.id);
  },
  goTo(id, at) {
    const c = S.clips.get(id); if (!c || !visible(T.scroll)) return;
    const t = at != null && at >= c.start && at < c.end ? at : c.start + Math.min(0.5, (c.end - c.start) / 2);
    if (Follow.watching()) { reveal(c.start, c.end); drawWindow(true); if (!S.playing) seek(t); T.nodes.get(id)?.el.scrollIntoView({ block: "nearest", inline: "nearest" }); }
    const el = T.nodes.get(id)?.el; if (!el || !visible(el)) return;
    const r = el.getBoundingClientRect(), box = T.scroll.getBoundingClientRect();
    return { x: clamp(box.left + T.headW + t * S.pps - T.scroll.scrollLeft, Math.max(r.left, box.left + T.headW) + 4, Math.min(r.right, box.right) - 4), y: r.top + r.height / 2 };
  },
  point(tool, text) {
    const place = /^review_/.test(tool) ? "critic" : /^export_/.test(tool) ? "export" : Follow.PLACES.find(([re]) => re.test(tool))?.[1];
    const tab = place && $$(`[data-frame="${place}"]`).find((b) => b.tagName === "BUTTON" && visible(b));
    if (tab) visit({ tab: true, text, at: () => { const { x, y } = center(tab); return { x, y }; }, mark: () => drawFrame(tab.getBoundingClientRect()) });
    else say(text, 4000);
  },
};
for (const type of ["pointerdown", "keydown", "wheel"]) addEventListener(type, (e) => { if (e.isTrusted) Follow.human = performance.now(); }, { capture: true, passive: true });
$("#followBtn").onclick = () => { Follow.set(!Follow.on); Follow.human = 0; }; Follow.set(Follow.on);

let sayTimer;
function say(text, ms = 3800) {
  const b = $("#nibSay"); showNib(); b.textContent = text; b.classList.add("on"); b.title = text;
  clearTimeout(sayTimer); sayTimer = setTimeout(() => b.classList.remove("on"), ms);
  if (!nibBusy) hideNib(ms + 400);
}

function visible(el) { const r = el.getBoundingClientRect(); if (!(r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth)) return false; const s = getComputedStyle(el); return s.visibility !== "hidden" && s.display !== "none"; }
function labelOf(el) { return (el.getAttribute("aria-label") || el.getAttribute("title") || el.getAttribute("placeholder") || el.innerText || el.value || "").trim().replace(/\s+/g, " ").slice(0, 80); }
const nameOf = (el) => el.dataset.cm || labelOf(el);
const HOME = { motion: "motion", effect: "motion", inspector: "motion", effects: "effects", transitions: "transitions", looks: "looks", text: "text", adjust: "adjust", captions: "captions", audio: "audio", asset: "assets", assets: "assets", board: "storyboard", critic: "critic", export: "export", brief: "brief", settings: "settings", agent: "agent" };
function findTarget(t) {
  if (!t) return null;
  const q = String(t); selectionDraw.flush(); drawTimeline.flush();
  let el = document.querySelector(`[data-cm="${CSS.escape(q)}"]`);
  if (el && visible(el)) return el;
  if (el) { revealFor(el); if (visible(el)) return el; }
  // Not in the page yet: a clip out of view, or a control in a panel not open.
  const clip = q.startsWith("clip.") && S.clips.get(q.slice(5));
  if (clip) { if (phone.matches) setFrame("timeline"); reveal(clip.start, clip.end); drawWindow(true); el = T.nodes.get(clip.id)?.el; if (el) return el; }
  const home = HOME[q.split(".")[0]];
  if (!el && home && S.open) { setFrame(home); el = document.querySelector(`[data-cm="${CSS.escape(q)}"]`); if (el) { revealFor(el); if (visible(el)) return el; } }
  const want = q.toLowerCase();
  const cands = $$("button, a, input, select, textarea, [role=button], [data-cm]").filter(visible);
  return cands.find((c) => labelOf(c).toLowerCase() === want) || cands.find((c) => (c.dataset.cm || "").toLowerCase().endsWith(want)) || cands.find((c) => labelOf(c).toLowerCase().includes(want)) || el;
}
function mustFind(t) { const el = findTarget(t); if (!el) throw new Error(`no control '${t}' on screen. Call ui_snapshot for ids.`); return el; }
function revealFor(el) {
  const p = el.closest("[data-panel]")?.dataset.panel, f = p || (el.closest("#director") ? "agent" : null);
  if (f && f !== "welcome" && !visible(el)) setFrame(f);
  // A control inside a tab, a part or a folded section: open it.
  const tab = el.closest("[data-tab]"), sub = el.closest("[data-sub]"), cat = el.closest("[data-cat]"), sec = el.closest("details:not([open])");
  if (sec) sec.open = true;
  if (tab?.hidden) { S.itab = tab.dataset.tab; $$("#inspector [data-tab]").forEach((x) => (x.hidden = x !== tab)); $$("#inspector [data-itab]").forEach((x) => x.setAttribute("aria-selected", String(x.dataset.itab === S.itab))); }
  if (sub?.hidden) { const box = sub.parentNode, t = sub.closest("[data-tab]").dataset.tab; S.isub = { ...S.isub, [t]: sub.dataset.sub }; $$("[data-sub]", box).forEach((x) => (x.hidden = x !== sub)); $$("[data-isub]", box).forEach((x) => x.setAttribute("aria-selected", String(x.dataset.isub === sub.dataset.sub))); }
  if (cat?.hidden) { chosen[p] = cat.dataset.cat; renderPanel(); }
  if (el.closest("#attachPop")?.hidden) Chat.menu(true);
  el.scrollIntoView({ block: "nearest", inline: "nearest" });
}
const center = (el) => { const r = el.getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2, r }; };

function describe(el, box = true) {
  const o = { id: el.dataset.cm, role: el.getAttribute("role") || el.tagName.toLowerCase(), label: labelOf(el) };
  if ("value" in el && el.tagName !== "BUTTON" && el.type !== "password") o.value = el.type === "checkbox" ? el.checked : String(el.value).slice(0, 120);
  if (el.disabled) o.disabled = true;
  if (el.getAttribute("aria-selected") === "true" || el.getAttribute("aria-pressed") === "true") o.active = true;
  if (box) { const r = el.getBoundingClientRect(); o.box = [Math.round(r.left), Math.round(r.top), Math.round(r.width), Math.round(r.height)]; }
  return o;
}
/** What the agent needs to know after acting, without a second look. */
function uiState() {
  const sel = [...S.sel].slice(0, 20).map((id) => { const f = findClip(id); return f ? { id, name: clipName(f.clip), track: f.track.id, start: f.clip.start, end: f.clip.end } : { id }; });
  return {
    frame: S.frame, project: S.p?.name || null, playhead: +S.t.toFixed(3), duration: +dur().toFixed(3), playing: S.playing,
    selection: sel, undo: S.undo || null, redo: S.redo || null, agent_busy: S.agentBusy,
    tracks: S.tracks.map((t) => ({ id: t.id, name: t.name, kind: t.kind, clips: t.clips.length, ...(t.muted && { muted: true }), ...(t.locked && { locked: true }), ...(t.hidden && { hidden: true }) })),
  };
}
/** Optional narrowing: `within` a control id, `match` text in id or label,
    `ids` exact ids, `limit`, `boxes: false` to leave out coordinates. */
function snapshot({ within, match, ids, limit = 220, boxes = true } = {}) {
  const root = within ? mustFind(within) : document;
  const want = match && String(match).toLowerCase(), set = Array.isArray(ids) && new Set(ids);
  selectionDraw.flush(); drawTimeline.flush(); const all = $$("[data-cm]", root).filter((el) => (!set || set.has(el.dataset.cm)) && (!want || (el.dataset.cm + " " + labelOf(el)).toLowerCase().includes(want)) && visible(el));
  const controls = all.slice(0, limit).map((el) => describe(el, boxes));
  const more = all.length - controls.length;
  return { viewport: [innerWidth, innerHeight], ...uiState(), controls, ...(more > 0 && { more }), summary: `${S.frame} frame, ${controls.length} controls${more > 0 ? ` (${more} more; narrow with within or match)` : " visible"}` };
}
/** Wait for the edits this command started, so the reply shows their result.
    Bounded: a render or an import must not hold the agent. */
async function settle(before, cap = 1200) {
  const end = performance.now() + cap;
  while (performance.now() < end) {
    const waitingForEvent = flight.made > before.made && flight.events === before.events && performance.now() < before.at + 60;
    if (!flight.n && !loading && !waitingForEvent) return true;
    await sleep(4);
  }
  return false;
}
const circled = (el) => { const c = center(el); trace(c.x, c.y, () => drawFrame(c.r)); return c; };

const UI = {
  navigate({ frame }) {
    const tab = $$(`[data-frame="${CSS.escape(String(frame))}"]`).find((b) => b.tagName === "BUTTON" && visible(b));
    if (tab) circled(tab);
    setFrame(frame);
    const panel = S.frame === "agent" ? $("#director") : $(`[data-panel="${CSS.escape(S.frame)}"]`);
    return { frame: S.frame, ...(panel && visible(panel) && { controls: $$("[data-cm]", panel).filter(visible).slice(0, 80).map((el) => describe(el, false)) }), summary: `opened ${S.frame}` };
  },
  snapshot(args) { return snapshot(args); },
  click({ target }) {
    const el = mustFind(target); revealFor(el);
    const c = circled(el); el.focus?.({ preventScroll: true });
    if (el.disabled) throw new Error(`'${nameOf(el)}' is disabled right now${el.title ? `: ${el.title}` : "."}`);
    // Real pointer events first: the timeline selects on press, not on click.
    const opts = { bubbles: true, cancelable: true, clientX: c.x, clientY: c.y, pointerId: 7, pointerType: "mouse", button: 0, isPrimary: true };
    el.dispatchEvent(new PointerEvent("pointerdown", { ...opts, buttons: 1 })); el.dispatchEvent(new PointerEvent("pointerup", opts));
    el.click();
    return { clicked: nameOf(el), summary: `clicked ${nameOf(el)}` };
  },
  type({ target, text, submit }) {
    const el = mustFind(target); if (!("value" in el) || el.tagName === "BUTTON") throw new Error(`'${target}' is not a text field. Call ui_snapshot for ids.`);
    revealFor(el); circled(el); el.focus({ preventScroll: true });
    const str = String(text ?? "");
    if (el.tagName === "SELECT") {
      const o = [...el.options].find((o) => o.value === str) || [...el.options].find((o) => o.text.toLowerCase() === str.toLowerCase());
      if (!o) throw new Error(`'${target}' has no option '${str}'. Options: ${[...el.options].map((o) => o.value || o.text).join(", ")}`);
      el.value = o.value;
    } else el.value = str;
    el.dispatchEvent(new Event("input", { bubbles: true })); el.dispatchEvent(new Event("change", { bubbles: true }));
    if (submit) { const form = el.closest("form"); if (form) form.requestSubmit(); else el.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true })); }
    return { typed: str.length, value: el.value, summary: `typed into ${nameOf(el)}` };
  },
  drag({ target, dx = 0, dy = 0 }) {
    const el = mustFind(target); revealFor(el); const c = center(el);
    trace(c.x, c.y);
    trace(c.x + dx, c.y + dy, () => drawArrow(c.x, c.y, c.x + dx, c.y + dy));
    if (el.matches("input[type=range]")) {
      // Synthetic pointers don't move a native slider: set the value they would reach.
      const min = +el.min || 0, max = el.max === "" ? 100 : +el.max, step = +el.step || 1;
      const v = clamp(+el.value + (dx / Math.max(1, c.r.width)) * (max - min), min, max);
      el.value = min + Math.round((v - min) / step) * step;
      el.dispatchEvent(new Event("input", { bubbles: true })); el.dispatchEvent(new Event("change", { bubbles: true }));
      return { value: +el.value, summary: `set ${nameOf(el)} to ${el.value}` };
    }
    const opts = (x, y, buttons = 1) => ({ bubbles: true, cancelable: true, clientX: x, clientY: y, pointerId: 7, pointerType: "mouse", button: 0, buttons, isPrimary: true });
    el.dispatchEvent(new PointerEvent("pointerdown", opts(c.x, c.y)));
    for (const k of [0.3, 0.7, 1]) el.dispatchEvent(new PointerEvent("pointermove", opts(c.x + dx * k, c.y + dy * k)));
    el.dispatchEvent(new PointerEvent("pointerup", opts(c.x + dx, c.y + dy, 0)));
    return { summary: `dragged ${nameOf(el)} by ${dx},${dy}` };
  },
  scroll({ target, dy = 300 }) {
    const el = target ? mustFind(target) : S.frame === "agent" ? log : $("#workBody");
    const box = el.closest(".work-body, .log, .tl-scroll, .lib-main, .dock-body") || el;
    const c = center(box); trace(c.x, c.y);
    box.scrollBy({ top: dy, behavior: "instant" });
    return { scroll: Math.round(box.scrollTop), summary: `scrolled ${dy}px` };
  },
  key({ key }) {
    const parts = String(key).toLowerCase().split("+"); const k = parts.pop() || "+";
    const map = { space: " ", del: "Delete", delete: "Delete", backspace: "Backspace", left: "ArrowLeft", right: "ArrowRight", up: "ArrowUp", down: "ArrowDown", home: "Home", end: "End", esc: "Escape", escape: "Escape", enter: "Enter", tab: "Tab" };
    const shift = parts.includes("shift");
    const ev = new KeyboardEvent("keydown", { key: map[k] || (shift ? k.toUpperCase() : k), ctrlKey: parts.includes("ctrl"), metaKey: parts.includes("cmd") || parts.includes("meta"), shiftKey: shift, altKey: parts.includes("alt"), bubbles: true, cancelable: true });
    (document.activeElement || document.body).dispatchEvent(ev);
    say(String(key).toUpperCase(), 1200);
    return { summary: `pressed ${key}` };
  },
  point({ target, note }) {
    const el = mustFind(target); revealFor(el); circled(el);
    el.classList.add("agent-focus"); setTimeout(() => el.classList.remove("agent-focus"), 2600);
    if (note) say(note);
    return { summary: `pointed at ${nameOf(el)}` };
  },
  seek({ time }) {
    const t = typeof time === "string" && time.includes("/") ? parseRat(time) : +time;
    if (!Number.isFinite(t)) throw new Error("give 'time' in seconds, e.g. 2.5");
    seek(t);
    if (visible(T.scroll)) { reveal(S.t); const r = T.scroll.getBoundingClientRect(); trace(r.left + T.headW + S.t * S.pps - T.scroll.scrollLeft, r.top + 12); }
    return { summary: `playhead at ${tc(S.t)}` };
  },
  say({ text }) { say(text, clamp(String(text).length * 70, 2500, 9000)); return { summary: "said" }; },
};

async function execUi(ev) {
  const fn = UI[ev.action];
  const before = { made: flight.made, events: flight.events, at: performance.now() };
  flight.error = null;
  let result;
  try {
    if (!fn) throw new Error(`unknown ui action '${ev.action}'`);
    result = fn(ev.args || {});
    if (ev.action !== "snapshot") {
      const done = flight.made > before.made || loading ? await settle(before) : true;
      if (flight.error) throw new Error(flight.error);
      result = { ...result, state: uiState(), ...(!done && { pending: "still working; the editor will update when it finishes" }) };
    }
  } catch (e) { result = { error: e.message }; }
  api("/api/ui/result", { id: ev.id, result }).catch(() => {});
}

// ================================================================= boot
const start = location.hash.slice(1);
applySplits(); app.classList.toggle("chat-wide", !!saved.chatWide); $("#chatWide").setAttribute("aria-pressed", String(!!saved.chatWide));
if (start === "agent" || (saved.dockIs !== "inspector" && start !== "motion")) S.dock = "director";
app.dataset.side = "lib"; setTool("select"); syncToggles(); placeNib(nibPos.x, nibPos.y); Chat.busy(false);
setFrame(FRAMES.includes(start) ? start : "preview");
for (const mq of [phone, narrow]) mq.addEventListener("change", () => setFrame(S.frame));
connect(); refresh().then(() => Chat.history());
api("/api/settings").then((s) => { S.key = s.agent; Chat.keyNote(); }).catch(() => {});
