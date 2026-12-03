// SPDX-License-Identifier: MIT
// The start page: the dump (checked, kept in the browser's storage, OPFS), the colour pack (the
// pinned one fetched from its home and checked, or the player's own), and one button per system of
// platforms.json: a package made in a worker (rc-web: rc-convert and Cranelift as WebAssembly)
// from a template of this site (templates/template-<system>.zip), or the game played in this
// browser (play.html). Nothing leaves the browser.
import init, { identify, colorpack, is_colorpack } from './pkg/vbwarioland_web.js';

const $ = (id) => document.getElementById(id);
const NAMES = {
  windows: 'Windows', 'windows-arm64': 'Windows (ARM64)', linux: 'Linux', 'linux-arm64': 'Linux (ARM64)',
  macos: 'macOS', android: 'Android', ios: 'iOS (for sideloading)', web: 'Play in this browser',
};
const status = (m) => { $('status').textContent = m; };

// ---- storage (OPFS) and the settings the player page shares ----
async function load(name) {
  try {
    const d = await navigator.storage.getDirectory();
    return new Uint8Array(await (await (await d.getFileHandle(name)).getFile()).arrayBuffer());
  } catch { return null; }
}
async function store(name, bytes) {
  const d = await navigator.storage.getDirectory();
  const w = await (await d.getFileHandle(name, { create: true })).createWritable();
  await w.write(bytes); await w.close();
}
async function sha256(bytes) {
  const d = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  return [...d].map((b) => b.toString(16).padStart(2, '0')).join('');
}
const SETTINGS = 'vbwarioland.settings';
const settings = (() => { try { return JSON.parse(localStorage.getItem(SETTINGS) || '{}'); } catch { return {}; } })();

await init();
const pack = JSON.parse(colorpack());
$('pack-source').href = pack.source;
$('pack-license').textContent = pack.license;
$('color').checked = !!settings.color;
$('color').onchange = () => {
  settings.color = $('color').checked;
  localStorage.setItem(SETTINGS, JSON.stringify(settings));
};

let rom = await load('rom.vb');
let ownPack = await load('colorpack.vbcp');
const buttons = [];
function ready() {
  $('rom-state').textContent = rom ? `✓ ${identify(rom)}` : '';
  $('pack-state').textContent = ownPack ? '✓ stored' : '';
  for (const b of buttons) b.disabled = !rom;
}
$('rom').onchange = async (e) => {
  const b = new Uint8Array(await e.target.files[0].arrayBuffer());
  if (!identify(b)) {
    $('rom-state').textContent = '✗ not the supported dump (see docs/TARGETS.md)';
    return;
  }
  rom = b; await store('rom.vb', b); ready();
};
$('pack').onchange = async (e) => {
  const b = new Uint8Array(await e.target.files[0].arrayBuffer());
  if (!is_colorpack(b)) { $('pack-state').textContent = '✗ not a colour pack'; return; }
  ownPack = b; await store('colorpack.vbcp', b);
  $('color').checked = true; $('color').onchange(); ready();
};

/// The colour pack, if colour is chosen: the player's own, else the pinned one fetched and checked.
async function getPack() {
  if (!$('color').checked) return new Uint8Array(0);
  if (ownPack) return ownPack;
  status('Fetching the colour pack…');
  const r = await fetch(pack.url);
  if (!r.ok) throw new Error(`colour pack: HTTP ${r.status}`);
  const b = new Uint8Array(await r.arrayBuffer());
  if (await sha256(b) !== pack.sha256 || !is_colorpack(b)) throw new Error('colour pack: not the pinned file');
  ownPack = b; await store('colorpack.vbcp', b);
  return b;
}

// ---- the converter in a worker: making the code takes a few seconds ----
const worker = new Worker(new URL('worker.js', import.meta.url), { type: 'module' });
let next = 0;
const waiting = new Map();
worker.onmessage = (e) => {
  const { id, ok, data, name, error } = e.data;
  const w = waiting.get(id);
  waiting.delete(id);
  if (ok) w.resolve({ data, name }); else w.reject(new Error(error));
};
const call = (msg) => new Promise((resolve, reject) => {
  const id = next++;
  waiting.set(id, { resolve, reject });
  worker.postMessage({ id, ...msg });
});

async function convert(system) {
  status(`Fetching the ${NAMES[system]} template…`);
  const res = await fetch(`templates/template-${system}.zip`);
  if (!res.ok) throw new Error(`no template for ${NAMES[system]} on this site yet`);
  const template = new Uint8Array(await res.arrayBuffer());
  const colors = await getPack();
  status(`Making the package for ${NAMES[system]} (the game's code for your machine)…`);
  const t0 = performance.now();
  const { data, name } = await call({ op: 'convert', template, rom, pack: colors });
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([data]));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 60000);
  status(`${name}: ${(data.length / 1048576).toFixed(1)} MB, made in ${((performance.now() - t0) / 1000).toFixed(1)} s.`);
}

async function play() {
  // The pack is fetched and stored here, so the player page finds it.
  await getPack();
  if (navigator.storage.persist) navigator.storage.persist();
  location.href = 'play.html';
}

const platforms = await (await fetch('platforms.json')).json();
const box = $('systems');
for (const [system, on] of Object.entries(platforms)) {
  if (!on || !NAMES[system]) continue;
  const b = document.createElement('button');
  b.textContent = NAMES[system];
  if (system === 'web') b.classList.add('secondary');
  b.onclick = async () => {
    for (const x of buttons) x.disabled = true;
    try {
      if (system === 'web') await play(); else await convert(system);
    } catch (err) { status(`✘ ${err.message}`); }
    ready();
  };
  buttons.push(b);
  box.append(b);
}
ready();
