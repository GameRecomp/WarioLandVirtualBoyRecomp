// SPDX-License-Identifier: MIT
// The converter page: the dump (picked here or stored by the player page), the colour pack (fetched
// from its pinned home and checked), a template of this site (templates/template-<system>.zip)
// and the converter in a worker (rc-web: rc-convert and Cranelift as WebAssembly) make the
// package, which the browser then saves. Nothing leaves the browser.
import init, { identify, colorpack, is_colorpack } from './pkg/vbwarioland_web.js';

const $ = (id) => document.getElementById(id);
const NAMES = {
  windows: 'Windows', 'windows-arm64': 'Windows (ARM)', linux: 'Linux', 'linux-arm64': 'Linux (ARM)',
  macos: 'macOS', android: 'Android', ios: 'iOS (for sideloading)',
};
const status = (m) => { $('status').textContent = m; };

async function load(name) {
  try {
    const d = await navigator.storage.getDirectory();
    return new Uint8Array(await (await (await d.getFileHandle(name)).getFile()).arrayBuffer());
  } catch { return null; }
}
async function sha256(bytes) {
  const d = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  return [...d].map((b) => b.toString(16).padStart(2, '0')).join('');
}

await init();
const pack = JSON.parse(colorpack());
$('pack-source').href = pack.source;
$('pack-license').textContent = pack.license;
let rom = await load('rom.vb');
const showRom = () => { $('rom-state').textContent = rom ? `✓ ${identify(rom)}` : ''; };
showRom();
$('rom').onchange = async (e) => {
  const b = new Uint8Array(await e.target.files[0].arrayBuffer());
  if (!identify(b)) { $('rom-state').textContent = '✗ not the supported dump (see TARGETS.md)'; return; }
  rom = b; showRom();
};

async function getPack() {
  if (!$('color').checked) return new Uint8Array(0);
  const stored = await load('colorpack.vbcp');
  if (stored) return stored;
  const r = await fetch(pack.url);
  if (!r.ok) throw new Error(`colour pack: HTTP ${r.status}`);
  const b = new Uint8Array(await r.arrayBuffer());
  if (await sha256(b) !== pack.sha256 || !is_colorpack(b)) throw new Error('colour pack: not the pinned file');
  return b;
}

// The converter runs in a worker: making the code takes a few seconds.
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
  if (!rom) { status('Pick your dump first.'); return; }
  try {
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
    status(`${name}: ${(data.length / 1048576).toFixed(1)} MB, made in ${((performance.now() - t0) / 1000).toFixed(1)} s.`);
  } catch (e) { status(`${e.message}`); }
}

const platforms = await (await fetch('platforms.json')).json();
for (const [system, on] of Object.entries(platforms)) {
  if (!on || !NAMES[system]) continue;
  const b = document.createElement('button');
  b.textContent = NAMES[system];
  b.onclick = () => convert(system);
  $('systems').append(b, ' ');
}
