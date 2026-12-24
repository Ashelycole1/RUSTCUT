/* Cinemind editor. Every edit goes through the same tool layer the agent
   uses (POST /api/tools/<name>), so undo, the activity log and the critic see
   human and AI work identically. The agent drives this screen through
   ui_command events; the marker cursor shows where it is working. */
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
const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;

// ---------------------------------------------------------------- state
const S = {
  open: false, sum: null, plan: null, undo: null, redo: null,
  frame: "preview", t: 0, pps: 60, sel: new Set(), touched: new Set(),
  fps: 30, hash: "", preview: null, playing: false,
  agentBusy: false, key: null, critic: null, exports: [],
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
async function tool(name, args = {}) {
  flight.n++; flight.made++;
  try { return await api(`/api/tools/${name}?actor=user`, args); }
  catch (e) { flight.error = e.message; throw e; }
  finally { flight.n--; }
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
async function busy(btn, fn) {
  btn.classList.add("busy"); btn.disabled = true;
  try { return await fn(); } catch { /* toasted */ } finally { btn.classList.remove("busy"); btn.disabled = false; }
}

// ---------------------------------------------------------------- time
function tc(sec) {
  const fps = Math.round(S.fps) || 30;
  const f = Math.max(0, Math.round(sec * fps));
  const ff = f % fps, s = Math.floor(f / fps);
  const p = (n) => String(n).padStart(2, "0");
  return `${p(Math.floor(s / 3600))}:${p(Math.floor(s / 60) % 60)}:${p(s % 60)}:${p(ff)}`;
}
const secs = (s) => (s < 10 ? s.toFixed(1) : Math.round(s)) + "s";
const dur = () => (S.sum ? S.sum.duration || 0 : 0);

// ---------------------------------------------------------------- frames
const PANEL_FRAMES = new Set(["brief", "storyboard", "motion", "captions", "audio", "assets", "critic", "export", "settings"]);
function setFrame(f) {
  if (f === "more") { $("#moreSheet").hidden = !$("#moreSheet").hidden; return; }
  $("#moreSheet").hidden = true;
  S.frame = f;
  app.dataset.frame = f;
  app.dataset.mode = !S.open && !["settings", "agent"].includes(f) ? "welcome" : PANEL_FRAMES.has(f) ? "panel" : "stage";
  for (const b of $$("[data-frame]", document)) if (b.closest(".rail, .tabbar")) b.setAttribute("aria-selected", String(b.dataset.frame === f));
  if (f === "agent") setTimeout(() => $("#prompt").focus(), 50);
  renderPanel();
  history.replaceState(null, "", "#" + f);
}

// ---------------------------------------------------------------- load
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
  const r = await api("/api/summary").catch(() => ({ open: false }));
  S.open = !!r.open;
  if (S.open) {
    S.sum = r.summary; S.plan = r.plan; S.undo = r.undo; S.redo = r.redo;
    const [n, d] = String(S.sum.settings.fps).split("/").map(Number);
    S.fps = d ? n / d : n || 30;
    S.t = clamp(S.t, 0, dur());
  } else { S.sum = null; }
  render();
}

function render() {
  const s = S.sum;
  $("#projectName").textContent = s ? s.name : "No project";
  $("#projectMeta").textContent = s ? `${s.settings.width}×${s.settings.height} · ${Math.round(S.fps * 100) / 100} fps · ${secs(s.duration)}` : "";
  $("#undoBtn").disabled = !S.undo; $("#undoBtn").title = S.undo ? `Undo ${S.undo} (Ctrl+Z)` : "Nothing to undo";
  $("#redoBtn").disabled = !S.redo; $("#redoBtn").title = S.redo ? `Redo ${S.redo} (Ctrl+Shift+Z)` : "Nothing to redo";
  if (s) {
    const ar = `${s.settings.width} / ${s.settings.height}`;
    document.documentElement.style.setProperty("--aspect", ar);
    $("#frameBox").classList.toggle("wide", s.settings.width > s.settings.height);
  }
  $("#durationTc").textContent = "/ " + tc(dur());
  setFrame(S.frame);
  renderTimeline();
  showFrame();
}

// ---------------------------------------------------------------- monitor
let frameReq = 0, frameTimer;
function showFrame(immediate) {
  $("#timecode").textContent = tc(S.t);
  placePlayhead();
  clearTimeout(frameTimer);
  frameTimer = setTimeout(loadFrame, immediate ? 0 : 90);
}
function loadFrame() {
  const empty = $("#frameEmpty"), slot = $("#frameSlot");
  if (!S.open || dur() <= 0) {
    slot.replaceChildren(); empty.hidden = false;
    $("#frameEmptyText").textContent = S.open ? "The timeline is empty. Import media in Assets, or ask the director." : "Open a project to see the program here.";
    return;
  }
  if (S.playing) return;
  if (!slot.firstChild) { empty.hidden = false; $("#frameEmptyText").textContent = "Rendering the frame…"; }
  const id = ++frameReq;
  const t = Math.min(S.t, Math.max(0, dur() - 1 / S.fps));
  const img = new Image();
  img.alt = `Program frame at ${tc(S.t)}`;
  $("#frameLoading").classList.add("on");
  img.onload = () => {
    if (id !== frameReq) return;
    $("#frameLoading").classList.remove("on");
    empty.hidden = true; slot.replaceChildren(img);
  };
  img.onerror = () => { if (id === frameReq) $("#frameLoading").classList.remove("on"); };
  img.src = `/api/frame?t=${t.toFixed(3)}&scale=0.5&h=${S.hash}`;
}
function seek(t) {
  S.t = clamp(t, 0, dur());
  if (S.playing) { stopPlay(); togglePlay(); } else showFrame();
}

// Playback streams the edit in short pieces (/api/chunk): the first plays as
// soon as it is rendered while the next ones render, two video elements swap
// at each boundary, and pieces stay cached until an edit touches them.
const CHUNK = 3;
const P = { gen: 0, i: 0, cur: null, next: null };
const chunkUrl = (i) => `/api/chunk?i=${i}&len=${CHUNK}&scale=0.5&h=${S.hash}`;
const chunkCount = () => Math.ceil(dur() / CHUNK - 1e-6);
function warm(i) { if (i < chunkCount()) fetch(chunkUrl(i)).catch(() => {}); }
function loadChunk(v, i) {
  return new Promise((res, rej) => {
    const ok = () => { off(); res(v); }, bad = () => { off(); rej(new Error("This part of the edit could not be rendered.")); };
    const off = () => { v.removeEventListener("canplay", ok); v.removeEventListener("error", bad); };
    v.addEventListener("canplay", ok); v.addEventListener("error", bad);
    v.dataset.chunk = i; v.preload = "auto"; v.src = chunkUrl(i); v.load();
  });
}
const ready = (v, i) => v.dataset.chunk == i && v.readyState >= 3 ? Promise.resolve(v) : loadChunk(v, i);

async function togglePlay() {
  const btn = $("#playBtn");
  if (S.playing) { stopPlay(); return; }
  if (!S.open || dur() <= 0) return;
  if (S.t >= dur() - 0.05) S.t = 0;
  const gen = ++P.gen;
  P.i = Math.floor(S.t / CHUNK);
  P.cur = $("#previewVideo"); P.next = $("#previewVideoB");
  S.playing = true; btn.replaceChildren(icon("pause")); btn.setAttribute("aria-label", "Pause"); btn.classList.add("playing", "busy");
  const first = loadChunk(P.cur, P.i);
  if (P.i + 1 < chunkCount()) loadChunk(P.next, P.i + 1).catch(() => {});
  warm(P.i + 2);
  try { await first; } catch (e) { if (gen === P.gen) { toast(e.message, true); stopPlay(); } return; }
  if (gen !== P.gen) return;
  btn.classList.remove("busy");
  P.cur.currentTime = Math.max(0, S.t - P.i * CHUNK);
  P.cur.hidden = false;
  P.cur.play().catch(() => stopPlay());
}
async function nextChunk() {
  const gen = P.gen, btn = $("#playBtn");
  P.i += 1;
  if (P.i >= chunkCount()) { stopPlay(); S.t = dur(); showFrame(true); return; }
  const done = P.cur; [P.cur, P.next] = [P.next, P.cur];
  if (P.cur.dataset.chunk != P.i || P.cur.readyState < 3) btn.classList.add("busy");
  try { await ready(P.cur, P.i); } catch (e) { if (gen === P.gen) { toast(e.message, true); stopPlay(); } return; }
  if (gen !== P.gen) return;
  btn.classList.remove("busy");
  P.cur.currentTime = 0; P.cur.hidden = false; done.hidden = true;
  P.cur.play().catch(() => stopPlay());
  if (P.i + 1 < chunkCount()) loadChunk(done, P.i + 1).catch(() => {});
  warm(P.i + 2);
}
function stopPlay() {
  P.gen++;
  const btn = $("#playBtn");
  for (const v of [$("#previewVideo"), $("#previewVideoB")]) { v.pause(); v.hidden = true; }
  S.playing = false; btn.classList.remove("playing", "busy"); btn.replaceChildren(icon("play")); btn.setAttribute("aria-label", "Play");
  showFrame(true);
}
for (const v of [$("#previewVideo"), $("#previewVideoB")]) {
  v.addEventListener("timeupdate", () => {
    if (!S.playing || v !== P.cur) return;
    S.t = Math.min(dur(), P.i * CHUNK + v.currentTime); $("#timecode").textContent = tc(S.t); placePlayhead(true);
  });
  v.addEventListener("ended", () => { if (S.playing && v === P.cur) nextChunk(); });
}

// ---------------------------------------------------------------- timeline
const LANE_H = { video: 60, overlay: 52, text: 40, audio: 52 };
function mainTrack() { return S.sum?.tracks.find((t) => t.kind === "video"); }
function clipName(c) { const s = c.source || {}; return c.label || s.name || s.text || s.color || "clip"; }
function shotNumbers() { const m = new Map(); (mainTrack()?.clips || []).forEach((c, i) => m.set(c.id, i + 1)); return m; }
function assetById(id) { return S.sum?.assets.find((a) => a.id === id); }

function renderTimeline() {
  const lanes = $("#lanes"), heads = $("#tlHeads"), canvas = $("#tlCanvas");
  lanes.replaceChildren(); heads.replaceChildren();
  if (!S.sum) return;
  const total = Math.max(dur() + 6, ($("#tlScroll").clientWidth || 800) / S.pps);
  canvas.style.width = total * S.pps + "px";
  renderRuler(total);
  const nums = shotNumbers();
  const order = [...S.sum.tracks].sort((a, b) => rank(a.kind) - rank(b.kind));
  for (const tr of order) {
    const lh = LANE_H[tr.kind] || 52;
    const head = h("div", { class: "tl-head", style: `--lane-h:${lh}px`, "data-cm": `track.${tr.id}` },
      h("b", { title: tr.name }, tr.name),
      tr.kind === "audio" || tr.kind === "video"
        ? h("button", { class: "icon-btn" + (tr.muted ? " off" : ""), "aria-label": tr.muted ? `Unmute ${tr.name}` : `Mute ${tr.name}`, "data-cm": `track.${tr.id}.mute`, onclick: () => run("timeline_set_track", { track_id: tr.id, muted: !tr.muted }) }, icon(tr.muted ? "mute" : "speaker"))
        : h("button", { class: "icon-btn" + (tr.hidden ? " off" : ""), "aria-label": tr.hidden ? `Show ${tr.name}` : `Hide ${tr.name}`, "data-cm": `track.${tr.id}.hide`, onclick: () => run("timeline_set_track", { track_id: tr.id, hidden: !tr.hidden }) }, icon("eye")));
    heads.append(head);
    const lane = h("div", { class: "lane", style: `--lane-h:${lh}px`, "data-track": tr.id, "data-kind": tr.kind, "data-cm": `lane.${tr.id}` });
    for (const c of tr.clips) lane.append(clipEl(c, tr, nums.get(c.id)));
    lanes.append(lane);
  }
  for (const m of S.sum.markers || []) lanes.append(h("div", { class: "marker", title: m.label, style: `left:${m.time * S.pps}px` }));
  placePlayhead();
  updateSel();
}
const rank = (k) => ({ text: 0, overlay: 1, video: 2, audio: 3 }[k] ?? 4);

function renderRuler(total) {
  const r = $("#ruler"); r.replaceChildren();
  const steps = [0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300];
  const major = steps.find((s) => s * S.pps >= 80) || 600;
  const minor = major / (major >= 10 ? 5 : 2);
  for (let t = 0; t <= total; t += minor) {
    const isMajor = Math.abs(t / major - Math.round(t / major)) < 1e-6;
    r.append(h("div", { class: "tick" + (isMajor ? "" : " minor"), style: `left:${t * S.pps}px` }, isMajor ? h("span", {}, tc(t).slice(3, 8)) : null));
  }
}

function clipEl(c, tr, n) {
  const kind = tr.kind === "video" || tr.kind === "overlay" ? (c.source?.color ? "color" : tr.kind) : tr.kind;
  const el = h("div", {
    class: "clip" + (S.sel.has(c.id) ? " selected" : "") + (S.touched.has(c.id) ? " touched" : ""),
    "data-kind": kind, "data-clip": c.id, "data-track": tr.id, "data-cm": `clip.${c.id}`,
    role: "button", tabindex: "0", "aria-label": `${clipName(c)}, ${secs(c.duration)} at ${tc(c.start)}`,
    style: `left:${c.start * S.pps}px;width:${Math.max(4, c.duration * S.pps)}px`,
  });
  const a = c.source?.asset && assetById(c.source.asset);
  // Video shows the clip's own first frame; stills and the rest use the asset thumbnail.
  const still = a?.kind === "video" ? `/api/thumb?asset=${encodeURIComponent(a.id)}&t=${Math.round((c.source.in || 0) * 10) / 10}` : a?.thumbnail && `/files/${a.thumbnail}`;
  if (still) el.append(h("div", { class: "clip-thumbs", style: `background-image:url("${still}")` }));
  if (c.transition_in) el.append(h("div", { class: "xfade", style: `width:${c.transition_in.duration * S.pps}px`, title: `${c.transition_in.kind} in` }));
  el.append(h("div", { class: "clip-label" }, n ? h("span", { class: "n" }, n) : tr.kind === "text" ? h("span", { class: "n" }, "T") : null, h("span", {}, clipName(c))));
  el.append(h("div", { class: "edge l", "data-edge": "start" }), h("div", { class: "edge r", "data-edge": "end" }));
  return el;
}

function placePlayhead(follow) {
  const ph = $("#playhead"); ph.style.left = S.t * S.pps + "px";
  if (follow) { const sc = $("#tlScroll"); const x = S.t * S.pps; if (x > sc.scrollLeft + sc.clientWidth - 60) sc.scrollLeft = x - 120; }
}

function select(id, additive) {
  if (!additive) S.sel.clear();
  if (id) { if (additive && S.sel.has(id)) S.sel.delete(id); else S.sel.add(id); S.touched.delete(id); }
  $$(".clip").forEach((el) => { el.classList.toggle("selected", S.sel.has(el.dataset.clip)); el.classList.toggle("touched", S.touched.has(el.dataset.clip)); });
  updateSel();
  if (S.frame === "motion" || S.frame === "storyboard") renderPanel();
}
function updateSel() {
  const n = S.sel.size;
  $("#tlSel").textContent = n ? (n === 1 ? clipName(findClip([...S.sel][0])?.clip || {}) : `${n} clips selected`) : "";
  $("#deleteBtn").disabled = !n;
}
function findClip(id) { for (const tr of S.sum?.tracks || []) for (const c of tr.clips) if (c.id === id) return { clip: c, track: tr }; return null; }

// pointer: drag to move (and across lanes), edges to trim, ruler to scrub
function snapTime(t, exclude) {
  const cands = [S.t, 0];
  for (const tr of S.sum.tracks) for (const c of tr.clips) if (c.id !== exclude) cands.push(c.start, c.end);
  let best = t, d = 8 / S.pps;
  for (const c of cands) if (Math.abs(c - t) < d) { d = Math.abs(c - t); best = c; }
  return best;
}
function timeAt(clientX) { const sc = $("#tlScroll"); return (clientX - sc.getBoundingClientRect().left + sc.scrollLeft) / S.pps; }

$("#tlScroll").addEventListener("pointerdown", (e) => {
  if (e.button !== 0 || !S.sum) return;
  const ruler = e.target.closest(".ruler");
  const clipNode = e.target.closest(".clip");
  if (ruler || !clipNode) {
    if (!clipNode && !ruler) select(null);
    seek(timeAt(e.clientX));
    const mv = (ev) => seek(timeAt(ev.clientX));
    const up = () => { removeEventListener("pointermove", mv); removeEventListener("pointerup", up); };
    addEventListener("pointermove", mv); addEventListener("pointerup", up);
    return;
  }
  e.preventDefault();
  const id = clipNode.dataset.clip; const info = findClip(id); if (!info) return;
  const edge = e.target.dataset.edge;
  const x0 = e.clientX, y0 = e.clientY;
  const { clip, track } = info;
  let moved = false, newStart = clip.start, newEdge = null, dest = track.id;
  select(id, e.shiftKey || e.ctrlKey || e.metaKey);
  try { clipNode.setPointerCapture(e.pointerId); } catch { /* a synthetic pointer from the agent */ }
  const onMove = (ev) => {
    const dx = (ev.clientX - x0) / S.pps;
    if (!moved && Math.abs(ev.clientX - x0) + Math.abs(ev.clientY - y0) < 4) return;
    moved = true; clipNode.classList.add("dragging");
    if (edge === "start") {
      newEdge = clamp(snapTime(clip.start + dx, id), 0, clip.end - 1 / S.fps);
      clipNode.style.left = newEdge * S.pps + "px"; clipNode.style.width = (clip.end - newEdge) * S.pps + "px";
    } else if (edge === "end") {
      newEdge = Math.max(clip.start + 1 / S.fps, snapTime(clip.end + dx, id));
      clipNode.style.width = (newEdge - clip.start) * S.pps + "px";
    } else {
      newStart = Math.max(0, snapTime(clip.start + dx, id));
      clipNode.style.left = newStart * S.pps + "px";
      const lane = document.elementsFromPoint(ev.clientX, ev.clientY).find((n) => n.classList?.contains("lane"));
      $$(".lane.drop").forEach((l) => l.classList.remove("drop"));
      if (lane && compatible(lane.dataset.kind, track.kind)) { dest = lane.dataset.track; if (dest !== track.id) lane.classList.add("drop"); }
    }
  };
  const onUp = async () => {
    clipNode.removeEventListener("pointermove", onMove); clipNode.removeEventListener("pointerup", onUp);
    $$(".lane.drop").forEach((l) => l.classList.remove("drop"));
    if (!moved) { seekIfOutside(clip); return; }
    try {
      if (edge) await tool("timeline_trim", { clip_id: id, edge, to: +newEdge.toFixed(4), ripple: false });
      else if (Math.abs(newStart - clip.start) > 1e-4 || dest !== track.id) await tool("timeline_move", { clip_id: id, start: +newStart.toFixed(4), track_id: dest !== track.id ? dest : undefined });
    } catch (err) { toast(err.message, true); renderTimeline(); }
  };
  clipNode.addEventListener("pointermove", onMove); clipNode.addEventListener("pointerup", onUp);
});
const compatible = (a, b) => a === b || (["video", "overlay"].includes(a) && ["video", "overlay"].includes(b));
function seekIfOutside(c) { if (S.t < c.start || S.t >= c.end) seek(c.start + Math.min(0.5, c.duration / 2)); }

$("#zoom").addEventListener("input", (e) => { const sc = $("#tlScroll"); const anchor = S.t; S.pps = +e.target.value; renderTimeline(); sc.scrollLeft = anchor * S.pps - sc.clientWidth / 2; });
$("#tlScroll").addEventListener("wheel", (e) => { if (!e.ctrlKey) return; e.preventDefault(); const z = $("#zoom"); z.value = clamp(S.pps * (e.deltaY < 0 ? 1.15 : 0.87), 10, 400); z.dispatchEvent(new Event("input")); }, { passive: false });

async function splitAtPlayhead() {
  const ids = S.sel.size ? [...S.sel] : (S.sum?.tracks || []).flatMap((t) => t.clips.filter((c) => S.t > c.start && S.t < c.end && t.kind === "video").map((c) => c.id));
  const hit = ids.map(findClip).filter((x) => x && S.t > x.clip.start + 1e-3 && S.t < x.clip.end - 1e-3);
  if (!hit.length) return toast("Put the playhead inside a clip to split it.", true);
  for (const { clip } of hit) await run("timeline_split", { clip_id: clip.id, at: +S.t.toFixed(4) }, false).catch(() => {});
  toast(hit.length === 1 ? "Split" : `Split ${hit.length} clips`);
}
async function deleteSelection() {
  if (!S.sel.size) return;
  const ids = [...S.sel]; S.sel.clear();
  await run("timeline_delete", { clip_ids: ids }, `Deleted ${ids.length === 1 ? "clip" : ids.length + " clips"}`).catch(() => {});
}
$("#splitBtn").onclick = splitAtPlayhead;
$("#deleteBtn").onclick = deleteSelection;
$("#undoBtn").onclick = () => run("project_undo", {});
$("#redoBtn").onclick = () => run("project_redo", {});
$("#playBtn").onclick = togglePlay;
$("#toStart").onclick = () => seek(0);
$("#toEnd").onclick = () => seek(Math.max(0, dur() - 1 / S.fps));
$("#guidesToggle").onchange = (e) => app.classList.toggle("guides", e.target.checked);
app.classList.add("guides");
$("#exportTop").onclick = () => setFrame("export");
$("#scoreBtn").onclick = () => setFrame("critic");

// ---------------------------------------------------------------- panels
function renderPanel() {
  const f = S.frame;
  if (f === "brief") renderBrief();
  else if (f === "storyboard") renderBoards();
  else if (f === "motion") renderInspector();
  else if (f === "captions") renderCaptions();
  else if (f === "audio") renderMixer();
  else if (f === "assets") renderAssets();
  else if (f === "critic") renderCritic();
  else if (f === "export") renderExports();
  else if (f === "settings") renderSettings();
}
const emptyState = (text, action) => h("div", { class: "empty" }, h("p", {}, text), action || null);
const askBtn = (label, msg) => h("button", { class: "btn btn-agent", type: "button", onclick: () => sendToAgent(msg) }, icon("agent"), label);

function renderBrief() {
  const b = S.sum?.brief || {}; const f = $("#briefForm");
  for (const k of ["goal", "platform", "tone", "audience"]) if (document.activeElement !== f[k]) f[k].value = b[k] || "";
  if (document.activeElement !== f.target_duration) f.target_duration.value = b.target_duration ? Math.round(parseRat(b.target_duration)) : "";
  const pv = $("#planView"); pv.replaceChildren();
  if (S.plan) pv.append(h("h4", {}, "Edit plan"), S.plan);
  renderRefs();
}
async function renderRefs() {
  const list = $("#refList");
  if (!S.open || !(S.sum?.assets || []).some((a) => a.license === "Reference")) return list.replaceChildren();
  let refs = [];
  try { refs = (await tool("reference_list")).data.references; } catch { return; }
  list.replaceChildren(...refs.map((r) => h("li", { "data-cm": `brief.reference.${r.asset_id}` },
    h("strong", {}, r.name.replace(/^Reference: /, "")),
    h("p", {}, r.profile?.description || "Measuring…"),
    h("div", { class: "row" },
      askBtn("Match my edit to it", `Study the reference "${r.name}" (reference_list) and re-cut this project to follow its pacing and rhythm, then run review_compare_reference and the critic.`)))));
}
$("#refForm").addEventListener("submit", (e) => {
  e.preventDefault(); const src = e.target.source.value.trim(); if (!src) return;
  if (!S.open) return toast("Open or create a project first", true);
  toast("Studying the reference. Long videos take a minute.");
  busy(e.submitter, async () => { await run("reference_add", { source: src }); e.target.source.value = ""; scheduleRefresh(); });
});
function parseRat(v) { if (typeof v === "number") return v; const [n, d] = String(v).split("/").map(Number); return d ? n / d : n; }
function briefArgs() {
  const f = $("#briefForm"); const a = { goal: f.goal.value.trim() };
  if (f.platform.value) a.platform = f.platform.value;
  if (f.target_duration.value) a.target_duration = +f.target_duration.value;
  if (f.tone.value.trim()) a.tone = f.tone.value.trim();
  if (f.audience.value.trim()) a.audience = f.audience.value.trim();
  return a;
}
$("#briefForm").addEventListener("submit", (e) => {
  e.preventDefault(); const a = briefArgs();
  if (!a.goal) return toast("Write the goal first: what must the video do?", true);
  busy(e.submitter || $("[data-cm='brief.save']"), () => run("project_set_brief", a, "Brief saved"));
});
$("#briefDirect").onclick = async () => {
  const a = briefArgs(); if (!a.goal) return toast("Write the goal first: what must the video do?", true);
  if (S.open) await run("project_set_brief", a, false).catch(() => {});
  sendToAgent(`Edit this project to the brief: ${a.goal}${a.platform ? ` for ${a.platform}` : ""}${a.target_duration ? `, about ${a.target_duration}s` : ""}${a.tone ? `, tone: ${a.tone}` : ""}. Plan first, then cut, review and fix until the critic passes.`);
};

function renderBoards() {
  const list = $("#boards"); list.replaceChildren();
  const clips = mainTrack()?.clips || [];
  $("#sbHint").textContent = clips.length ? `${clips.length} shots · ${secs(dur())}` : "";
  if (!clips.length) { list.append(h("li", {}, emptyState("No shots yet. Each clip on the main track becomes a numbered panel here.", askBtn("Ask the director to assemble", "Assemble a first cut from the imported media, then show me the storyboard.")))); return; }
  clips.forEach((c, i) => {
    const mid = c.start + Math.min(c.duration / 2, 1.5);
    list.append(h("li", { class: "board" + (S.sel.has(c.id) ? " selected" : "") + (S.touched.has(c.id) ? " touched" : ""), "data-cm": `board.${i + 1}`, tabindex: "0", role: "button", "aria-label": `Shot ${i + 1}: ${clipName(c)}`,
      onclick: () => { select(c.id); seek(c.start + 0.01); } },
      h("div", { class: "board-frame loading" }, h("img", { src: `/api/frame?t=${mid.toFixed(3)}&scale=0.3&h=${S.hash}`, alt: `Shot ${i + 1}`, loading: "lazy", onload: (e) => e.target.parentNode.classList.remove("loading") }), h("span", { class: "shotno" }, i + 1)),
      h("div", { class: "board-cap" }, h("b", {}, clipName(c)), h("span", {}, `${tc(c.start).slice(3)} · ${secs(c.duration)}${c.transition_in ? " · " + c.transition_in.kind : ""}`))));
  });
}

const LOOKS = ["teal_orange", "warm_film", "cool_night", "bleach_bypass", "noir", "vintage_fade", "vibrant_pop", "matte_pastel", "golden_hour", "moody_green", "clean_doc", "neon_cyber"];
function renderInspector() {
  const box = $("#inspector"); box.replaceChildren();
  const id = [...S.sel][0]; const info = id && findClip(id);
  if (!info) { box.append(emptyState("Select a clip on the timeline or storyboard to shape its motion, framing, transition and look.")); return; }
  const { clip } = info; const tf = clip.transform || { x: 0, y: 0, scale: 1, rotation: 0 };
  const slider = (label, key, min, max, step, val, fmt) => {
    const out = h("output", {}, fmt(val));
    const inp = h("input", { type: "range", min, max, step, value: val, "data-cm": `motion.${key}`, "aria-label": label,
      oninput: (e) => (out.textContent = fmt(+e.target.value)),
      onchange: (e) => run("timeline_update_clip", { clip_id: clip.id, patch: { transform: { [key]: +e.target.value } } }, `${label} ${fmt(+e.target.value)}`) });
    return h("div", { class: "slider" }, h("span", {}, label), inp, out);
  };
  box.append(h("div", { class: "insp-group" }, h("h3", {}, clipName(clip)), h("p", { class: "fine" }, `${tc(clip.start)} → ${tc(clip.end)} · ${secs(clip.duration)}${clip.speed !== 1 ? ` · ${clip.speed}×` : ""}`)));
  box.append(h("div", { class: "insp-group" }, h("h3", {}, "Framing"),
    slider("Scale", "scale", 0.5, 3, 0.01, tf.scale ?? 1, (v) => v.toFixed(2) + "×"),
    slider("Position X", "x", -1, 1, 0.01, tf.x ?? 0, (v) => v.toFixed(2)),
    slider("Position Y", "y", -1, 1, 0.01, tf.y ?? 0, (v) => v.toFixed(2)),
    slider("Rotation", "rotation", -45, 45, 0.5, tf.rotation ?? 0, (v) => v.toFixed(1) + "°"),
    h("div", { class: "pillset" }, ...["fill", "fit", "blur_fill"].map((m) => h("button", { class: "pill", type: "button", "aria-pressed": String(clip.fit === m), "data-cm": `motion.fit.${m}`, onclick: () => run("timeline_update_clip", { clip_id: clip.id, patch: { fit: m } }) }, m.replace("_", " "))))));
  const tk = clip.transition_in?.kind || "cut";
  box.append(h("div", { class: "insp-group" }, h("h3", {}, "Transition in"),
    h("div", { class: "pillset" }, ...["cut", "dissolve", "fade_black", "wipe_left", "slide_up", "zoom_in", "whip_left", "glitch"].map((k) => h("button", { class: "pill", type: "button", "aria-pressed": String(tk === k), "data-cm": `motion.transition.${k}`, onclick: () => run("transition_apply", { clip_ids: [clip.id], kind: k }) }, k.replace("_", " "))))));
  box.append(h("div", { class: "insp-group" }, h("h3", {}, "Push in (Ken Burns)"),
    h("div", { class: "row" }, h("button", { class: "btn", type: "button", "data-cm": "motion.push", onclick: () => run("fx_apply", { clip_ids: [clip.id], effect: { type: "zoom", from: 1, to: 1.12, easing: "ease_in_out" } }) }, "Slow push"),
      h("button", { class: "btn btn-quiet", type: "button", "data-cm": "motion.punch", onclick: () => run("fx_apply", { clip_ids: [clip.id], effect: { type: "zoom", from: 1.18, to: 1, easing: "ease_out" } }) }, "Punch out"))));
  box.append(h("div", { class: "insp-group" }, h("h3", {}, "Look"),
    h("div", { class: "pillset" }, ...LOOKS.map((l) => h("button", { class: "pill", type: "button", "data-cm": `motion.look.${l}`, onclick: () => run("fx_apply_look", { name: l, clip_ids: [clip.id] }) }, l.replace(/_/g, " "))))));
}

let fullProject = null;
async function renderCaptions() {
  const box = $("#captionsView"); box.replaceChildren();
  const caps = S.sum?.captions || [];
  if (!caps.length) { box.append(emptyState("No captions yet. Transcribe speech with Whisper, then build word-timed captions.", askBtn("Transcribe and caption", "Transcribe the speech in this project and add karaoke captions inside the caption-safe area."))); return; }
  try { fullProject = (await api("/api/project")).project; } catch { return; }
  for (const ct of fullProject.captions) {
    const preset = ct.style?.preset;
    box.append(h("div", { class: "insp-group" },
      h("h3", {}, `${ct.name} · ${ct.words.length} words`),
      h("div", { class: "pillset" }, ...["karaoke", "pop", "phrase", "bold_box"].map((p) => h("button", { class: "pill", type: "button", "aria-pressed": String(p === preset), "data-cm": `captions.preset.${p}`, onclick: () => run("text_style_captions", { captions_id: ct.id, preset: p }) }, p.replace("_", " ")))),
      h("div", { class: "words", "data-cm": `captions.words.${ct.id}` }, ...ct.words.map((w) => {
        const st = parseRat(w.start);
        return h("button", { class: "word" + (S.t >= st && S.t < parseRat(w.end) ? " now" : ""), type: "button", title: tc(st), onclick: () => seek(st + 0.01) }, w.text);
      }))));
  }
}

function renderMixer() {
  const box = $("#mixer"); box.replaceChildren();
  const tracks = (S.sum?.tracks || []).filter((t) => t.kind === "audio" || t.kind === "video");
  if (!tracks.length) { box.append(emptyState("No audio yet. Add music or footage with sound.")); return; }
  for (const tr of tracks) {
    const db = h("span", { class: "db" }, `${(tr.gain_db || 0).toFixed(1)} dB`);
    box.append(h("div", { class: "strip", "data-cm": `audio.${tr.id}` },
      h("div", {}, h("b", {}, tr.name), " ", h("span", { class: "role" }, tr.role || tr.kind)),
      h("div", { class: "row" }, db, h("button", { class: "icon-btn" + (tr.muted ? " off" : ""), "aria-label": tr.muted ? "Unmute" : "Mute", onclick: () => run("timeline_set_track", { track_id: tr.id, muted: !tr.muted }) }, icon(tr.muted ? "mute" : "speaker"))),
      h("input", { type: "range", min: -30, max: 12, step: 0.5, value: tr.gain_db || 0, "aria-label": `${tr.name} gain`, "data-cm": `audio.${tr.id}.gain`,
        oninput: (e) => (db.textContent = `${(+e.target.value).toFixed(1)} dB`),
        onchange: (e) => run("timeline_set_track", { track_id: tr.id, gain_db: +e.target.value }) })));
  }
  const lt = S.sum.settings.loudness_target;
  box.append(h("div", { class: "insp-group" }, h("h3", {}, "Delivery loudness"),
    h("div", { class: "pillset" }, ...[[-14, "Social −14"], [-16, "Web −16"], [-23, "Broadcast −23"]].map(([v, l]) => h("button", { class: "pill", type: "button", "aria-pressed": String(Math.abs(lt - v) < 0.1), "data-cm": `audio.lufs.${-v}`, onclick: () => run("audio_normalize", { target_lufs: v }) }, l + " LUFS"))),
    h("div", { class: "row" }, h("button", { class: "btn", type: "button", "data-cm": "audio.duck_on", onclick: () => run("audio_duck", { enabled: true }) }, "Duck music under speech"), h("button", { class: "btn btn-quiet", type: "button", "data-cm": "audio.duck_off", onclick: () => run("audio_duck", { enabled: false }) }, "No ducking"))));
}

function renderAssets() {
  const g = $("#assetGrid"); g.replaceChildren();
  const list = S.sum?.assets || [];
  if (!list.length) g.append(h("li", { style: "grid-column:1/-1" }, emptyState("Nothing imported. Paste a folder path above, or search free stock below. Every download is logged with its license.")));
  for (const a of list) {
    g.append(h("li", { class: "asset", "data-cm": `asset.${a.id}` },
      h("div", { class: "asset-thumb" }, a.thumbnail ? h("img", { src: `/files/${a.thumbnail}`, alt: "", loading: "lazy" }) : icon(a.kind === "audio" ? "audio" : "film")),
      h("div", { class: "asset-meta" }, h("b", { title: a.name }, a.name), h("span", {}, [a.kind, a.duration ? secs(a.duration) : null, a.size, a.license].filter(Boolean).join(" · "))),
      h("div", { class: "asset-actions" },
        h("button", { type: "button", "data-cm": `asset.${a.id}.add`, onclick: () => run(a.kind === "audio" ? "audio_add_music" : "timeline_add_clip", { asset_id: a.id }) }, a.kind === "audio" ? "Add as music" : "Add to timeline"))));
  }
}
$("#importForm").addEventListener("submit", (e) => {
  e.preventDefault(); const p = e.target.path.value.trim(); if (!p) return;
  busy(e.submitter, async () => { await run("assets_import", { paths: [p] }); e.target.path.value = ""; });
});
$("#searchForm").addEventListener("submit", (e) => {
  e.preventDefault(); const q = e.target.q.value.trim(); if (!q) return;
  busy(e.submitter, async () => {
    const r = await run("assets_search", { query: q, kind: e.target.kind.value }, false);
    const ul = $("#hits"); ul.replaceChildren();
    const hits = Array.isArray(r.data) ? r.data : r.data?.hits || [];
    if (!hits.length) ul.append(h("li", {}, emptyState(r.summary || "No results. Try concrete nouns: 'rainy street neon', 'hands typing laptop'.")));
    for (const x of hits) ul.append(h("li", { class: "hit" },
      x.thumbnail ? h("img", { src: x.thumbnail, alt: "", loading: "lazy", referrerpolicy: "no-referrer" }) : h("div", {}),
      h("div", {}, h("b", {}, x.title || x.ref), h("span", {}, [x.kind, x.duration && secs(x.duration), x.size, x.license, x.commercial_ok ? "commercial OK" : "non-commercial"].filter(Boolean).join(" · "))),
      h("button", { class: "btn", type: "button", onclick: (ev) => busy(ev.currentTarget, () => run("assets_fetch", { refs: [x.ref] })) }, "Get")));
  });
});

function renderCritic() {
  const box = $("#criticView"); box.replaceChildren(); const r = S.critic;
  if (!r) { box.append(emptyState("The critic measures pacing, the hook, caption safety, loudness, licenses and platform spec, and says how to fix each finding.")); return; }
  box.append(h("div", { class: "critic-score" }, h("span", { class: "big" }, r.score), h("span", { class: "verdict " + (r.passed ? "pass" : "fail") }, r.passed ? "Passes" : "Needs work"), h("span", { class: "fine" }, `${r.findings.length} finding${r.findings.length === 1 ? "" : "s"}`)));
  const m = r.metrics || {};
  const cells = Object.entries(m).filter(([, v]) => typeof v === "number" || typeof v === "string").slice(0, 12);
  if (cells.length) box.append(h("div", { class: "metrics" }, ...cells.map(([k, v]) => h("div", { class: "metric" }, h("span", {}, k.replace(/_/g, " ")), h("b", {}, typeof v === "number" ? Math.round(v * 100) / 100 : v)))));
  const ul = h("ul", { class: "findings", "data-cm": "critic.findings" });
  r.findings.forEach((f, i) => ul.append(h("li", { class: "finding", "data-cm": `critic.finding.${i}` },
    h("span", { class: "sev " + f.severity, title: f.severity }), h("p", {}, f.message), h("p", { class: "fix" }, f.fix),
    h("div", { class: "acts" },
      f.time != null ? h("button", { class: "btn btn-quiet", type: "button", onclick: () => { seek(f.time); setFrame("preview"); } }, `Go to ${tc(f.time).slice(3)}`) : null,
      askBtn("Fix with director", `Fix this critic finding, then re-run the critic: [${f.code}] ${f.message} Suggested fix: ${f.fix}`)))));
  if (!r.findings.length) ul.append(h("li", {}, emptyState("Clean. Nothing to fix.")));
  box.append(ul);
}
function setCritic(r) {
  S.critic = r; const b = $("#scoreBtn"); b.hidden = false;
  $("#scoreNum").textContent = r.score; b.classList.toggle("pass", r.passed); b.classList.toggle("fail", !r.passed);
  if (S.frame === "critic") renderCritic();
}
$("#runCritic").onclick = (e) => busy(e.currentTarget, async () => { const r = await run("review_run_critic", { render: $("#criticRender").checked }); setCritic(r.data); });

function renderExports() {
  const ul = $("#exports"); ul.replaceChildren();
  for (const f of S.exports) {
    const path = String(f.path);
    const show = h("button", { class: "btn", type: "button", "data-cm": "export.reveal" }, "Show in folder");
    show.onclick = (e) => busy(e.currentTarget, () => run("export_reveal", { path }));
    ul.append(h("li", { class: "export-item" },
      h("div", {},
        h("b", {}, path.split(/[\\/]/).pop()), h("br"),
        h("span", {}, `${f.width}×${f.height} · ${secs(f.duration)} · rendered in ${secs(f.seconds_taken)}`), h("br"),
        h("span", { class: "export-path", title: "Saved on this computer" }, `Saved to ${path}`)),
      show));
  }
}
$("#exportForm").addEventListener("submit", (e) => {
  e.preventDefault(); const f = e.target;
  busy(e.submitter, async () => {
    const r = await run("export_render", { quality: f.quality.value, codec: f.codec.value, all_aspects: f.all_aspects.checked || undefined });
    S.exports = [...(r.data.files || []), ...S.exports]; renderExports();
  });
});

async function renderSettings() {
  try { const s = await api("/api/settings"); S.key = s.agent; } catch { return; }
  const k = S.key, sel = $("#providerSelect");
  const prov = (k.providers || []).find((p) => p.id === k.provider) || {};
  if (sel.options.length !== (k.providers || []).length) {
    sel.replaceChildren(...(k.providers || []).map((p) => h("option", { value: p.id }, p.name)));
  }
  if (document.activeElement !== sel) sel.value = k.provider;
  const where = k.source === "config" ? "this machine's settings" : k.source;
  $("#keyStatus").textContent = k.configured
    ? `Ready. ${k.provider_name} with ${k.model}${prov.needs_key ? `, key from ${where}` : ""}.`
    : `Add a ${prov.name || "provider"} key to let the built-in director edit. Agents connected over MCP work without one.`;
  $("#keyForm").hidden = !prov.needs_key && prov.id !== "custom";
  $("#keyForm").key.placeholder = prov.needs_key ? `${prov.name} API key${prov.has_key ? " (set)" : ""}` : "API key (optional)";
  $("#keyFine").textContent = `Stored only on this machine in ~/.cinemind/config.json, never shown again and sent only to ${prov.name || "the provider"}.${prov.key_url ? " Get a key at " + prov.key_url.replace(/^https?:\/\//, "") + "." : ""}`;
  $("#modelInput").placeholder = prov.default_model || "model id";
  if (document.activeElement !== $("#modelInput")) $("#modelInput").value = k.model || "";
  $("#baseField").hidden = !["ollama", "custom"].includes(k.provider);
  if (document.activeElement !== $("#baseInput")) $("#baseInput").value = k.base_url || "";
  renderComposerKey();
}
const saveSetting = async (body, msg) => { try { await api("/api/settings", body); if (msg) toast(msg); renderSettings(); } catch (err) { toast(err.message, true); } };
$("#providerSelect").addEventListener("change", (e) => saveSetting({ provider: e.target.value }, "Provider saved"));
$("#keyForm").addEventListener("submit", (e) => {
  e.preventDefault(); const v = e.target.key.value.trim(); if (!v) return;
  busy(e.submitter, async () => { await saveSetting({ provider: $("#providerSelect").value, api_key: v }, "Key saved on this machine"); e.target.key.value = ""; });
});
$("#keyClear").onclick = () => saveSetting({ provider: $("#providerSelect").value, api_key: "" }, "Stored key removed");
$("#modelInput").addEventListener("change", (e) => saveSetting({ provider: $("#providerSelect").value, model: e.target.value.trim() }, "Model saved"));
$("#baseInput").addEventListener("change", (e) => saveSetting({ provider: $("#providerSelect").value, base_url: e.target.value.trim() }, "Server address saved"));

// welcome
$("#demoBtn").onclick = (e) => busy(e.currentTarget, async () => { await api("/api/demo", {}); toast("Building the demo. Watch the director work."); });
$("#newForm").addEventListener("submit", (e) => { e.preventDefault(); const f = e.target; busy(e.submitter, () => run("project_create", { name: f.name.value.trim(), aspect: f.aspect.value })); });
$("#openForm").addEventListener("submit", (e) => { e.preventDefault(); const p = e.target.path.value.trim(); if (p) busy(e.submitter, () => run("project_open", { path: p })); });

// ---------------------------------------------------------------- director
const log = $("#log");
function logAppend(el) {
  const stick = log.scrollHeight - log.scrollTop - log.clientHeight < 80;
  log.append(el); while (log.children.length > 400) log.firstChild.remove();
  if (stick) log.scrollTop = log.scrollHeight;
}
const pending = new Map();
function addAct(name, input, actor) {
  const brief = input && typeof input === "object" ? Object.entries(input).filter(([, v]) => v != null && typeof v !== "object").map(([k, v]) => `${k}=${String(v).slice(0, 40)}`).slice(0, 3).join(" ") : "";
  const el = h("li", { class: `act ${actor}` }, h("span", { class: "dot" }), h("div", {}, h("code", {}, name), brief ? " " + brief : ""), h("p", {}, "…"));
  logAppend(el); return el;
}
function setBusy(b) {
  S.agentBusy = b;
  $("#agentStatus").textContent = b ? "working" : "idle";
  $("#agentStatus").classList.toggle("working", b);
  $("#sendBtn").hidden = b; $("#stopBtn").hidden = !b;
}
function renderComposerKey() {
  $("#nokey")?.remove();
  if (S.key && !S.key.configured) $("#composer").prepend(h("div", { class: "nokey", id: "nokey" }, "The built-in director needs an API key (Claude, OpenAI, OpenRouter, Gemini and more). ", h("button", { type: "button", onclick: () => setFrame("settings") }, "Add one in Settings"), ", or connect Claude Code with ", h("code", {}, "cinemind mcp"), "."));
}
async function sendToAgent(msg) {
  if (!msg.trim()) return;
  if (S.agentBusy) return toast("The director is working. Stop it first or wait.", true);
  if (matchMedia("(max-width: 640px)").matches) setFrame("agent");
  try { await api("/api/agent", { message: msg }); setBusy(true); }
  catch (e) { toast(e.message, true); if (/key/i.test(e.message)) setFrame("settings"); }
}
$("#composer").addEventListener("submit", (e) => { e.preventDefault(); const t = $("#prompt"); const m = t.value; t.value = ""; sendToAgent(m); });
$("#prompt").addEventListener("keydown", (e) => { if (e.key === "Enter" && !e.shiftKey && !e.isComposing) { e.preventDefault(); $("#composer").requestSubmit(); } });
$("#stopBtn").onclick = () => api("/api/agent/stop", {}).catch(() => {});
$("#agentReset").onclick = async () => { try { await api("/api/agent/reset", {}); log.replaceChildren(); } catch (e) { toast(e.message, true); } };

function onAgent(ev) {
  switch (ev.kind) {
    case "user": logAppend(h("li", { class: "msg user" }, ev.text)); setBusy(true); break;
    case "thinking": logAppend(h("li", { class: "msg think" }, ev.text.length > 320 ? ev.text.slice(0, 320) + "…" : ev.text)); break;
    case "text": logAppend(h("li", { class: "msg agent" }, ev.text)); break;
    case "tool": if (!ev.name.startsWith("ui_")) pending.set(ev.id, addAct(ev.name, ev.input, "agent")); break;
    case "tool_result": { const el = pending.get(ev.id); if (el) { el.classList.add(ev.ok ? "ok" : "fail"); el.querySelector("p").textContent = ev.summary; pending.delete(ev.id); } break; }
    case "error": logAppend(h("li", { class: "msg err" }, ev.text)); setBusy(false); break;
    case "done": setBusy(false); hideNib(1800); break;
  }
}
function onActivity(ev) {
  // Agent tool calls are logged from agent events; show the rest (you, MCP agents, the demo).
  if (ev.actor === "agent") { markTouched(ev); return; }
  if (ev.tool.startsWith("ui_") || ["review_render_frame", "review_render_preview", "project_inspect", "assets_list"].includes(ev.tool) && ev.actor === "user") return;
  const el = addAct(ev.tool, ev.args, ev.actor === "user" ? "user" : "mcp");
  el.classList.add(ev.ok ? "ok" : "fail"); el.querySelector("p").textContent = ev.summary;
  if (ev.actor !== "user") markTouched(ev);
}
function markTouched(ev) {
  if (!ev.ok) return;
  const a = ev.args || {}; const ids = [a.clip_id, ...(Array.isArray(a.clip_ids) ? a.clip_ids : [])].filter((x) => x && x !== "all");
  ids.forEach((i) => S.touched.add(i));
}

// ---------------------------------------------------------------- events
let es, lastHash = "";
function connect() {
  es = new EventSource("/api/events?client=editor");
  es.onmessage = (m) => {
    let ev; try { ev = JSON.parse(m.data); } catch { return; }
    switch (ev.type) {
      case "hello": S.key = ev.agent; renderComposerKey(); refresh(); break;
      case "project_changed":
        flight.events++;
        S.hash = ev.info?.hash || String(Date.now());
        if (S.hash !== lastHash) { lastHash = S.hash; scheduleRefresh(); }
        break;
      case "activity": onActivity(ev); if (/^project_(create|open)/.test(ev.tool) && ev.ok) { S.sel.clear(); S.t = 0; scheduleRefresh(); if (S.frame === "settings" || !S.open) setFrame("preview"); } break;
      case "agent": onAgent(ev); break;
      case "critic": setCritic(ev.report); break;
      case "export_done": S.exports = [...(ev.files || []), ...S.exports]; if (S.frame === "export") renderExports(); break;
      case "demo": if (ev.state === "started") { logAppend(h("li", { class: "msg agent" }, "Building the demo: generating footage and music, then editing, reviewing and exporting.")); } else toast(ev.state === "done" ? "Demo finished. Press play." : "Demo failed: " + ev.error, ev.state !== "done"); break;
      case "agent_say": say(ev.text); break;
      case "ui_command": execUi(ev); break;
    }
  };
  es.onerror = () => { es.close(); setTimeout(connect, 1500); };
}
const scheduleRefresh = refresh;

// ---------------------------------------------------------------- keyboard
addEventListener("keydown", (e) => {
  const typing = e.target.closest?.("input, textarea, select, [contenteditable]");
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key.toLowerCase() === "z" && !typing) { e.preventDefault(); (e.shiftKey ? $("#redoBtn") : $("#undoBtn")).click(); return; }
  if (mod && e.key.toLowerCase() === "y" && !typing) { e.preventDefault(); $("#redoBtn").click(); return; }
  if (mod && e.key === "Enter") { e.preventDefault(); $("#prompt").focus(); return; }
  if (typing) return;
  const step = 1 / S.fps;
  switch (e.key) {
    case " ": e.preventDefault(); togglePlay(); break;
    case "s": case "S": splitAtPlayhead(); break;
    case "Delete": case "Backspace": deleteSelection(); break;
    case "ArrowLeft": e.preventDefault(); seek(S.t - (e.shiftKey ? 1 : step)); break;
    case "ArrowRight": e.preventDefault(); seek(S.t + (e.shiftKey ? 1 : step)); break;
    case "Home": seek(0); break;
    case "End": seek(dur()); break;
    case "Escape": select(null); $("#moreSheet").hidden = true; break;
  }
});

