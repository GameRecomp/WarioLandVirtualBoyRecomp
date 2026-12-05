// SPDX-License-Identifier: MIT
// The browser player (docs/PLAN.md, M8): the dump, the colour pack and the save from the browser's
// storage (OPFS, put there by the start page), the game's code as WebAssembly, the game at 50 Hz,
// drawn at the display's rate with the tilt, the sound, and the settings (remembered by the browser,
// the original unless chosen otherwise). The module `pkg/vbwarioland_web.js` is the runtime, the
// hardware and the renderer (tools/build-web).
import init, { create, identify, code_module } from './pkg/vbwarioland_web.js';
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

// ---- settings: as the window's settings file, the original unless chosen otherwise (fast
// forward is on, as it leaves the game as it is) ----
const SETTINGS = 'vbwarioland.settings';
const DEFAULTS = { view: 'left', depth: 1.5, color: false, volume: 100, touch: 'auto', fast_forward: true, show_fps: false };
const settings = { ...DEFAULTS };
try { Object.assign(settings, JSON.parse(localStorage.getItem(SETTINGS) || '{}')); } catch { /* the defaults */ }
const saveSettings = () => localStorage.setItem(SETTINGS, JSON.stringify(settings));
const dialog = $('settings');
const form = dialog.querySelector('form');
let player = null;
let touchSeen = false;
function applySettings() {
  if (player) {
    if (!player.set_view(settings.view)) settings.view = player.view();
    player.set_depth(Number(settings.depth));
  }
  $('touch').hidden = settings.touch === 'off' || (settings.touch === 'auto' && !touchSeen);
  $('fps').hidden = !settings.show_fps;
}
function showSettings() {
  for (const el of form.elements) {
    if (!el.name) continue;
    if (el.type === 'checkbox') el.checked = !!settings[el.name]; else el.value = String(settings[el.name]);
  }
}
form.addEventListener('input', () => {
  for (const el of form.elements) {
    if (!el.name) continue;
    if (el.type === 'checkbox') settings[el.name] = el.checked;
    else if (el.type === 'range') settings[el.name] = Number(el.value);
    else settings[el.name] = el.value;
  }
  saveSettings();
  applySettings();
});
const held = new Set();
function toggleSettings() {
  if (dialog.open) { dialog.close(); return; }
  showSettings();
  held.clear();
  dialog.showModal();
}
$('settings-open').onclick = toggleSettings;
$('back').onclick = () => { location.href = 'index.html'; };
$('full').onclick = () => {
  if (document.fullscreenElement) document.exitFullscreen(); else document.documentElement.requestFullscreen?.();
};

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
      const b = this.q[0]; l[i] = b[this.o]; r[i] = b[this.o + 1]; this.o += 2;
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

// ---- the files ----
const wasm = await init();
const rom = await load('rom.vb');
if (!rom || !identify(rom)) {
  // Nothing stored yet: the start page picks the dump.
  location.replace('index.html');
  throw new Error('no dump stored');
}
$('start-state').textContent = `${identify(rom)}${settings.color ? ', in colour' : ''}`;

