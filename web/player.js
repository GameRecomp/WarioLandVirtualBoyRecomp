// SPDX-License-Identifier: MIT
// The browser player (docs/PLAN.md, M8): picks the dump, fetches and checks the colour pack, keeps
// both and the save in the browser's storage (OPFS), runs the game at 50 Hz, draws at the
// display's rate with the tilt, plays the sound. The module `pkg/vbwarioland_web.js` is the
// runtime, the hardware and the renderer (tools/build-web).
import init, { create, identify, colorpack, is_colorpack, code_module } from './pkg/vbwarioland_web.js';
import { attachCode } from './code.js';

const $ = (id) => document.getElementById(id);
const KEYS = {
  ArrowUp: 1 << 11, ArrowDown: 1 << 10, ArrowLeft: 1 << 9, ArrowRight: 1 << 8,
  KeyI: 1 << 6, KeyK: 1 << 15, KeyJ: 1 << 14, KeyL: 1 << 7,
  KeyX: 1 << 2, KeyZ: 1 << 3, KeyQ: 1 << 5, KeyW: 1 << 4, Enter: 1 << 12, Backspace: 1 << 13,
};

// ---- storage (OPFS) ----
async function dir() { return navigator.storage.getDirectory(); }
async function load(name) {
  try { return new Uint8Array(await (await (await (await dir()).getFileHandle(name)).getFile()).arrayBuffer()); }
  catch { return null; }
}
async function store(name, bytes) {
  const w = await (await (await dir()).getFileHandle(name, { create: true })).createWritable();
  await w.write(bytes); await w.close();
}
async function sha256(bytes) {
  const d = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  return [...d].map((b) => b.toString(16).padStart(2, '0')).join('');
}

// ---- setup ----
const wasm = await init();
const pack = JSON.parse(colorpack());
$('pack-source').href = pack.source;
$('pack-license').textContent = pack.license;
let rom = await load('rom.vb');
let ownPack = await load('colorpack.vbcp');
function ready() {
  $('rom-state').textContent = rom ? `✓ ${identify(rom)}` : '';
  $('pack-state').textContent = ownPack ? '✓ stored' : '';
  $('play').disabled = !rom;
}
ready();
$('rom').onchange = async (e) => {
  const b = new Uint8Array(await e.target.files[0].arrayBuffer());
  if (!identify(b)) { $('rom-state').textContent = '✗ not the supported dump (see TARGETS.md)'; return; }
  rom = b; await store('rom.vb', b); ready();
};
$('pack').onchange = async (e) => {
  const b = new Uint8Array(await e.target.files[0].arrayBuffer());
  ownPack = b; await store('colorpack.vbcp', b); ready();
};

/// The colour pack: stored, else fetched from its pinned home (CORS) and checked by SHA-256.
async function getPack() {
  if (!$('color').checked) return null;
  if (ownPack) return ownPack;
  const r = await fetch(pack.url);
  if (!r.ok) throw new Error(`colour pack: HTTP ${r.status}`);
  const b = new Uint8Array(await r.arrayBuffer());
  if (await sha256(b) !== pack.sha256 || !is_colorpack(b)) throw new Error('colour pack: not the pinned file');
  ownPack = b; await store('colorpack.vbcp', b);
  return b;
}

// ---- tilt: the pointer held on the picture, or the device's orientation ----
const tilt = { x: 0, y: 0, pointer: null, base: null };
function onOrientation(e) {
  if (e.beta == null) return;
  const angle = (screen.orientation && screen.orientation.angle) || 0;
  const [h, v] = angle === 90 ? [e.beta, -e.gamma] : angle === 270 || angle === -90 ? [-e.beta, e.gamma] : [e.gamma, e.beta];
  if (!tilt.base) tilt.base = [h, v];
  // The rest position follows slowly, so the picture settles when the device is held still.
  tilt.base[0] += (h - tilt.base[0]) * 0.01; tilt.base[1] += (v - tilt.base[1]) * 0.01;
  tilt.x = Math.max(-1, Math.min(1, (h - tilt.base[0]) / 20));
  tilt.y = Math.max(-1, Math.min(1, (v - tilt.base[1]) / 20));
}

// ---- sound: an AudioWorklet fed by the frames ----
const WORKLET = `
class Feed extends AudioWorkletProcessor {
  constructor() { super(); this.q = []; this.o = 0; this.port.onmessage = (e) => this.q.push(e.data); }
  process(_, outputs) {
    const [l, r] = outputs[0];
    for (let i = 0; i < l.length; i++) {
      while (this.q.length && this.o >= this.q[0].length) { this.q.shift(); this.o = 0; }
      if (!this.q.length) { l[i] = r[i] = 0; continue; }
      const b = this.q[0]; l[i] = b[this.o] / 32768; r[i] = b[this.o + 1] / 32768; this.o += 2;
    }
    return true;
  }
}
registerProcessor('feed', Feed);`;
async function sound(rate) {
  try {
    const ctx = new AudioContext({ sampleRate: rate });
    await ctx.audioWorklet.addModule(URL.createObjectURL(new Blob([WORKLET], { type: 'text/javascript' })));
    const node = new AudioWorkletNode(ctx, 'feed', { outputChannelCount: [2] });
    node.connect(ctx.destination);
    return { ctx, node };
  } catch (e) { console.warn('no sound', e); return null; }
}

