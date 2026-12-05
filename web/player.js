// SPDX-License-Identifier: MIT
// The browser player (docs/PLAN.md, M8): the dump, the colour pack and the save from the browser's
// storage (OPFS, put there by the start page), the game's code as WebAssembly, the game at 50 Hz,
// drawn at the display's rate with the tilt, the sound, and the settings (remembered by the browser,
// the original unless chosen otherwise). The module `pkg/vbwarioland_web.js` is the runtime, the
// hardware and the renderer (tools/build-web).
import init, { create, identify, code_module, import_save, teleports } from './pkg/vbwarioland_web.js';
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
const DEFAULTS = { view: '2d', aspect: 'original', depth: 1.5, palette: 'color', volume: 100, touch: 'auto', fast_forward: true, show_fps: false, smooth: true, font: true, interpolate: true, developer: false, music: 'instruments', flicker: 'blend', rumble: true, rewind: false };
const settings = { ...DEFAULTS };
let stored = {};
try { stored = JSON.parse(localStorage.getItem(SETTINGS) || '{}'); } catch { /* the defaults */ }
// Settings of before: colour on or off, the views' old names.
if (stored.color !== undefined && stored.palette === undefined) stored.palette = stored.color ? 'color' : 'red';
delete stored.color;
if (stored.view) {
  stored.view = { left: '2d', right: '2d', 'side-by-side': 'cardboard', 'cross-eyed': 'cardboard', layers: '3d' }[stored.view]
    || stored.view;
}
Object.assign(settings, stored);
const saveSettings = () => localStorage.setItem(SETTINGS, JSON.stringify(settings));
const dialog = $('settings');
const form = dialog.querySelector('form');
let player = null;
let loadedPalette = null;
let touchSeen = false;
function applySettings() {
  if (player) {
    if (!player.set_view(settings.view)) settings.view = player.view();
    if (!player.set_aspect(settings.aspect)) settings.aspect = 'original';
    player.set_depth(Number(settings.depth));
    player.set_smooth(!!settings.smooth);
    player.set_font(!!settings.font);
    player.set_interpolate(!!settings.interpolate);
    player.set_blend_flicker(settings.flicker === 'blend');
    player.set_rewind(!!settings.rewind);
    player.set_gray(settings.palette === 'gray');
    // Colour and the others differ in what the game draws with: the page starts again.
    if (loadedPalette && (loadedPalette === 'color') !== (settings.palette === 'color')) {
      saveSettings(); location.reload();
    }
    try { player.set_instruments(settings.music === 'instruments'); } catch (e) { console.warn('music:', e); }
  }
  $('touch').hidden = settings.touch === 'off' || (settings.touch === 'auto' && !touchSeen);
  $('rewind-touch').hidden = !settings.rewind;
  $('fps').hidden = !settings.show_fps;
  $('dev').hidden = !settings.developer;
}
// The developer tools: the coins and the lives of the game being played, set at once.
for (const what of ['coins', 'lives']) {
  $(`dev-${what}-set`).onclick = () => {
    if (!player) { $('dev-state').textContent = 'Start the game first.'; return; }
    try {
      player.dev_edit(what, Number($(`dev-${what}`).value));
      $('dev-state').textContent = `${what} set.`;
    } catch (e) { $('dev-state').textContent = String(e); }
  };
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

// The module, loading while the page sets up (the save's import waits for it).
const ready = init();

// ---- the buttons and the line of keys: hidden (with the pointer) after a few seconds without the
// mouse moving; shown again by moving it, or by a tap outside the touch buttons ----
const IDLE_MS = 3000;
let idleTimer = 0;
function wake() {
  document.body.classList.remove('idle');
  clearTimeout(idleTimer);
  idleTimer = setTimeout(() => document.body.classList.add('idle'), IDLE_MS);
}
addEventListener('mousemove', wake);
addEventListener('pointerdown', (e) => {
  if (e.pointerType === 'mouse' || !(e.target instanceof Element && e.target.closest('#touch b'))) wake();
});
wake();

// ---- sound: the button turns it off and on (kept in the browser) ----
const MUTED = 'vbwarioland.muted';
let muted = localStorage.getItem(MUTED) === '1';
let audio = null;
const showSound = () => { $('sound').textContent = `Sound: ${muted ? 'off' : 'on'}`; };
$('sound').onclick = async () => {
  muted = !muted;
  localStorage.setItem(MUTED, muted ? '1' : '0');
  showSound();
  if (audio) { if (muted) await audio.ctx.suspend(); else await audio.ctx.resume(); }
};
showSound();

// ---- the save as a file: exported as the JSON save; imported from the JSON save or another
// program's raw cartridge RAM (.sav), which then replaces the browser's and starts the game again ----
let replaced = false;
const SAVE = 'VBWarioLand.json';
$('save-file').onclick = () => { $('save-menu').hidden = !$('save-menu').hidden; };
$('save-export').onclick = async () => {
  $('save-menu').hidden = true;
  const data = player ? player.save_json(Date.now() / 1000) : await load(SAVE);
  if (!data || !data.length) { alert('There is no save to export yet.'); return; }
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([data], { type: 'application/json' }));
  a.download = SAVE;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 10000);
};
$('save-import').onclick = () => { $('save-menu').hidden = true; $('save-input').value = ''; $('save-input').click(); };
$('save-input').onchange = async () => {
  const f = $('save-input').files[0];
  if (!f) return;
  let json;
  try {
    await ready;
    json = import_save(new Uint8Array(await f.arrayBuffer()), Date.now() / 1000);
  } catch (e) {
    alert(`"${f.name}" is no Virtual Boy Wario Land save (${e}).`);
    return;
  }
  if (!confirm(`Replace the save in this browser with "${f.name}"? The game starts again.`)) return;
  replaced = true; // the running game keeps no more over it
  await store(SAVE, json);
  location.reload();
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
const wasm = await ready;
for (const [room, name] of JSON.parse(teleports())) {
  const o = document.createElement('option');
  o.value = room; o.textContent = name.toLowerCase().replace(/^./, (c) => c.toUpperCase());
  $('dev-room').append(o);
}
$('dev-teleport').onclick = () => {
  if (!player) { $('dev-state').textContent = 'Start the game first.'; return; }
  try {
    player.teleport(Number($('dev-room').value));
    $('dev-state').textContent = `In ${$('dev-room').selectedOptions[0].textContent}.`;
  } catch (e) { $('dev-state').textContent = String(e); }
};
const rom = await load('rom.vb');
if (!rom || !identify(rom)) {
  // Nothing stored yet: the start page picks the dump.
  location.replace('index.html');
  throw new Error('no dump stored');
}
$('start-state').textContent = identify(rom);

// ---- play: started by a click (sound and the orientation need one) ----
$('go').onclick = async () => {
  $('go').disabled = true;
  try {
    if (typeof DeviceOrientationEvent !== 'undefined' && DeviceOrientationEvent.requestPermission) {
      await DeviceOrientationEvent.requestPermission().catch(() => {});
    }
    addEventListener('deviceorientation', onOrientation);
    // The colour pack is loaded at the start: colour, or red and gray without it.
    const colors = settings.palette === 'color' ? await load('colorpack.vbcp') : null;
    loadedPalette = settings.palette;
    const canvas = $('screen');
    // The canvas in the screen's own pixels, as the browser lays it out: from the CSS size times
    // the pixel ratio (a fraction at 125 % or 150 %) it may be a pixel off, and the browser then
    // stretches the picture, doubling a row here and there.
    let devicePixels = null;
    try {
      new ResizeObserver((entries) => {
        const b = entries[0].devicePixelContentBoxSize;
        if (b && b[0]) devicePixels = [b[0].inlineSize, b[0].blockSize];
      }).observe(canvas, { box: 'device-pixel-content-box' });
    } catch { /* older browsers: the estimate below */ }
    const size = () => {
      const [w, h] = devicePixels
        || [Math.round(canvas.clientWidth * devicePixelRatio), Math.round(canvas.clientHeight * devicePixelRatio)];
      if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
    };
    size();
    $('start').hidden = true;
    // The JSON save, else the raw cartridge RAM an older page kept (read, never written again).
    const save = (await load(SAVE)) || (await load('save.sav'));
    try {
      player = await create(canvas, rom, colors, save);
    } catch (e) {
      throw new Error(String(e).includes('VBWarioLand.json')
        ? `${e}. Export it (Save file), mend it, and import it again.` : e);
    }
    // The game's code as WebAssembly (else the interpreter runs).
    try { await attachCode(wasm, player, code_module(rom)); } catch (e) { console.warn('code module:', e); }
    applySettings();
    audio = await sound(player.audio_rate());
    if (audio && muted) await audio.ctx.suspend();
    let fast = false;
    // Rewind (the setting): R, a gamepad's left trigger, the on-screen button below L.
    let rewindKey = false;
    addEventListener('keydown', (e) => {
      if (e.code === 'F1') { toggleSettings(); e.preventDefault(); return; }
      if (dialog.open) return;
      if (e.code === 'KeyV') { settings.view = player.next_view(); saveSettings(); return; }
      if (e.code === 'Tab') { fast = true; e.preventDefault(); return; }
      if (e.code === 'KeyR') { rewindKey = true; e.preventDefault(); return; }
      if (KEYS[e.code]) { held.add(e.code); e.preventDefault(); }
    });
    addEventListener('keyup', (e) => {
      if (e.code === 'Tab') fast = false;
      if (e.code === 'KeyR') rewindKey = false;
      held.delete(e.code);
    });
    addEventListener('blur', () => { held.clear(); fast = false; rewindKey = false; });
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
      let padFast = false, padRewind = false;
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
        if (b(6)) padRewind = true;
      }
      menuHeld = false;
      const touchRewind = [...touch.values()].some((b) => b.dataset.rewind !== undefined);
      return [k, padFast, rewindKey || padRewind || touchRewind];
    };
    // Rumble (the setting; the game says when): a gamepad's two motors where the browser offers
    // them, else the phone's vibration once the screen was touched.
    const rumble = ([strong, weak, ms]) => {
      let pads = 0;
      for (const p of navigator.getGamepads ? navigator.getGamepads() : []) {
        const v = p && p.vibrationActuator;
        if (!v || !v.playEffect) continue;
        v.playEffect('dual-rumble', { duration: ms, strongMagnitude: strong, weakMagnitude: weak }).catch(() => {});
        pads++;
      }
      if (!pads && touchSeen && navigator.vibrate) navigator.vibrate(ms);
    };
    let last = performance.now(), acc = 0, saveAt = 0, pendingSave = null;
    // show_fps: the game's frames and the animation frames (the display's rate) a second.
    const fps = { frames: 0, shown: 0, since: last };
    const run = (k, withSound, back) => {
      player.frame(k, back);
      if (back) window.vbRewound = (window.vbRewound || 0) + 1;
      const r = player.rumble();
      if (r.length && settings.rumble && withSound) rumble(r);
      fps.frames++;
      const a = player.audio();
      if (audio && withSound && !muted && a.length) {
        const v = settings.volume / 100 / 32768;
        const f = new Float32Array(a.length);
        for (let j = 0; j < a.length; j++) f[j] = a[j] * v;
        audio.node.port.postMessage(f, [f.buffer]);
      }
      const s = player.save(Date.now() / 1000);
      if (s && !replaced) { saveAt = performance.now() + 1000; pendingSave = s; }
    };
    const loop = (now) => {
      const dt = Math.min(now - last, 100); last = now;
      const input = keys();
      if (dialog.open || !Array.isArray(input)) {
        // The game waits while the settings are open.
        acc = 0;
      } else {
        const [k, padFast, rewindHeld] = input;
        const back = !!settings.rewind && rewindHeld;
        if (settings.fast_forward && (fast || padFast) && !back) {
          // Fast forward: several frames per picture, without their sound.
          for (let i = 0; i < 8; i++) run(k, false, false);
          acc = 0;
        } else {
          acc += dt;
          while (acc >= 20) { acc -= 20; run(k, true, back); }
        }
      }
      if (pendingSave && now >= saveAt && !replaced) { store(SAVE, pendingSave); pendingSave = null; }
      let tx = tilt.x, ty = tilt.y;
      if (tilt.pointer) {
        const r = canvas.getBoundingClientRect();
        tx = ((tilt.pointer.clientX - r.left) / r.width) * 2 - 1;
        ty = ((tilt.pointer.clientY - r.top) / r.height) * 2 - 1;
      }
      size();
      // Smooth motion: as far as the time has come between the frame before and the last one
      // (a frame behind); fast forward and the open settings show the frame as it is.
      const smoothNow = settings.interpolate && !dialog.open && acc > 0;
      player.set_behind(smoothNow ? 1 - Math.min(acc / 20, 1) : 0);
      player.render(canvas.width, canvas.height, tx, ty);
      fps.shown++;
      if (now - fps.since >= 500) {
        const s = (now - fps.since) / 1000;
        if (settings.show_fps) $('fps').textContent = `${Math.round(fps.frames / s)} FPS ${Math.round(fps.shown / s)} HZ`;
        fps.frames = 0; fps.shown = 0; fps.since = now;
      }
      requestAnimationFrame(loop);
    };
    addEventListener('pointerdown', () => audio && !muted && audio.ctx.resume(), { once: true });
    if (audio && !muted) audio.ctx.resume();
    requestAnimationFrame(loop);
  } catch (e) {
    console.error(e); alert(`Could not start: ${e.message || e}`);
    $('go').disabled = false; $('start').hidden = false;
  }
};
