/* RustCut landing page. No dependencies, no network requests.
   The hero demo is a scripted miniature: it matches a request to one of a few
   known edits and plays them on a small but real timeline model, with real footage. It is not an AI. */
(() => {
'use strict';
const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
const root = document.documentElement;
root.classList.add('js');
const calm = matchMedia('(prefers-reduced-motion: reduce)');
const OUT = 'cubic-bezier(.16,1,.3,1)', LAND = 'cubic-bezier(.2,1.12,.32,1)';
const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };
const sleep = ms => new Promise(r => setTimeout(r, ms));

/* ---------- which computer, and the one release URL ---------- */
{
  const p = (navigator.userAgentData && navigator.userAgentData.platform || navigator.platform || '') + ' ' + navigator.userAgent;
  const os = /android|iphone|ipad|cros/i.test(p) ? 'phone' : /win/i.test(p) ? 'windows' : /mac/i.test(p) ? 'mac' : /linux/i.test(p) ? 'linux' : 'windows';
  const pick = { mac: '#os-mac', linux: '#os-lin' }[os]; if (pick) $(pick).checked = true;
  if (os === 'mac' || os === 'linux') root.dataset.os = 'other';
  if (root.dataset.release === 'windows' && os === 'windows') $$('[data-get]').forEach(a => { a.href = $('#release-link').href; });
}

/* ---------- light and dark ---------- */
{
  const b = $('#theme'), meta = $('meta[name=theme-color]');
  const show = () => { const light = root.dataset.theme === 'light'; b.setAttribute('aria-label', light ? 'Use the dark theme' : 'Use the light theme'); meta.content = light ? '#f4f4f1' : '#121316'; };
  b.addEventListener('click', () => {
    if (root.dataset.theme === 'light') delete root.dataset.theme; else root.dataset.theme = 'light';
    try { localStorage.setItem('theme', root.dataset.theme || 'dark'); } catch {}
    show();
  });
  show();
}

/* ---------- the recording: a cover with one button, then the browser's own controls ---------- */
{
  const film = $('#film'), v = $('video', film), go = $('button', film);
  const cover = on => { film.classList.toggle('waiting', on); go.hidden = !on; v.controls = !on; };
  const start = () => { cover(false); v.focus({ preventScroll: true }); v.play().catch(() => {}); };
  cover(true); go.addEventListener('click', start);
  v.addEventListener('click', e => { if (film.classList.contains('waiting')) { e.preventDefault(); start(); } });
  v.addEventListener('ended', () => { if (document.fullscreenElement !== v) { v.load(); cover(true); } });
  new IntersectionObserver(es => { if (!es[es.length - 1].isIntersecting && !document.pictureInPictureElement) v.pause(); }).observe(film);
}

/* ---------- menu, header, copy ---------- */
{
  const menu = $('#menu'), shut = () => { menu.open = false; };
  menu.addEventListener('click', e => { if (e.target.closest('a')) shut(); });
  document.addEventListener('pointerdown', e => { if (menu.open && !menu.contains(e.target)) shut(); });
  document.addEventListener('keydown', e => { if (e.key === 'Escape' && menu.open) { shut(); $('summary', menu).focus(); } });
  menu.addEventListener('focusout', e => { if (menu.open && e.relatedTarget && !menu.contains(e.relatedTarget)) shut(); });
  matchMedia('(min-width: 62.01rem)').addEventListener('change', shut);
  const links = $$('.nav a[href^="#"]');
  const seen = new IntersectionObserver(es => es.forEach(e => { const a = links.find(l => l.hash === '#' + e.target.id); if (e.isIntersecting) { links.forEach(l => l.removeAttribute('aria-current')); if (a) a.setAttribute('aria-current', 'true'); } }), { rootMargin: '-45% 0px -50%' });
  $$('main > section[id]').forEach(s => seen.observe(s)); seen.observe($('.hero'));
}
$$('.copy').forEach(b => {
  const label = $('span', b), rest = label.textContent; label.setAttribute('role', 'status'); let timer = 0;
  const name = 'Copy: ' + (b.dataset.name || b.dataset.copy); b.setAttribute('aria-label', name);
  b.addEventListener('click', async () => {
    let word = 'Copied';
    try { await navigator.clipboard.writeText(b.dataset.copy); b.classList.add('done'); }
    catch { const r = document.createRange(); r.selectNodeContents($('code', b.parentElement)); const s = getSelection(); s.removeAllRanges(); s.addRange(r); word = 'Selected'; }
    label.textContent = word; b.setAttribute('aria-label', word); clearTimeout(timer);
    timer = setTimeout(() => { label.textContent = rest; b.classList.remove('done'); b.setAttribute('aria-label', name); }, 1900);
  });
});

/* ---------- the page timeline: sections are clips; click one, or drag to scrub the page ---------- */
{
  const parts = $$('main > section[data-name]'), wide = matchMedia('(min-width: 80rem)');
  const rail = el('nav', 'rail'), ph = el('i', 'rail-ph'); rail.setAttribute('aria-label', 'On this page');
  const clips = parts.map(s => { const a = el('a', '', s.dataset.name); a.href = '#' + s.id; a.draggable = false; rail.append(a); return a; });
  rail.append(ph); $('#main').after(rail);
  let tops = [], ends = [], boxes = [], now = -1, due = 0;
  const lead = () => $('.top').offsetHeight;
  const last = () => document.documentElement.scrollHeight - innerHeight;
  function measure() {
    if (!wide.matches) return;
    parts.forEach((s, i) => { clips[i].style.flexGrow = Math.round(s.offsetHeight / 10); });
    tops = parts.map(s => s.getBoundingClientRect().top + scrollY - lead()); tops[0] = 0;
    ends = tops.map((_, i) => i + 1 < tops.length ? tops[i + 1] : Math.max(tops[i] + 1, last()));
    boxes = clips.map(a => [a.offsetTop, a.offsetHeight]); follow();
  }
  function follow() {
    due = 0; if (!wide.matches || !boxes.length) return;
    const y = Math.max(0, Math.min(scrollY, ends[ends.length - 1])); let i = parts.length - 1; while (i > 0 && y < tops[i] - 1) i--;
    const [top, h] = boxes[i]; ph.style.transform = `translateY(${top + h * Math.max(0, Math.min(1, (y - tops[i]) / (ends[i] - tops[i])))}px)`;
    if (i !== now) { now = i; clips.forEach((a, k) => k === i ? a.setAttribute('aria-current', 'true') : a.removeAttribute('aria-current')); }
  }
  const go = clientY => {
    const y = clientY - rail.getBoundingClientRect().top; let i = boxes.length - 1; while (i > 0 && y < boxes[i][0]) i--;
    const f = Math.max(0, Math.min(1, (y - boxes[i][0]) / boxes[i][1])); scrollTo({ top: tops[i] + f * (ends[i] - tops[i]), behavior: 'instant' });
  };
  let from = null, moved = false;
  rail.addEventListener('pointerdown', e => { if (e.button) return; from = e.clientY; moved = false; });
  rail.addEventListener('pointermove', e => {
    if (from === null) return; if (!moved && Math.abs(e.clientY - from) < 5) return;
    if (!moved) { moved = true; rail.setPointerCapture(e.pointerId); rail.classList.add('scrub'); } go(e.clientY);
  });
  const drop = () => { from = null; rail.classList.remove('scrub'); };
  rail.addEventListener('pointerup', drop); rail.addEventListener('pointercancel', drop); addEventListener('pointerup', drop);
  rail.addEventListener('click', e => { if (moved) { e.preventDefault(); moved = false; } }, true);
  addEventListener('scroll', () => { if (!due) due = requestAnimationFrame(follow); }, { passive: true });
  new ResizeObserver(measure).observe($('#main')); addEventListener('resize', measure); wide.addEventListener('change', measure);
}

/* ---------- pictures at full size; without this the links simply open the file ---------- */
{
  const box = $('#viewer'), img = $('img', box);
  $$('.full').forEach(a => a.addEventListener('click', e => {
    if (!box.showModal || e.ctrlKey || e.metaKey || e.shiftKey) return; e.preventDefault();
    const pic = $('img', a.closest('figure')); img.src = a.href; img.alt = pic ? pic.alt : 'The RustCut editor: media, player, Director chat and timeline.'; box.showModal();
  }));
  box.addEventListener('click', e => { if (e.target === box) box.close(); });
}

/* ---------- critic ---------- */
$('#fix').addEventListener('click', e => {
  const b = e.currentTarget, on = $('#exam').classList.toggle('fixed');
  b.classList.toggle('undoing', on); $('.b-a', b).textContent = on ? 'Undo the fixes' : 'Apply the fixes';
});

/* ---------- history slider: follows the scroll until someone takes it ---------- */
{
  const s0 = [[0, 11.5], [11.5, 11.5], [23, 8.5], [31.5, 8.5], [40, 13], [53, 13], [66, 9], [75, 9]];
  const s1 = s0.map((_, i) => [i * 10, 10]);
  const order = [2, 3, 4, 5, 0, 1, 6, 7], s2 = s1.map((_, i) => s1[order[i]]);
  const s4 = s2.map(([l, w], i) => i === 7 ? [l, w + 20] : [l, w]);
  const steps = [s0, s1, s2, s2, s4, s4];
  const bar = $('#hist-bar'), range = $('#hist-range'), items = $$('#hist-list > li');
  const segs = s0.map((_, i) => { const d = el('i', 'seg-c c' + (i >> 1) + (i % 2 ? ' late' : '')); bar.append(d); return d; });
  const caps = [0, 1, 2].map(i => { const d = el('i', 'hcap h' + i, ['And then this one came in.', 'Cold water. Nobody cared.', 'Best day of the year.'][i]); bar.append(d); return d; });
  const music = el('canvas', 'hmusic'); bar.append(music);
  const hum = () => { const w = music.width = bar.clientWidth, h = music.height = Math.max(20, music.clientHeight), x = music.getContext('2d'); x.fillStyle = '#5f86d6'; for (let X = 0; X < w; X += 3) { const v = 0.2 + 0.7 * Math.exp(-((X / w * 24) % 1) * 4); x.fillRect(X, h - v * h, 2, v * h); } };
  const btns = items.map((li, i) => { const b = el('button'); b.type = 'button'; b.append(...li.childNodes); li.append(b); b.addEventListener('click', () => { held = true; range.value = i; show(); }); return b; });
  let held = false;
  function show() {
    const n = +range.value, W = bar.clientWidth / 100;
    segs.forEach((d, i) => { const [l, w] = steps[n][i]; d.style.transform = `translateX(${l * W}px)`; d.style.clipPath = `inset(0 ${100 - (w - (n === 0 && i % 2 === 0 ? 0 : 0.35)) / 0.33}% 0 0)`; });
    caps.forEach(c => c.classList.toggle('on', n >= 3)); music.classList.toggle('low', n >= 5);
    items.forEach((li, i) => { li.classList.toggle('off', i > n); li.classList.toggle('now', i === n); btns[i].setAttribute('aria-pressed', i === n); });
    range.setAttribute('aria-valuetext', `Step ${n + 1} of 6: ${items[n].textContent}`);
  }
  range.addEventListener('input', () => { held = true; show(); });
  new ResizeObserver(() => { hum(); show(); }).observe(bar); show();
  let near = false;
  const follow = () => {
    if (!near || held || calm.matches) return;
    const r = bar.getBoundingClientRect(), v = Math.max(0, Math.min(5, Math.round(6.2 * (innerHeight * 0.92 - r.top) / (innerHeight * 0.55)) - 1));
    if (v !== +range.value) { range.value = v; show(); }
  };
  new IntersectionObserver(es => { near = es[es.length - 1].isIntersecting; follow(); }).observe($('#undo'));
  addEventListener('scroll', follow, { passive: true });
}

/* ================= the demo editor ================= */
const D = 15, BEAT = 0.625, SHAPES = { '16:9': 16 / 9, '1:1': 1, '9:16': 9 / 16 }, FULL = 16 / 9, TALL = 9 / 16;

/* ---------- footage: five real clips, 5 s each. A strip holds six stills of the same clip ---------- */
const LONG = 5, SW = 480, SH = 270, STILLS = 6;
const R = (c, f, x, y, w, h) => { c.fillStyle = f; c.fillRect(x, y, w, h); };
const seeded = n => { const v = Math.sin(n * 127.1) * 43758.5453; return v - Math.floor(v); };
const SCENES = [
  { name: 'Sunrise', file: 'media/clip-sunrise.73fbeb63.mp4', strip: 'media/strip-sunrise.0b7b90e8.webp', focus: [0.33, 0.33] },
  { name: 'Coast road', file: 'media/clip-road.b1ffd6fb.mp4', strip: 'media/strip-road.6312ce68.webp', focus: [0.76, 0.76] },
  { name: 'Walk out', file: 'media/clip-walk.704e9d77.mp4', strip: 'media/strip-walk.d180746d.webp', focus: [0.4, 0.52] },
  { name: 'The wave', file: 'media/clip-wave.ab9cca78.mp4', strip: 'media/strip-wave.13ae3b13.webp', focus: [0.34, 0.55] },
  { name: 'Fire', file: 'media/clip-fire.feb2defa.mp4', strip: 'media/strip-fire.c1d3f30c.webp', focus: [0.58, 0.58] },
];
SCENES.forEach(s => { s.img = new Image(); s.img.decoding = 'async'; s.img.onload = () => { s.ready = true; if (hold.src === s.i || hold.src < 0) hold.src = -1; for (const n of nodes.values()) n.w = 0; if (sized) layout(); }; });
SCENES.forEach((s, i) => { s.i = i; });
const stillAt = time => Math.max(0, Math.min(STILLS - 1, Math.round(time * STILLS / LONG)));
/* A warm grade made the way a colourist would: white balance, a little lift, then contrast and
   exposure from the picture itself. Skies stay blue and skin stays skin. */
function grade(c, x, y, w, h, k, again) {
  if (k < 0.01) return; c.save();
  c.globalCompositeOperation = 'multiply'; c.globalAlpha = k; R(c, '#fff0d2', x, y, w, h);
  c.globalCompositeOperation = 'soft-light'; c.globalAlpha = 0.42 * k; again();
  c.globalCompositeOperation = 'screen'; c.globalAlpha = k; R(c, '#1c0d02', x, y, w, h);
  c.globalCompositeOperation = 'color-dodge'; c.globalAlpha = k; R(c, '#1d1712', x, y, w, h);
  c.restore();
}
/* The frame on show. It keeps the last good picture while a clip seeks, so the player is never black. */
const hold = document.createElement('canvas'); hold.width = 960; hold.height = 540; hold.src = -1;
const hg = hold.getContext('2d', { alpha: false });
function paint(c, i, time, w, h, k, zoom, warm) {
  const s = Math.max(w / 960, h / 540) * zoom, f = SCENES[i].focus, p = (f[0] + (f[1] - f[0]) * time / LONG), fx = 960 * (0.5 + (p - 0.5) * Math.max(k, zoom > 1 ? 0.8 : 0));
  const x = Math.min(0, Math.max(w - 960 * s, w / 2 - fx * s)), y = (h - 540 * s) * 0.45, put = () => c.drawImage(hold, x, y, 960 * s, 540 * s);
  c.save(); c.beginPath(); c.rect(0, 0, w, h); c.clip(); put(); grade(c, 0, 0, w, h, warm, put); c.restore();
}

/* ---------- decks: real video behind the stills ----------
   One element per clip, and a second only if two pieces of the same clip meet out of order.
   The next piece is parked on its first frame before the cut, so the cut itself is one frame. */
const saver = navigator.connection && navigator.connection.saveData;
let live = false;                         // true once video may load
const decks = [], den = el('div', 'decks'); den.setAttribute('aria-hidden', 'true');
function deckFor(src, not) {
  let d = decks.find(x => x.src === src && x !== not); if (d) return d;
  const v = document.createElement('video'); d = { src, v, want: -1, bad: false };
  v.muted = true; v.defaultMuted = true; v.playsInline = true; v.preload = 'auto'; v.disablePictureInPicture = true; v.tabIndex = -1;
  v.addEventListener('error', () => { d.bad = true; redraw(); });
  v.addEventListener('loadedmetadata', () => { if (d.want >= 0) { const w = d.want; d.want = -1; cue(d, w); } });
  v.addEventListener('loadeddata', () => fresh(d));
  v.addEventListener('seeked', () => { if (d.want >= 0) { const w = d.want; d.want = -1; cue(d, w); } fresh(d); });
  if (v.requestVideoFrameCallback) { const on = () => { fresh(d); v.requestVideoFrameCallback(on); }; v.requestVideoFrameCallback(on); }
  v.src = SCENES[src].file; den.append(v); decks.push(d); return d;
}
const HALF = 0.018;                       // aim inside a frame, not at its edge
function cue(d, time) {
  if (d.bad) return; time = Math.min(LONG - 0.06, time + HALF);
  if (d.v.readyState < 1 || d.v.seeking) { d.want = time - HALF; return; }
  if (Math.abs(d.v.currentTime - time) > 0.02) d.v.currentTime = time;
}
const usable = d => d && !d.bad && d.v.readyState >= 2 && !d.v.seeking;
let cur = null, curId = 0, stall = 0;
function fresh(d) { if (d === cur) { newFrame = true; dirty = true; kick(); } }
let newFrame = false;
const joined = (a, b) => a && b && a.src === b.src && Math.abs(a.from + a.dur - b.from) < 0.05;
/* point the decks at time t */
function sync(hard) {
  const [c, local, i] = at(t); if (!c) return; const want = c.from + local;
  if (!live) { cur = null; return; }
  if (curId !== c.id || !cur || cur.src !== c.src) {
    const old = cur, flow = !hard && playing && cur && cur.src === c.src && Math.abs(cur.v.currentTime - want) < 0.12;
    if (!flow) { cur = playing && next && next.src === c.src ? next : deckFor(c.src, null); cue(cur, want); if (old && old !== cur) old.v.pause(); newFrame = true; }
    curId = c.id; stall = 0; dirty = true; if (playing) park(i);   // repaint on the cut itself, from the video or its still
  } else if (hard) cue(cur, want);
  if (playing) { if (cur.v.paused && !cur.v.ended && !cur.bad) { const p = cur.v.play(); if (p) p.catch(() => {}); } } else if (!cur.v.paused) cur.v.pause();
}
let next = null;
function park(i) {
  const c = S.clips[i], n = S.clips[i + 1] || S.clips[0]; next = null; if (joined(c, n)) return;
  next = deckFor(n.src, n.src === c.src ? cur : null); if (next !== cur) { next.v.pause(); cue(next, n.from); }
}
/* bring the frame on show up to date: video if it is ready, else the nearest still */
function refresh() {
  const [c, local] = at(Math.min(t, total() - 0.001)), time = c.from + local;
  if (live && usable(cur) && cur.src === c.src) { hg.drawImage(cur.v, 0, 0, 960, 540); hold.src = c.src; hold.still = -1; newFrame = false; return; }
  const k = stillAt(time), s = SCENES[c.src], moving = live && cur && !cur.bad && hold.src === c.src;
  if (moving || !s.ready || (hold.src === c.src && hold.still === k)) return;
  hg.drawImage(s.img, k * SW, 0, SW, SH, 0, 0, 960, 540); hold.src = c.src; hold.still = k;
}

const LINES = [
  [0.4, 2.2, 'Up before the sun.'], [2.6, 4.5, 'An hour down the coast.'], [5.1, 7.4, 'Cold water. Nobody cared.'],
  [8.5, 11.0, 'And then this one came in.'], [12.6, 14.6, 'Best day of the year.'],
].map(([a, b, s]) => ({ a, b, words: s.split(' ') }));
const WORDS = LINES.reduce((n, l) => n + l.words.length, 0);

/* ---------- state: an edit never changes a state, it makes a new one ---------- */
let uid = 1;
const clip = (src, dur) => ({ id: uid++, src, dur, from: 0, punch: 1, ai: false });
let S = { clips: [clip(0, 2.4), clip(1, 2.2), clip(2, 3.4), clip(3, 4.2), clip(4, 2.8)], caps: 0, shape: '16:9', warm: false, beats: false };
const past = [], future = [];           // { label, state, trail }: trail is every step in between, for playing an undo backwards
let sel = 0, t = 0, playing = false, visible = false, touched = false, run = 0, busy = false, trail = null, rewind = null;
const total = () => S.clips.reduce((n, c) => n + c.dur, 0);
const startOf = i => S.clips.slice(0, i).reduce((n, c) => n + c.dur, 0);
const at = time => { let a = 0; for (let i = 0; i < S.clips.length; i++) { const c = S.clips[i]; if (time < a + c.dur || i === S.clips.length - 1) return [c, Math.max(0, time - a), i]; a += c.dur; } };
const say = m => { $('#say').textContent = ''; setTimeout(() => { $('#say').textContent = m; }, 30); };
const put = (next, how) => { if (trail) trail.push(S); S = next; layout(how); };
function commit(label, next, how) { settle(); past.push({ label, state: S, trail: [] }); future.length = 0; S = next; layout(how); buttons(); }
/* finish a half-played undo at once, so a new action always starts from the truth */
function settle() { if (!rewind) return; clearTimeout(rewind.timer); S = rewind.to; rewind = null; layout(); }

/* ---------- player ---------- */
const demo = $('#demo'), screen = $('#screen'), g = screen.getContext('2d', { alpha: false });
let vw = 0, vh = 0, dpr = 1, ratio = FULL, warm = 0, dirty = true, drawn = false;
function draw() {
  const pad = vw < 420 ? 0 : 10, k = Math.log(ratio / FULL) / Math.log(TALL / FULL);
  let h = vh - pad * 2, w = h * ratio; if (w > vw - pad * 2) { w = vw - pad * 2; h = w / ratio; }
  g.setTransform(dpr, 0, 0, dpr, 0, 0); R(g, '#0a0b0c', 0, 0, vw, vh);
  const [c, local] = at(Math.min(t, total() - 0.001)); refresh();
  if (hold.src < 0) return;
  if (!drawn) { drawn = true; demo.classList.add('drawn'); }
  g.save(); g.translate((vw - w) / 2, (vh - h) / 2);
  paint(g, hold.src, c.from + local, w, h, Math.min(1, k * 1.5), c.punch, warm);
  LINES.slice(0, S.caps).forEach(L => { if (t >= L.a && t < L.b) caption(L, w, h, k); });
  g.restore();
}
function caption(L, w, h, k) {
  const size = Math.max(13, Math.min(h * 0.095, w * 0.125) * (1 - 0.12 * k));
  g.font = `800 ${size}px "Segoe UI", system-ui, -apple-system, Roboto, sans-serif`; g.lineJoin = 'round'; g.lineWidth = size * 0.24; g.strokeStyle = 'rgba(6,8,12,.88)';
  const now = Math.floor((t - L.a) / (L.b - L.a - 0.2) * L.words.length), sp = g.measureText(' ').width, rows = [[]]; let cur = 0;
  L.words.forEach((s, i) => { const m = g.measureText(s).width; if (cur + m > w * 0.86 && rows[rows.length - 1].length) { rows.push([]); cur = 0; } rows[rows.length - 1].push([s, m, i]); cur += m + sp; });
  let y = h * (0.9 - 0.15 * k) - (rows.length - 1) * size * 1.18;
  rows.forEach(r => { let x = (w - r.reduce((n, [, m]) => n + m + sp, -sp)) / 2; r.forEach(([s, m, i]) => { g.strokeText(s, x, y); g.fillStyle = i === now ? '#ffd84d' : '#fff'; g.fillText(s, x, y); x += m + sp; }); y += size * 1.18; });
}

/* ---------- clock: runs only while something moves and the demo is on screen ---------- */
let raf = 0, last = 0, painted = 0;
function tick(n) {
  raf = 0; const dt = Math.min(0.1, Math.max(0, n - last) / 1000); last = n;
  if (playing) {
    if (!live || !cur || cur.bad) t += dt;
    else if (usable(cur) || cur.v.ended) {
      stall = 0; t += dt; const [c, , i] = at(t);
      // the picture leads: ease the playhead onto the video's own clock
      if (c.id === curId && !cur.v.paused) { const e = startOf(i) + cur.v.currentTime - HALF - c.from - t; if (Math.abs(e) > 0.3) t += e; else t += e * 0.12; }
    } else if ((stall += dt) > 1.5) t += dt;      // a stuck video never stops the show
    if (t >= total()) t = 0; if (t < 0) t = 0; sync(); heads();
  }
  const goal = SHAPES[S.shape], gw = S.warm ? 0.75 : 0, ease = calm.matches ? 1 : 1 - Math.exp(-dt * 8);
  const morph = ratio !== goal || warm !== gw;
  if (morph) {
    ratio = Math.exp(Math.log(ratio) + (Math.log(goal) - Math.log(ratio)) * ease); if (Math.abs(ratio - goal) < 0.002) ratio = goal;
    warm += (gw - warm) * ease; if (Math.abs(warm - gw) < 0.004) warm = gw;
  }
  // the picture is redrawn only when the video has a new frame; the playhead and any morph run at the screen's rate
  if (dirty || morph || (playing && (!live || !cur || !cur.v.requestVideoFrameCallback) && n - painted > 30)) { dirty = false; painted = n; draw(); }
  if (visible && (playing || morph)) kick();
}
function kick() { if (!raf) raf = requestAnimationFrame(tick); }
function redraw() { dirty = true; if (!playing && !raf) last = performance.now(); kick(); }
const stamp = s => `${Math.floor(s / 60)}:${s % 60 < 10 ? '0' : ''}${(Math.floor(s % 60 * 10) / 10).toFixed(1)}`;
let shown = '';
function heads() {
  $ph.style.transform = `translateX(${t * px}px)`; const s = stamp(t); if (s !== shown) { shown = s; $tc.textContent = s; scrub.value = t; scrub.setAttribute('aria-valuetext', s); }
}
function seek(v) { t = Math.max(0, Math.min(total(), v)); sync(true); heads(); redraw(); }
function play(on) { playing = on; if (on && !live) wake(); if (on && total() - t < 0.05) t = 0; curId = 0; sync(); $('#b-play').classList.toggle('on', on); $('#b-play').setAttribute('aria-label', on ? 'Pause' : 'Play'); last = performance.now(); redraw(); }

/* ---------- timeline ---------- */
const main = $('#r-main'), textRow = $('#r-text'), scrub = $('#scrub'), blade = $('#blade'), $ph = $('#ph'), $tc = $('#tc');
const nodes = new Map(); let px = 10, drag = null;
function film(cv, c, w) {
  const h = 40, tile = h * 16 / 9, s = SCENES[c.src], k = S.warm ? 0.9 : 0; cv.width = Math.round(w * dpr); cv.height = h * dpr; if (!s.ready) return; const x = cv.getContext('2d'); x.scale(dpr, dpr); x.imageSmoothingQuality = 'high';
  const put = () => { for (let X = -((c.from * px) % tile); X < w; X += tile) x.drawImage(s.img, stillAt(c.from + (X + tile / 2) / px) * SW, 0, SW, SH, X, 0, tile, h); };
  put(); grade(x, 0, 0, w, h, k, put);
}
function make(c) {
  const li = el('li', 'clip'), b = el('button'); b.type = 'button'; b.append(el('span', '', SCENES[c.src].name), document.createElement('canvas')); li.append(b);
  b.addEventListener('focus', () => select(c.id)); b.addEventListener('keydown', e => clipKey(e, c.id)); b.addEventListener('pointerdown', e => grab(e, c.id, li, b));
  return li;
}
const put3 = (x, s) => `translateX(${x}px) scaleX(${s})`;
/* Move every clip from where it is on screen now to where it belongs. Reading first,
   then writing, means any move can be interrupted halfway and stay continuous. */
function layout(how = {}) {
  const live = new Set(S.clips.map(c => c.id)), still = demo.classList.contains('still'), base = main.getBoundingClientRect().left, was = new Map();
  if (!still) for (const [id, n] of nodes) if (live.has(id)) { const r = n.li.getBoundingClientRect(); was.set(id, [r.left - base, r.width]); }
  const kept = document.activeElement;
  // two halves becoming one again: start from the span both covered, so no gap ever shows
  if (!still) for (const [id, n] of nodes) if (live.has(id)) { const x = n.li.nextElementSibling, o = was.get(id); if (x && ![...nodes].some(([k, m]) => m.li === x && live.has(k)) && $('span', x).textContent === $('span', n.li).textContent) { const q = x.getBoundingClientRect(); o[1] = q.right - base - o[0]; } }
  for (const [id, n] of nodes) if (!live.has(id)) { n.li.remove(); nodes.delete(id); }
  let a = 0;
  S.clips.forEach((c, i) => {
    let n = nodes.get(c.id); if (!n) nodes.set(c.id, n = { li: make(c), w: 0, from: -1, warm: S.warm });
    if (main.children[i] !== n.li) main.insertBefore(n.li, main.children[i] || null);
    const w = Math.max(4, c.dur * px - 2), x = a * px;
    if (Math.abs(n.w - w) > 0.3 || n.from !== c.from || n.warm !== S.warm) { n.li.style.width = w + 'px'; n.w = w; n.from = c.from; n.warm = S.warm; film($('canvas', n.li), c, w); }
    n.li.style.transform = `translateX(${x}px)`;
    n.li.classList.toggle('sel', c.id === sel); n.li.classList.toggle('ai', c.ai);
    n.li.firstChild.setAttribute('aria-label', `${SCENES[c.src].name}, clip ${i + 1} of ${S.clips.length}, ${c.dur.toFixed(1)} seconds`);
    const o = was.get(c.id);
    if (!still && n.li.animate) {
      if (n.anim) { n.anim.cancel(); n.anim = null; }
      if (o && (Math.abs(o[0] - x) > 0.6 || Math.abs(o[1] - w) > 0.6)) {
        n.anim = calm.matches ? n.li.animate([{ opacity: 0.35 }, { opacity: 1 }], 220)
          : n.li.animate([{ transform: put3(o[0], o[1] / w) }, { transform: put3(x, 1) }], { duration: how.ms || 420, delay: (how.ripple || 0) * i, easing: how.ease || LAND, fill: 'backwards' });
      } else if (!o && calm.matches) n.li.animate([{ opacity: 0.35 }, { opacity: 1 }], 220);
    }
    a += c.dur;
  });
  if (kept && kept !== document.activeElement && main.contains(kept)) kept.focus({ preventScroll: true });
  while (textRow.children.length > S.caps) textRow.lastChild.remove();
  LINES.slice(0, S.caps).forEach((L, i) => {
    let s = textRow.children[i]; const fresh = !s; if (fresh) { s = el('span', 'cap', L.words.join(' ')); textRow.append(s); }
    s.style.width = (L.b - L.a) * px + 'px'; s.style.transform = `translateX(${L.a * px}px)`;
    if (fresh && !still && s.animate) s.animate(calm.matches ? [{ opacity: 0 }, { opacity: 1 }] : [{ transform: put3(L.a * px, 0) }, { transform: put3(L.a * px, 1) }], { duration: 300, easing: OUT });
  });
  for (const r of $$('#seg input')) r.checked = r.value === S.shape;
  $('#tc-d').textContent = ' / ' + stamp(total()); scrub.max = total().toFixed(2);
  screen.setAttribute('aria-label', `Preview of a short film about a surf trip: ${S.clips.length} shots, ${S.shape}${S.caps ? ', with captions' : ''}${S.warm ? ', warm look' : ''}`);
  $$('#asks button').forEach(b => { const on = EDITS[b.dataset.k].on(); b.classList.toggle('used', on); });
  if (t > total()) t = 0;
  curId = 0; sync(!playing); heads(); redraw();
}
/* the cut: a blade comes down on the slant, the two halves part and close again */
function chop(left, right, time) {
  if (calm.matches || !blade.animate) return;
  const x = time * px; blade.animate([{ transform: `translate(${x}px,-14px) skewX(-13deg) scaleY(.1)`, opacity: 1 }, { transform: `translate(${x}px,0) skewX(-13deg) scaleY(1)`, opacity: 1, offset: 0.35 }, { transform: `translate(${x}px,0) skewX(0deg) scaleY(1)`, opacity: 0 }], { duration: 340, easing: OUT });
  [[left, -5], [right, 7]].forEach(([id, d]) => { const b = nodes.get(id); if (b) b.li.firstChild.animate([{ transform: 'none' }, { transform: `translateX(${d}px)`, offset: 0.3 }, { transform: 'none' }], { duration: 360, easing: OUT }); });
}
const select = id => { sel = id; for (const [k, n] of nodes) n.li.classList.toggle('sel', k === id); };
const focusClip = i => nodes.get(S.clips[Math.max(0, Math.min(i, S.clips.length - 1))].id).li.firstChild.focus({ preventScroll: true });
function clipKey(e, id) {
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  const i = S.clips.findIndex(c => c.id === id), to = e.key === 'ArrowLeft' ? i - 1 : e.key === 'ArrowRight' ? i + 1 : -1;
  if (/^Arrow(Left|Right)$/.test(e.key)) { e.preventDefault(); if (to < 0 || to >= S.clips.length) return; mine(); const j = S.clips.findIndex(c => c.id === id); if (j < 0) return; move(j, Math.min(to, S.clips.length - 1)); focusClip(to); say(`Moved to position ${to + 1}`); }
  else if (e.key === 'Delete' || e.key === 'Backspace') { e.preventDefault(); if (S.clips.length < 2) return say('The last clip stays'); mine(); commit('delete a clip', { ...S, clips: S.clips.filter(c => c.id !== id) }, { ripple: 14 }); focusClip(i); say('Clip removed'); }
}
function move(i, to) { const clips = [...S.clips]; clips.splice(to, 0, clips.splice(i, 1)[0]); commit('move a clip', { ...S, clips }); }
function cutAt(i, d, extra = {}, more = {}) { const c = S.clips[i], b = { ...c, id: uid++, from: c.from + d, dur: c.dur - d, ...more }, clips = [...S.clips]; clips.splice(i, 1, { ...c, dur: d, ...extra }, b); return [{ ...S, clips }, b.id]; }
function split() {
  mine(); settle(); const [c, local, i] = at(t); if (local < 0.2 || c.dur - local < 0.2) return say('Move the playhead away from the cut to split here');
  const time = t, [next, id] = cutAt(i, local); commit('split a clip', next); chop(c.id, id, time); select(id); say('Clip split');
}
function grab(e, id, li, b) {
  if (e.button || busy) return; select(id); settle();
  const x0 = e.clientX, i0 = S.clips.findIndex(c => c.id === id); if (i0 < 0) return;
  const from = startOf(i0) * px, me = S.clips[i0], rest = S.clips.filter(c => c.id !== id); let moved = false, to = i0;
  const slide = () => { let a = 0; rest.forEach((c, i) => { if (i === to) a += me.dur; const n = nodes.get(c.id), x = a * px; if (n.at !== x) { const r = n.li.getBoundingClientRect().left - main.getBoundingClientRect().left; n.at = x; if (n.anim) n.anim.cancel(); n.li.style.transform = `translateX(${x}px)`; if (!calm.matches && n.li.animate) n.anim = n.li.animate([{ transform: `translateX(${r}px)` }, { transform: `translateX(${x}px)` }], { duration: 260, easing: OUT }); } a += c.dur; }); };
  const mv = ev => {
    const dx = ev.clientX - x0; if (!moved && Math.abs(dx) < 5) return;
    if (!moved) { moved = true; mine(); li.classList.add('drag'); b.setPointerCapture(ev.pointerId); rest.forEach((c, i) => { nodes.get(c.id).at = startOf(S.clips.indexOf(c)) * px; }); }
    const n = nodes.get(id); if (n.anim) { n.anim.cancel(); n.anim = null; } li.style.transform = `translate(${from + dx}px,-5px)`;
    const mid = (from + dx) / px + me.dur / 2; let a = 0, was = to; to = 0; for (const c of rest) { if (mid > a + c.dur / 2) to++; a += c.dur; }
    if (to !== was) slide();
  };
  const up = ev => {
    b.removeEventListener('pointermove', mv); b.removeEventListener('pointerup', up); b.removeEventListener('pointercancel', up); li.classList.remove('drag');
    if (!moved) return;
    if (ev.type === 'pointerup' && to !== i0) { move(i0, to); say(`Moved to position ${to + 1}`); } else layout();
  };
  b.addEventListener('pointermove', mv); b.addEventListener('pointerup', up); b.addEventListener('pointercancel', up);
}
/* waveforms, ruler and beat marks */
function lane(id, fn) { const cv = $(id), w = cv.clientWidth, h = cv.clientHeight; cv.width = w * dpr; cv.height = h * dpr; const x = cv.getContext('2d'); x.scale(dpr, dpr); fn(x, w, h); }
function lanes() {
  lane('#ruler', (x, w, h) => { x.font = '11px "Segoe UI", system-ui, sans-serif'; for (let s = 0; s <= D; s++) { const big = s % 5 === 0; R(x, big ? '#8d949c' : '#4a5056', s * px, big ? h - 9 : h - 5, 1, 9); if (big && s < D) { x.fillStyle = '#b3b9c0'; x.fillText(stamp(s).slice(0, -2), s * px + 6, h - 8); } } });
  lane('#voice', (x, w, h) => { for (let X = 0, i = 0; X < w; X += 3, i++) { const s = X / px, L = LINES.find(l => s >= l.a && s <= l.b), v = L ? 0.25 + 0.75 * seeded(i) * Math.abs(Math.sin((s - L.a) * 7)) : 0.05; R(x, '#8fabe8', X, h / 2 - v * h * 0.42, 2, Math.max(1, v * h * 0.84)); } });
  lane('#music', (x, w, h) => { for (let X = 0, i = 0; X < w; X += 3, i++) { const v = 0.18 + 0.72 * Math.exp(-((X / px / BEAT) % 1) * 4.2) + 0.12 * seeded(i + 900); R(x, '#5f86d6', X, h - v * h * 0.86, 2, v * h * 0.86); } });
  beatMarks(S.beats ? 99 : 0);
}
let marks = 0;
function beatMarks(n) { marks = n; lane('#beats', (x, w, h) => { for (let b = 0; b < n && b * BEAT < D; b++) R(x, '#ff8562', b * BEAT * px, 0, 2, h); }); }
let sized = '';
function size() {
  const r = screen.parentElement.getBoundingClientRect(), key = [r.width, r.height, $('#tl').clientWidth, devicePixelRatio].join(); if (key === sized) return; sized = key;
  dpr = Math.min(1.75, devicePixelRatio || 1); vw = r.width; vh = r.height; screen.width = Math.round(vw * dpr); screen.height = Math.round(vh * dpr);
  px = $('#tl').clientWidth / D; for (const n of nodes.values()) n.w = 0; demo.classList.add('still'); lanes(); layout(); draw(); demo.classList.remove('still');
}

/* ---------- the scripted director ---------- */
const log = $('#log'), nib = $('#nibber');
const STOP = {};
const wait = (ms, my) => new Promise((ok, no) => setTimeout(() => my === run ? ok() : no(STOP), calm.matches ? Math.min(ms, 140) : ms));
const foot = () => { log.scrollTop = log.scrollHeight; };
function bubble(cls, text) { const li = el('li', cls); li.append(el('p', '', text)); log.append(li); while (log.children.length > 16) log.firstElementChild.remove(); foot(); }
function point(target, fx = 0.5, fy = 0.5) {
  const a = demo.getBoundingClientRect(), r = target.getBoundingClientRect ? target.getBoundingClientRect() : target;
  nib.style.transform = `translate(${Math.min(a.width - 92, r.left - a.left + r.width * fx)}px,${Math.min(a.height - 48, r.top - a.top + r.height * fy)}px)`; nib.classList.add('on');
}
const spot = s => { const r = main.getBoundingClientRect(); return { left: r.left + s * px, top: r.top, width: 0, height: r.height }; };
function tap() { nib.classList.remove('tap'); void nib.offsetWidth; nib.classList.add('tap'); }

/* whole beats for every piece; pieces of one take stay continuous, and none runs past its footage */
function onBeats(clips) {
  let prev = null, was = null;
  return clips.map(c => {
    const dur = Math.min(LONG, (c.n || Math.max(1, Math.round(c.dur / BEAT))) * BEAT), from = Math.max(0, Math.min(joined(was, c) ? prev.from + prev.dur : c.from, LONG - dur));
    was = c; return prev = { ...c, dur, from, ai: true };
  });
}
const EDITS = {
  beat: {
    match: /\b(beats?|music|rhythm|tempo|faster|pace|punchy|tighten|snappy|cuts?)\b/i, label: 'cut to the beat', on: () => S.beats,
    done: 'The shots are already on the beat. Undo it, or ask for something else.',
    async go(step, my) {
      const m = $('#music'); point(m, 0.02); let done = step('Listening for the beat'); await wait(260, my);
      nib.classList.add('steady'); for (let b = 1; b <= 24; b += 1) { beatMarks(b); if (b % 4 === 1) point(m, Math.min(0.98, (b * BEAT + 1.4) / D)); await wait(calm.matches ? 0 : 26, my); }
      put({ ...S, beats: true }); done('Found the beat: 96 a minute'); await wait(180, my);
      const plan = S.clips.map(c => ({ id: c.id, dur: c.dur, n: Math.max(1, Math.round(c.dur / BEAT)), max: Math.floor(LONG / BEAT) }));
      const want = Math.min(24, Math.round(total() / BEAT)), sum = () => plan.reduce((n, p) => n + p.n, 0), off = p => p.dur / BEAT - p.n;
      while (sum() > want) plan.reduce((a, b) => b.n > a.n ? b : a).n--;
      for (let p; sum() < want && (p = plan.filter(p => p.n < p.max).sort((a, b) => off(b) - off(a))[0]);) p.n++;
      done = step('Cutting the long shots'); let cuts = 0;
      for (const p of plan) if (p.n > 3) {
        const i = S.clips.findIndex(c => c.id === p.id), first = Math.ceil(p.n / 2), d = p.dur * first / p.n, time = startOf(i) + d;
        point(spot(time)); await wait(230, my); tap();
        const [next, id] = cutAt(i, d, { n: first, ai: true }, { n: p.n - first, ai: true, punch: S.clips[i].punch > 1 ? 1 : 1.32 }); put(next); chop(p.id, id, time); cuts++; await wait(110, my);
      } else S = { ...S, clips: S.clips.map(c => c.id === p.id ? { ...c, n: p.n } : c) };
      done(cuts ? `Made ${cuts} cuts` : 'No shot was long enough to cut');
      done = step('Moving every cut onto a beat'); point(spot(0.4)); await wait(240, my); tap(); point(spot(D - 1.6));
      put({ ...S, clips: onBeats(S.clips) }, { ripple: 34, ms: 520 }); await wait(820, my); done('Every cut lands on a beat');
      return `${S.clips.length} shots, all on the beat.`;
    },
  },
  caps: {
    match: /\b(caption\w*|subtitle\w*|text|words?|transcri\w*)\b/i, label: 'add captions', on: () => S.caps > 0,
    done: 'Captions are already on. Undo takes them off.',
    async go(step, my) {
      point($('#voice'), 0.05); let done = step('Listening to the voice-over'); await wait(260, my); point($('#voice'), 0.8); await wait(560, my); done(`Heard ${WORDS} words`);
      done = step('Timing them word by word');
      for (let i = 1; i <= LINES.length; i++) { const r = textRow.getBoundingClientRect(); point({ left: r.left + LINES[i - 1].a * px, top: r.top, width: 30, height: r.height }); await wait(190, my); tap(); put({ ...S, caps: i }); point({ left: r.left + LINES[i - 1].b * px, top: r.top, width: 0, height: r.height }); await wait(170, my); }
      done('Timed to each word'); seek(LINES[0].a + 0.3); roll();
      done = step('Checking the edges'); point(screen, 0.6, 0.78); await wait(520, my); done('Inside the safe area');
      return 'Captions are on. The word being spoken lights up.';
    },
  },
  tall: {
    match: /\b(vertical\w*|9:16|portrait|tiktok|reels?|shorts|phone|tall)\b/i, label: 'make it vertical', on: () => S.shape === '9:16',
    done: 'It is already vertical. Pick 16:9 to go back.',
    async go(step, my) {
      let done = step('Finding the subject of each shot');
      const every = Math.ceil(S.clips.length / 5); for (let i = 0, a = 0; i < S.clips.length; a += S.clips[i].dur, i++) if (i % every === 0) { point(spot(a + S.clips[i].dur / 2)); tap(); await wait(150, my); }
      done(`Marked the subject in ${S.clips.length} shots`); done = step('Changing the frame to 9:16'); point($('#seg'), 0.8); await wait(300, my); tap(); fade(); put({ ...S, shape: '9:16' }); await wait(760, my); done('Changed the frame to 9:16');
      if (S.caps) { done = step('Moving the captions up'); point(screen, 0.6, 0.7); await wait(380, my); done('Captions sit clear of the app’s buttons'); }
      return 'Vertical, with the subject still in frame.';
    },
  },
  warm: {
    match: /\b(warm\w*|look|colou?rs?|grade|golden|sunset|cinematic|filter)\b/i, label: 'warm look', on: () => S.warm,
    done: 'The warm look is already on.',
    async go(step, my) {
      let done = step('Looking at every shot'); point(screen, 0.4, 0.4); await wait(560, my); done(`Looked at ${S.clips.length} shots`);
      done = step('Warming the colour'); point(screen, 0.55, 0.5); await wait(200, my); tap(); fade(); put({ ...S, warm: true }); await wait(700, my); done('Same warmth from sunrise to fire');
      return 'Warmer. Undo if you liked it cooler.';
    },
  },
};
const ORDER = ['beat', 'caps', 'tall', 'warm'];
/* reduced motion: a big picture change crossfades instead of travelling */
function fade() {
  if (!calm.matches) return; const c = document.createElement('canvas'); c.className = 'd-ghost'; c.width = screen.width; c.height = screen.height; c.getContext('2d').drawImage(screen, 0, 0); screen.after(c);
  const a = c.animate([{ opacity: 1 }, { opacity: 0 }], 260); a.onfinish = () => c.remove();
}
function lock(on) { busy = on; demo.classList.toggle('busy', on); $('.send').setAttribute('aria-label', on ? 'Stop' : 'Send'); if (!on) $$('#asks .run').forEach(b => b.classList.remove('run')); buttons(); }

async function ask(text) {
  if (busy) stop(); settle();
  bubble('msg-y', text);
  if (/\b(undo|revert|take (it|that) back)\b/i.test(text)) return past.length ? undo() : void answer('There is nothing to undo yet.');
  if (/^\s*(play|pause|stop)\b/i.test(text)) { play(/play/i.test(text)); return void answer(playing ? 'Playing.' : 'Paused.'); }
  let jobs = ORDER.filter(k => EDITS[k].match.test(text));
  // "cut" alone is a hint, not a request, when something more specific matched
  if (jobs.length > 1 && jobs[0] === 'beat' && !/beat|music|rhythm|tempo|faster|pace|punchy|tighten|snappy/i.test(text)) jobs.shift();
  if (!jobs.length) return void answer('This little demo only knows four edits: beat, captions, vertical and warm. The Director in the app reads any request.');
  const ready = jobs.filter(k => !EDITS[k].on()); if (!ready.length) return void answer(EDITS[jobs[0]].done);
  const my = ++run, entry = { label: ready.map(k => EDITS[k].label).join(' and '), state: S, trail: [] };
  past.push(entry); future.length = 0; trail = entry.trail; lock(true); $$('#asks button').forEach(b => b.classList.toggle('run', b.dataset.k === ready[0]));
  const box = el('li', 'msg-d'), list = el('ul', 'steps-d'); box.append(list); log.append(box); foot();
  const step = s => { const li = el('li', 'doing', s); list.append(li); foot(); return d => { li.className = 'did'; li.textContent = d; foot(); }; };
  try {
    let end = ''; for (const k of ready) { $$('#asks button').forEach(b => b.classList.toggle('run', b.dataset.k === k)); end = await EDITS[k].go(step, my); }
    if (ready.length > 1) end = 'All done. One undo takes the whole request back.';
    trail = null; box.append(el('p', '', end)); $$('.undo-this').forEach(x => x.remove());
    const u = el('button', 'undo-this', 'Undo this'); u.type = 'button'; u.addEventListener('click', () => { touched = true; undo(); log.focus({ preventScroll: true }); }); box.append(u); foot(); if (touched) say(end);
    lock(false); setTimeout(() => { if (my === run && !busy) nib.classList.remove('on'); }, 700);
  } catch (e) { if (e !== STOP) { trail = null; lock(false); throw e; } }
}
function answer(m) { bubble('msg-d', m); say(m); }
/* give up on the edit in progress; what it did so far plays back out */
function stop() { run++; $$('.doing').forEach(x => { x.className = 'did'; x.textContent = 'Stopped'; }); trail = null; lock(false); undo('stop'); }
function undo(why) {
  if (busy) return stop(); settle(); if (!past.length) return;
  run++; nib.classList.remove('on'); $$('.undo-this').forEach(x => x.remove());
  const e = past.pop(); if (why !== 'stop') future.push({ label: e.label, state: S, trail: e.trail });
  const back = e.trail.slice(1).reverse(); back.push(e.state);
  const m = (why === 'stop' ? 'Stopped, and put back: ' : 'Undone: ') + e.label; bubble('msg-n', m); say(m); buttons();
  if (S.beats && !e.state.beats) beatMarks(24);
  if (calm.matches || back.length < 2) { fade(); S = e.state; beatMarks(S.beats ? 99 : 0); layout(); return; }
  // the same moves, backwards and quicker; settle() can end it at any point
  rewind = { to: e.state, timer: 0 }; const gap = Math.min(130, 760 / back.length);
  const next = () => { S = back.shift(); layout({ ms: 300, ease: OUT, ripple: back.length ? 0 : 8 }); if (marks && !S.beats) beatMarks(0); if (back.length) rewind.timer = setTimeout(next, gap); else rewind = null; };
  next();
}
function redo() { if (busy) return; settle(); if (!future.length) return; const e = future.pop(); past.push({ label: e.label, state: S, trail: e.trail }); fade(); S = e.state; beatMarks(S.beats ? 99 : 0); layout({ ripple: 20 }); buttons(); bubble('msg-n', 'Redone: ' + e.label); say('Redone: ' + e.label); }
function buttons() { const u = $('#b-undo'); u.setAttribute('aria-disabled', !past.length); u.setAttribute('aria-label', past.length ? 'Undo: ' + past[past.length - 1].label : 'Undo'); $('#b-redo').setAttribute('aria-disabled', !future.length || busy); }
/* a person has taken over: the opening example must not start, and a running edit yields */
function mine() { touched = true; if (busy) stop(); }

/* ---------- wiring ---------- */
const input = $('#ask');
input.disabled = scrub.disabled = $('#b-undo').disabled = $('#b-redo').disabled = false; // aria-disabled from here on, so focus is never lost
 $('.send').disabled = false;
$$('#asks button').forEach((b, i) => { b.dataset.k = ORDER[i]; });
$('#asks').addEventListener('click', e => { const b = e.target.closest('button'); if (b) { touched = true; ask(b.dataset.ask); } });
$('#ask-form').addEventListener('submit', e => { e.preventDefault(); touched = true; const v = input.value.trim(); if (v) { input.value = ''; ask(v); } else if (busy) stop(); else input.focus(); });
input.addEventListener('focus', () => { touched = true; });
$('#b-play').addEventListener('click', () => { touched = true; play(!playing); });
$('#b-undo').addEventListener('click', () => { touched = true; undo(); });
$('#b-redo').addEventListener('click', () => { touched = true; redo(); }); $('#b-split').addEventListener('click', split);
$('#seg').addEventListener('change', e => { mine(); settle(); fade(); commit('change the shape to ' + e.target.value, { ...S, shape: e.target.value }); say('Frame is now ' + e.target.value); });
scrub.addEventListener('input', () => { touched = true; if (playing) play(false); const v = +scrub.value; shown = ''; seek(v); });
demo.addEventListener('keydown', e => {
  if (e.target === input) return; const k = e.key.toLowerCase(), mod = e.ctrlKey || e.metaKey;
  if (mod && k === 'z') { e.preventDefault(); touched = true; if (e.shiftKey) redo(); else undo(); }
  else if (!mod && !e.altKey && k === 's') { e.preventDefault(); split(); }
  else if (k === ' ' && e.target.closest('.clip')) { e.preventDefault(); touched = true; play(!playing); }
});
main.replaceChildren(); screen.after(den);
/* video starts loading after the page has painted and the demo is close; Save-Data and
   reduced motion stay on stills until someone presses play */
function wake() { if (live) return; live = true; curId = 0; sync(true); let i = 0; const more = () => { while (i < SCENES.length && decks.some(d => d.src === i)) i++; if (i < SCENES.length) { const d = deckFor(i, null); let go = () => { go = () => {}; more(); }; d.v.addEventListener('canplaythrough', () => go(), { once: true }); d.v.addEventListener('error', () => go(), { once: true }); setTimeout(() => go(), 2500); } }; more(); }
// the page may start playback itself only where motion and data allow it; a person can always press play
function roll() { if (!calm.matches && (!saver || live)) play(true); }
function whenNear() { new IntersectionObserver((es, o) => { if (es[es.length - 1].isIntersecting) { o.disconnect(); if (!saver && !calm.matches) (window.requestIdleCallback || setTimeout)(wake); } }, { rootMargin: '300px' }).observe(demo); }
if (document.readyState === 'complete') whenNear(); else addEventListener('load', whenNear, { once: true });
new ResizeObserver(() => size()).observe($('#tl')); new ResizeObserver(() => size()).observe(screen.parentElement); size(); buttons(); demo.classList.add('ready'); SCENES.forEach(s => { s.img.src = s.strip; });

/* ---------- the opening: the page itself gets cut and snapped back (about 2 s) ---------- */
if (!calm.matches && scrollY < 200 && document.body.animate) {
  const hero = $('.hero'), sw = $('#sweep'), W = hero.clientWidth, a = $('.h-a'), b = $('.h-b');
  const A = (n, k, o) => n.animate(k, { easing: OUT, fill: 'backwards', ...o });
  sw.animate([{ transform: 'translateX(0)', opacity: 1 }, { transform: `translateX(${W}px)`, opacity: 1, offset: 0.96 }, { transform: `translateX(${W}px)`, opacity: 0 }], { duration: 1150, easing: 'cubic-bezier(.45,.05,.35,1)' });
  const edge = b.getBoundingClientRect(), one = edge.top < a.getBoundingClientRect().bottom - 4, when = one ? 250 + 620 * edge.left / W : 480;
  A(a, [{ transform: 'none' }, { transform: 'translateX(-.09em)', offset: 0.22 }, { transform: 'none' }], { delay: when, duration: 620 });
  A(b, [{ transform: 'none' }, { transform: 'translateX(.2em)', offset: 0.22 }, { transform: 'none' }], { delay: when, duration: 620 });
  const from = $('#tl').clientWidth;
  [...main.children].forEach((li, i) => { A(li.firstChild, [{ transform: `translateX(${from}px)` }, { transform: 'none' }], { delay: 340 + i * 105, duration: 760 }); });
  A($('.tl-voice'), [{ transform: 'translateX(100%)' }, { transform: 'none' }], { delay: 760, duration: 760 }); A($('.tl-music'), [{ transform: 'translateX(100%)' }, { transform: 'none' }], { delay: 860, duration: 760 });
}
/* then the director does one edit as an example, unless you got there first */
let opened = false;
async function open() {
  if (opened || touched || calm.matches) return; opened = true; await sleep(1500); if (touched || !visible) return void (opened = touched);
  roll(); await sleep(900);
  const line = 'Cut this to the beat';
  for (let i = 1; i <= line.length && !touched; i++) { input.value = line.slice(0, i); await sleep(32); }
  await sleep(touched ? 0 : 320); if (input.value === '' || line.startsWith(input.value)) input.value = ''; if (!touched) ask(line);
}
let resume = false, inView = false;
function show(on) { if (on === visible) return; visible = on; if (on) { if (resume) play(true); redraw(); } else { resume = playing; if (playing) play(false); } }
new IntersectionObserver(es => { inView = es[es.length - 1].isIntersecting; show(inView && !document.hidden); }, { threshold: 0.2 }).observe(demo);
// the example waits until the timeline itself is in view, so nobody misses the cut
new IntersectionObserver((es, o) => { if (es[es.length - 1].isIntersecting) { o.disconnect(); open(); } }, { threshold: 0.7 }).observe($('#tl'));
document.addEventListener('visibilitychange', () => show(inView && !document.hidden));
})();