// ---- play ----
$('play').onclick = async () => {
  try {
    if (typeof DeviceOrientationEvent !== 'undefined' && DeviceOrientationEvent.requestPermission) {
      await DeviceOrientationEvent.requestPermission().catch(() => {});
    }
    window.addEventListener('deviceorientation', onOrientation);
    const colors = await getPack().catch((e) => { alert(`${e.message}: playing in red`); return null; });
    $('setup').hidden = true; $('game').hidden = false;
    const canvas = $('screen');
    const size = () => {
      canvas.width = Math.round(canvas.clientWidth * devicePixelRatio);
      canvas.height = Math.round(canvas.clientHeight * devicePixelRatio);
    };
    size(); addEventListener('resize', size);
    const player = await create(canvas, rom, colors, await load('save.sav'));
    // The game's code as WebAssembly (else the interpreter runs).
    try { await attachCode(wasm, player, code_module(rom)); } catch (e) { console.warn('code module:', e); }
    const audio = await sound(player.audio_rate());
    const held = new Set();
    addEventListener('keydown', (e) => {
      if (e.code === 'KeyV') { $('view').value = player.next_view(); return; }
      if (KEYS[e.code]) { held.add(e.code); e.preventDefault(); }
    });
    addEventListener('keyup', (e) => held.delete(e.code));
    addEventListener('blur', () => held.clear());
    $('view').onchange = () => player.set_view($('view').value);
    // Touch: the on-screen buttons appear with the first touch; the tilt then comes from the
    // device's orientation alone (the pointer tilts only with a mouse or a pen).
    const touch = new Map();
    const pressed = () => [...touch.values()].reduce((k, b) => k | Number(b.dataset.k), 0);
    addEventListener('pointerdown', (e) => { if (e.pointerType === 'touch') $('touch').hidden = false; });
    for (const b of document.querySelectorAll('#touch b')) {
      b.onpointerdown = (e) => { e.preventDefault(); b.setPointerCapture(e.pointerId); touch.set(e.pointerId, b); b.classList.add('on'); };
      b.onpointerup = b.onpointercancel = (e) => { touch.delete(e.pointerId); b.classList.remove('on'); };
    }
    canvas.onpointerdown = (e) => {
      if (e.pointerType === 'touch') return;
      canvas.setPointerCapture(e.pointerId); tilt.pointer = e;
    };
    canvas.onpointermove = (e) => { if (tilt.pointer) tilt.pointer = e; };
    canvas.onpointerup = () => { tilt.pointer = null; };
    const keys = () => {
      let k = pressed();
      for (const c of held) k |= KEYS[c];
      for (const p of navigator.getGamepads ? navigator.getGamepads() : []) {
        if (!p) continue;
        const b = (i) => p.buttons[i] && p.buttons[i].pressed;
        const ax = (i) => p.axes[i] || 0;
        if (b(12) || ax(1) < -0.5) k |= 1 << 11; if (b(13) || ax(1) > 0.5) k |= 1 << 10;
        if (b(14) || ax(0) < -0.5) k |= 1 << 9; if (b(15) || ax(0) > 0.5) k |= 1 << 8;
        if (ax(3) < -0.5) k |= 1 << 6; if (ax(3) > 0.5) k |= 1 << 15;
        if (ax(2) < -0.5) k |= 1 << 14; if (ax(2) > 0.5) k |= 1 << 7;
        if (b(1)) k |= 1 << 2; if (b(0)) k |= 1 << 3; if (b(4)) k |= 1 << 5; if (b(5)) k |= 1 << 4;
        if (b(9)) k |= 1 << 12; if (b(8)) k |= 1 << 13;
      }
      return k;
    };
    let last = performance.now(), acc = 0, saveAt = 0;
    const loop = (now) => {
      acc += Math.min(now - last, 100); last = now;
      while (acc >= 20) {
        acc -= 20;
        player.frame(keys());
        const a = player.audio();
        if (audio && a.length) audio.node.port.postMessage(a);
        const s = player.save();
        if (s) saveAt = now + 1000, pendingSave = s;
      }
      if (pendingSave && now >= saveAt) { store('save.sav', pendingSave); pendingSave = null; }
      let tx = tilt.x, ty = tilt.y;
      if (tilt.pointer) {
        const r = canvas.getBoundingClientRect();
        tx = ((tilt.pointer.clientX - r.left) / r.width) * 2 - 1;
        ty = ((tilt.pointer.clientY - r.top) / r.height) * 2 - 1;
      }
      player.render(canvas.width, canvas.height, tx, ty);
      requestAnimationFrame(loop);
    };
    let pendingSave = null;
    addEventListener('pointerdown', () => audio && audio.ctx.resume(), { once: true });
    if (audio) audio.ctx.resume();
    requestAnimationFrame(loop);
  } catch (e) {
    console.error(e); alert(`Could not start: ${e.message || e}`);
  }
};