// nav
for (const b of $$("[data-frame]")) if (b.closest(".rail, .tabbar, .sheet")) b.addEventListener("click", () => setFrame(b.dataset.frame));

// ================================================================= the director's marker
// The agent operates this screen through ui_* tools. A command acts and
// answers at once; the marker nib is a trail that plays behind it: it travels
// to each place the agent touched and leaves a storyboard mark there (a circle
// for a click, an arrow for a drag). When commands arrive faster than it can
// draw, it hurries, then skips ahead, so the agent never waits for the picture.
const nib = $("#nib"), marks = $("#marks");
const trail = [];
let nibPos = { x: innerWidth - 120, y: innerHeight - 120 }, nibHide, nibBusy = false, nibFrame = 0;
function showNib() { clearTimeout(nibHide); nib.classList.add("on"); }
function hideNib(ms = 2500) { clearTimeout(nibHide); nibHide = setTimeout(() => { nib.classList.remove("on"); $("#nibSay").classList.remove("on"); }, ms); }
function placeNib(x, y) { nibPos = { x, y }; nib.style.transform = `translate(${x}px, ${y}px)`; }
/** Queue one place the agent worked. `mark` draws when the nib gets there. */
function trace(x, y, mark, ms) {
  trail.push({ x, y, mark, ms });
  // Hidden tab or a burst: keep only the newest few, the older marks are stale.
  if (document.hidden) { const last = trail.at(-1); trail.length = 0; placeNib(last.x, last.y); return; }
  while (trail.length > 4) { const old = trail.shift(); placeNib(old.x, old.y); old.mark?.(); }
  if (!nibBusy) walk();
}
function walk() {
  const stop = trail.shift();
  if (!stop) { nibBusy = false; hideNib(S.agentBusy ? 6000 : 2500); return; }
  nibBusy = true; showNib();
  const { x, y } = stop, from = { ...nibPos };
  const d = reduced ? 0 : (stop.ms ?? clamp(Math.hypot(x - from.x, y - from.y) * 0.7, 120, 420)) / (1 + trail.length);
  const arrive = () => { placeNib(x, y); press(); stop.mark?.(); walk(); };
  if (d < 20) return arrive();
  // a slight arc, like a hand
  const cx = (from.x + x) / 2 + (y - from.y) * 0.12, cy = (from.y + y) / 2 - (x - from.x) * 0.12;
  const t0 = performance.now();
  const f = (now) => {
    const k = clamp((now - t0) / (trail.length ? d / 2 : d), 0, 1), e = 1 - Math.pow(1 - k, 3), u = 1 - e;
    placeNib(u * u * from.x + 2 * u * e * cx + e * e * x, u * u * from.y + 2 * u * e * cy + e * e * y);
    if (k < 1) nibFrame = requestAnimationFrame(f); else arrive();
  };
  nibFrame = requestAnimationFrame(f);
}
// A tab hidden mid-stroke gets no animation frames: drop the trail, don't hang it.
document.addEventListener("visibilitychange", () => { if (document.hidden) { cancelAnimationFrame(nibFrame); trail.length = 0; nibBusy = false; } });
function press() { nib.classList.add("press"); setTimeout(() => nib.classList.remove("press"), 160); }
function svgEl(tag, attrs) { const e = document.createElementNS("http://www.w3.org/2000/svg", tag); for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v); return e; }
function fadeMark(el, after = 1100) {
  while (marks.children.length > 6) marks.firstChild.remove();
  marks.append(el); setTimeout(() => el.classList.add("fade"), after); setTimeout(() => el.remove(), after + 1000);
}
function drawCircle(r) {
  // hand-drawn loop: slightly oversized, overshooting its start
  const cx = r.left + r.width / 2, cy = r.top + r.height / 2, rx = r.width / 2 + 9, ry = r.height / 2 + 7;
  let d = ""; for (let i = 0; i <= 34; i++) { const a = -0.6 + (i / 32) * Math.PI * 2.08; const j = 1 + Math.sin(i * 1.7) * 0.025; d += `${i ? "L" : "M"}${(cx + Math.cos(a) * rx * j).toFixed(1)} ${(cy + Math.sin(a) * ry * j).toFixed(1)}`; }
  const p = svgEl("path", { d }); stroke(p); fadeMark(p);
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
let sayTimer;
function say(text, ms = 3800) {
  const b = $("#nibSay"); showNib(); b.textContent = text; b.classList.add("on"); b.title = text;
  clearTimeout(sayTimer); sayTimer = setTimeout(() => b.classList.remove("on"), ms);
  if (!nibBusy) hideNib(ms + 400);
}

function visible(el) { const r = el.getBoundingClientRect(); if (!(r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < innerWidth)) return false; const s = getComputedStyle(el); return s.visibility !== "hidden" && s.display !== "none"; }
function labelOf(el) { return (el.getAttribute("aria-label") || el.getAttribute("title") || el.getAttribute("placeholder") || el.innerText || el.value || "").trim().replace(/\s+/g, " ").slice(0, 80); }
const nameOf = (el) => el.dataset.cm || labelOf(el);
function findTarget(t) {
  if (!t) return null;
  const q = String(t);
  let el = document.querySelector(`[data-cm="${CSS.escape(q)}"]`);
  if (el && visible(el)) return el;
  if (el) { revealFor(el); if (visible(el)) return el; }
  const want = q.toLowerCase();
  const cands = $$("button, a, input, select, textarea, [role=button], [data-cm]").filter(visible);
  return cands.find((c) => labelOf(c).toLowerCase() === want) || cands.find((c) => (c.dataset.cm || "").toLowerCase().endsWith(want)) || cands.find((c) => labelOf(c).toLowerCase().includes(want)) || el;
}
function mustFind(t) { const el = findTarget(t); if (!el) throw new Error(`no control '${t}' on screen. Call ui_snapshot for ids.`); return el; }
function revealFor(el) {
  const panel = el.closest("[data-panel]"); if (panel && panel.dataset.panel !== "welcome" && S.frame !== panel.dataset.panel) setFrame(panel.dataset.panel);
  if (el.closest(".director") && matchMedia("(max-width: 640px)").matches) setFrame("agent");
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
    frame: S.frame, project: S.sum?.name || null, playhead: +S.t.toFixed(3), duration: +dur().toFixed(3), playing: S.playing,
    selection: sel, undo: S.undo || null, redo: S.redo || null, agent_busy: S.agentBusy,
    tracks: (S.sum?.tracks || []).map((t) => ({ id: t.id, name: t.name, kind: t.kind, clips: t.clips.length, ...(t.muted && { muted: true }), ...(t.locked && { locked: true }), ...(t.hidden && { hidden: true }) })),
  };
}
/** Optional narrowing: `within` a control id, `match` text in id or label,
    `ids` exact ids, `limit`, `boxes: false` to leave out coordinates. */