// ---- play: started by a click (sound and the orientation need one) ----
$('go').onclick = async () => {
  $('go').disabled = true;
  try {
    if (typeof DeviceOrientationEvent !== 'undefined' && DeviceOrientationEvent.requestPermission) {
      await DeviceOrientationEvent.requestPermission().catch(() => {});
    }
    addEventListener('deviceorientation', onOrientation);
    const colors = settings.color ? await load('colorpack.vbcp') : null;
    const canvas = $('screen');
    const size = () => {
      canvas.width = Math.round(canvas.clientWidth * devicePixelRatio);
      canvas.height = Math.round(canvas.clientHeight * devicePixelRatio);
    };
    size(); addEventListener('resize', size);
    $('start').hidden = true;
    player = await create(canvas, rom, colors, await load('save.sav'));
    // The game's code as WebAssembly (else the interpreter runs).
    try { await attachCode(wasm, player, code_module(rom)); } catch (e) { console.warn('code module:', e); }
    applySettings();
    const audio = await sound(player.audio_rate());
    let fast = false;
    addEventListener('keydown', (e) => {
      if (e.code === 'F1') { toggleSettings(); e.preventDefault(); return; }
      if (dialog.open) return;
      if (e.code === 'KeyV') { settings.view = player.next_view(); saveSettings(); return; }
      if (e.code === 'Tab') { fast = true; e.preventDefault(); return; }
      if (KEYS[e.code]) { held.add(e.code); e.preventDefault(); }
    });
    addEventListener('keyup', (e) => {
      if (e.code === 'Tab') fast = false;
      held.delete(e.code);
    });
    addEventListener('blur', () => { held.clear(); fast = false; });
    // Touch: the on-screen buttons (with the first touch, always or never, as chosen); the tilt
    // then comes from the device's orientation alone (the pointer tilts only with a mouse or a pen).
    const touch = new Map();
    const pressed = () => (settings.touch === 'off' ? 0
      : [...touch.values()].reduce((k, b) => k | Number(b.dataset.k), 0));
    addEventListener('pointerdown', (e) => {
      if (e.pointerType === 'touch' && !touchSeen) { touchSeen = true; applySettings(); }
    });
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
    let menuHeld = false;
    let touchMenuHeld = false;
    const keys = () => {
      let k = pressed();
      // The on-screen Start and Select together: the settings (as in the window).
      const both = (1 << 12) | (1 << 13);
      if ((k & both) === both) {
        if (!touchMenuHeld) { touchMenuHeld = true; toggleSettings(); }
        return 0;
      }
      touchMenuHeld = false;
      for (const c of held) k |= KEYS[c];
      let padFast = false;
      for (const p of navigator.getGamepads ? navigator.getGamepads() : []) {
        if (!p) continue;
        const b = (i) => p.buttons[i] && p.buttons[i].pressed;
        const ax = (i) => p.axes[i] || 0;
        // Back and Start together: the settings (as in the window).
        if (b(8) && b(9)) { if (!menuHeld) { menuHeld = true; toggleSettings(); } return 0; }
        if (b(12) || ax(1) < -0.5) k |= 1 << 11; if (b(13) || ax(1) > 0.5) k |= 1 << 10;
        if (b(14) || ax(0) < -0.5) k |= 1 << 9; if (b(15) || ax(0) > 0.5) k |= 1 << 8;
        if (ax(3) < -0.5) k |= 1 << 6; if (ax(3) > 0.5) k |= 1 << 15;
        if (ax(2) < -0.5) k |= 1 << 14; if (ax(2) > 0.5) k |= 1 << 7;
        if (b(1)) k |= 1 << 2; if (b(0)) k |= 1 << 3; if (b(4)) k |= 1 << 5; if (b(5)) k |= 1 << 4;
        if (b(9)) k |= 1 << 12; if (b(8)) k |= 1 << 13;
        if (b(7)) padFast = true;
      }
      menuHeld = false;
      return [k, padFast];
    };
    let last = performance.now(), acc = 0, saveAt = 0, pendingSave = null;
    // show_fps: the game's frames and the animation frames (the display's rate) a second.
    const fps = { frames: 0, shown: 0, since: last };
    const run = (k, withSound) => {
      player.frame(k);
      fps.frames++;
      const a = player.audio();
      if (audio && withSound && a.length) {
        const v = settings.volume / 100 / 32768;
        const f = new Float32Array(a.length);
        for (let j = 0; j < a.length; j++) f[j] = a[j] * v;
        audio.node.port.postMessage(f, [f.buffer]);
      }
      const s = player.save();
      if (s) { saveAt = performance.now() + 1000; pendingSave = s; }
    };
    const loop = (now) => {
      const dt = Math.min(now - last, 100); last = now;
      const input = keys();
      if (dialog.open || !Array.isArray(input)) {
        // The game waits while the settings are open.
        acc = 0;
      } else {
        const [k, padFast] = input;
        if (settings.fast_forward && (fast || padFast)) {
          // Fast forward: several frames per picture, without their sound.
          for (let i = 0; i < 8; i++) run(k, false);
          acc = 0;
        } else {
          acc += dt;
          while (acc >= 20) { acc -= 20; run(k, true); }
        }
      }
      if (pendingSave && now >= saveAt) { store('save.sav', pendingSave); pendingSave = null; }
      let tx = tilt.x, ty = tilt.y;
      if (tilt.pointer) {
        const r = canvas.getBoundingClientRect();
        tx = ((tilt.pointer.clientX - r.left) / r.width) * 2 - 1;
        ty = ((tilt.pointer.clientY - r.top) / r.height) * 2 - 1;
      }
      player.render(canvas.width, canvas.height, tx, ty);
      fps.shown++;
      if (now - fps.since >= 500) {
        const s = (now - fps.since) / 1000;
        if (settings.show_fps) $('fps').textContent = `${Math.round(fps.frames / s)} FPS ${Math.round(fps.shown / s)} HZ`;
        fps.frames = 0; fps.shown = 0; fps.since = now;
      }
      requestAnimationFrame(loop);
    };
    addEventListener('pointerdown', () => audio && audio.ctx.resume(), { once: true });
    if (audio) audio.ctx.resume();
    requestAnimationFrame(loop);
  } catch (e) {
    console.error(e); alert(`Could not start: ${e.message || e}`);
    $('go').disabled = false; $('start').hidden = false;
  }
};