function snapshot({ within, match, ids, limit = 220, boxes = true } = {}) {
  const root = within ? mustFind(within) : document;
  const want = match && String(match).toLowerCase(), set = Array.isArray(ids) && new Set(ids);
  const all = $$("[data-cm]", root).filter((el) => (!set || set.has(el.dataset.cm)) && (!want || (el.dataset.cm + " " + labelOf(el)).toLowerCase().includes(want)) && visible(el));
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
const circled = (el) => { const c = center(el); trace(c.x, c.y, () => drawCircle(c.r)); return c; };

const UI = {
  navigate({ frame }) {
    const tab = $$(`[data-frame="${CSS.escape(String(frame))}"]`).find((b) => b.tagName === "BUTTON" && visible(b));
    if (tab) circled(tab);
    setFrame(frame);
    const panel = $(`[data-panel="${CSS.escape(S.frame)}"]`);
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
    const el = target ? mustFind(target) : $("#work");
    const box = el.closest(".work, .log, .tl-scroll, .panel") || el;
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
    const sc = $("#tlScroll");
    if (visible(sc)) { const r = sc.getBoundingClientRect(); let x = S.t * S.pps - sc.scrollLeft; if (x < 0 || x > r.width) { sc.scrollLeft = S.t * S.pps - r.width / 2; x = S.t * S.pps - sc.scrollLeft; } trace(r.left + x, r.top + 14); }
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

// ---------------------------------------------------------------- boot
addEventListener("resize", () => { clearTimeout(window.__rz); window.__rz = setTimeout(renderTimeline, 120); });
const startFrame = location.hash.slice(1);
S.frame = ["brief", "storyboard", "preview", "timeline", "motion", "captions", "audio", "assets", "critic", "export", "agent", "settings"].includes(startFrame) ? startFrame : "preview";
placeNib(nibPos.x, nibPos.y);
setFrame(S.frame);
connect();
refresh();
api("/api/settings").then((s) => { S.key = s.agent; renderComposerKey(); }).catch(() => {});
