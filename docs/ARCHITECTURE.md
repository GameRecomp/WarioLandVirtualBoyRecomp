# Architecture

<p align="center"><img src="../tools/icons/vbwarioland.svg" width="64" height="64" alt=""></p>

## Overview

```
 your cartridge dump        recompiler (Rust, recomp/)                       build (cargo, Rust only)
 ───────────────────        ───────────────────────────────────              ─────────────────────────────
 Wario Land.vb ──► identify ─► discover ───────► lift ──────► emit Rust ──►  generated/vbwarioland/*.rs
  (orig/, yours)  rc-manifest  rc-discover       rc-v810      rc-emit-rust     + runtime/ hw/ render/
                  rc-vb          ▲      ▲                                      + platform/ games/vbwarioland/
                                 │      └── seeds.txt (recomp seeds, committed: addresses only)    │
                                 └── run traces (traces/, from the interpreter, local only)        ▼
                games/vbwarioland/game.toml (hashes, colour pack URL, seeds file)     native program
                                                                                       (SDL3 I/O + wgpu)
 colour pack:  recomp colorpack fetch ─► orig/*.vbcp ─► rc-colorpack ─► the VIP's layers in colour

 players (no compiler):  dump ─► recomp convert ─► shell template + dump + colour pack (a zip per system)
                         dump ─► web page ─► vbwarioland-web (one WebAssembly module) ─► canvas
```

The recompiler runs **ahead of time**: it finds the code in the pinned cartridge image and turns it into Rust,
which the shell links against the runtime (CPU state, memory map, scheduler, interrupts, dispatcher,
interpreter), the hardware (VIP, VSU, timer, game pad), the renderer (wgpu) and the platform (SDL3). At run
time the game reads its graphics, levels and music from the player's own ROM image. Nothing of the game is in
this repository.

The **interpreter** is the reference and the fallback: it runs whatever has not been lifted, and lifted and
interpreted runs must give identical frame hashes. Packages and the browser run the interpreter until the
converter makes native code without a compiler (`rc-emit-native`, `rc-emit-wasm`, M7/M8); it is fast enough
(about 250 frames a second natively, 230 in Firefox, against the game's 50).

This follows WarioLand3Recomp (`../WarioLand3Recomp`) and through it TechnoMageRecomp. What differs:

| WarioLand3Recomp | WarioLandVirtualBoyRecomp | Why |
|------------------|---------------------------|-----|
| SM83 Game Boy Color cartridge | V810 Virtual Boy cartridge | the game |
| `rc-gb`, `rc-sm83` | `rc-vb`, `rc-v810` | another CPU and header |
| functions by (ROM bank, address) | code by ROM offset | no banks; ROM mirrored over its area |
| lifted `call` a host call with a return check | every call and return goes through the dispatcher | no guest frames on the host stack: a frame always returns cleanly (no JSPI in the browser) |
| SDL3 draws | **SDL3 for I/O only, wgpu draws** | the 3D effect as layers (RENDERING.md) |
| the PPU's picture | **the VIP's worlds as layers**, the frame buffers the reference | depth on any screen: per eye, anaglyph, tilt |
| tile packs of our own format | **VBoyColor's colour packs**, fetched | colour painted by others; not ours to ship |
| a runtime module with JSPI and a 2D canvas | one wasm-bindgen module with the same renderer | one renderer everywhere |

## Crates

| Crate | Path | State | Job |
|-------|------|-------|-----|
| `rc-vb` | `recomp/crates/rc-vb` | done | Cartridge images: header (Shift-JIS title), vectors, mirroring, CRC-32. |
| `rc-manifest` | `recomp/crates/rc-manifest` | done | `games/<id>/game.toml`: the dumps by hash and header facts, the colour packs by URL and hash, seeds (and `seeds.txt`). |
| `rc-colorpack` | `colorpack` | tiles | VBoyColor's `.vbcp`, read clean-room: tile records, the ROM record, the tile key. |
| `rc-v810` | `recomp/crates/rc-v810` | done | The V810/NVC decoder: every format and sub-opcode, control flow, disassembly; `Op::index` for the executor. |
| `rc-discover` | `recomp/crates/rc-discover` | done | The code map from traces and recursive descent; the run trace format. |
| `rc-emit-rust` | `recomp/crates/rc-emit-rust` | done | The code map as Rust: functions, blocks, shards, the dispatch table. |
| `rc-ir`, `rc-emit-native`, `rc-emit-wasm`, `rc-web` | `recomp/crates/` | stubs | Cranelift and WebAssembly back ends and the converter page (M7, M8). |
| `rc-convert` | `recomp/crates/rc-convert` | zips | Packages: the shell template with the dump and the colour pack (a stored zip of our own). |
| `rc-cli` | `recomp/crates/rc-cli` | done | `recomp`: identify, info, colorpack, discover, seeds, lift, convert, disasm. |
| `rc-abi` | `runtime/abi` | done | The CPU state with fixed offsets, PSW bits, the integer operations with their flags. |
| `rc-runtime` | `runtime` | done | The machine: memory map, scheduler, exceptions and interrupts, the interpreter and executor, the dispatcher for lifted code, waiting loops skipped (`idle`), native code blobs loaded and called (`native`). |
| `rc-hw` | `hw` | done | VIP (drawing, display, layers), VSU, timer, game pad, colours from a pack, the scene. |
| `rc-render` | `render` | done | The wgpu renderer: layers, views, tilt; a test scene. |
| `rc-platform` | `platform` | done | SDL3 window and I/O; the picture by `screen` (a wgpu surface, or on the Switch SDL's renderer); tilt, touch buttons, settings, offscreen rendering, PNG, the null host; `horizon` (the Switch's start, its user directory, what std asks of its C library). |
| `vbwarioland` | `games/vbwarioland` | done | The shell; `lifted/shard00..07` hold the generated code when there is some. |
| `vbwarioland-web` | `games/vbwarioland-web` | done | The browser player (wasm-bindgen). |
| `rc-web` | `recomp/crates/rc-web` | done | The converter for the browser page (plain WebAssembly exports, run in a worker). |
| `rc-emit-wasm` | `recomp/crates/rc-emit-wasm` | done | The code as a WebAssembly module for the browser player, made on the page. |
| `rc-emit-native` | `recomp/crates/rc-emit-native` | done | Native code with Cranelift: blobs the converter makes and packages carry. |
| `vbwarioland-save` | `games/vbwarioland-save` | done | `vbwlsave`, the save editor (SAVES.md). |

## Pipeline (recomp/)

| Stage | Crate | Job |
|-------|-------|-----|
| identify | `rc-manifest`, `rc-vb` | Match bytes by size and SHA-256 against the manifests; check the header against what the manifest records. Colour packs likewise. |
| discover | `rc-discover` | Code is keyed by **ROM offset** (the CPU sees the image mirrored; the game runs in the `0xFFF…` mirror). Executed addresses from the traces first, then recursive descent from the reset vector, interrupt entries, seeds and call targets, following branches, jumps and the traced targets of `JMP [reg]`; `HALT` and `TRAP` continue after themselves. Overlaps and illegal opcodes are reported with where the path came from. The result: instructions, block starts, entries, jump tables. |
| seeds | `rc-cli` (`recomp seeds`) | The fewest roots (traced jump-table targets and interrupt entries, then whatever is still missing) with which the discovery finds the traced code **without traces**, written to `games/vbwarioland/seeds.txt`. The converter has no traces. |
| lift, emit | `rc-emit-rust` | Blocks are grouped into functions: each entry owns the blocks it reaches by falling through, branching, jumping, through jump tables and past its calls. A function is `loop { match pc & mask }` over its blocks; each instruction is `m.exec_op::<K>(pc, Insn { … })`, the runtime's own executor for that kind with the instruction as a constant, followed by `if m.need_service() && m.service() { return; }`. Functions are spread over eight shard files balanced by size; `table.rs` maps every block start to its function. Deterministic. |
| convert | `rc-convert` | Templates (`recomp template`) and packages from them: a zip (Windows), an AppImage (Linux), a signed APK (Android); `data/` holds the dump, the colour pack and the native code (`code-<target>.bin`). macOS's app bundle (a zip) and iOS's IPA too. |

## Runtime model (runtime/, crates `rc-runtime` and `rc-abi`)

- **State**: `rc_abi::Cpu`, `repr(C)` with fixed offsets: `r0..r31`, `pc`, the system registers (PSW, EIPC,
  EIPSW, FEPC, FEPSW, ECR, ADTRE, CHCW, TKCW, PIR, and the NVC's registers 29 and 31), the cycle counter
  (20 MHz). `Cpu::deadline` is reserved for the code-generating back ends; the machine keeps the next event in
  `Machine::next_event`.
- **Memory**: the bus decodes 27 bits: VIP (`0x00`), VSU (`0x01`), hardware control (`0x02`, registers four
  bytes apart, mirrored every `0x40`), cartridge expansion (`0x04`, nothing), WRAM (`0x05`, 64 KiB), cartridge
  RAM (`0x06`, 64 KiB kept and saved), cartridge ROM (`0x07`, mirrored); everything mirrors above. A word
  access is two halfword accesses; the VSU and the control registers take the low byte of wider writes; byte
  writes to VIP registers follow the hardware's quirk.
- **Executor**: `Machine::exec_op::<K>(pc, insn)` is the one place an instruction's semantics live (generic
  over the kind `K = Op::index`), with the documented cycle counts and the load and store timing. The
  interpreter (`Machine::step`) fetches, decodes, optionally traces, and dispatches to it; lifted code calls it
  with constants.
- **Time**: the hardware is caught up (`Machine::sync`) when the CPU's cycles reach `next_event` (the VIP's
  next event, the timer's next zero, the end of a pad read) and before every access to a hardware register
  that needs it (the control registers, the VSU). VIP reads need no catch-up: its state changes only at
  events.
- **Interrupts and exceptions**: checked only where acceptance can change: after a catch-up, after writes to
  hardware registers and after PSW changes (`irq_check`) — exactly as checking after every instruction.
  Regular, duplexed and fatal exceptions as documented; `HALT` waits for the next event.
- **Dispatcher** (`lifted.rs`): `run_frame` runs until the VIP finishes a display frame. At each step it looks
  the `pc` up in a table by ROM halfword; a block start runs its lifted function, anything else (RAM, the middle
  of a block after an interrupt) one interpreted instruction. Lifted code does the runtime's service itself
  (`Machine::service`) and returns only when control changes (an interrupt, the frame's end, `HALT`) or leaves
  its blocks. Guest calls never nest on the host stack.
- **Frames**: after `run_frame` the shell takes the scene (`Machine::scene`), the sound (`take_audio`) and
  gives them to the host, which shows them, returns the buttons and paces.
- **Interrupt peeks** (`machine::IrqPeek`): lifted and native code reach WRAM without the runtime, but every
  back end leaves interrupts to it; a game module that wants to see requests the game leaves for an
  interrupt handler (the rumble: the sound driver's effect requests) names the level and WRAM bytes, and
  the runtime notes them as the interrupt is taken. The shell rumbles from them (`Host::rumble`).
- **Rewind** (`rewind::History`, with the setting `rewind`): before every frame, its buttons set, the shell
  keeps the machine's state (`Machine::state`: the CPU, the VIP's registers and timing (`VipState`, made by
  `rc_hw::state_of!`), the VSU with its notes' decoder, the timer, the pad) and its memory
  (`Machine::memory`: VRAM but the frame buffers, WRAM, cartridge RAM), the newest whole and each older one
  as the XOR with the next newer, equal runs left out. While `Input::rewind` is held, each frame drops the
  newest state, puts back the one two before the frame shown (`Machine::set_state`: the characters'
  colours looked at again, the waiting loop forgotten) and runs two frames: the first draws the picture
  (the VIP draws at a frame's start what the next frame shows), the second shows it. Silent, no rumble or
  saving meanwhile.
- **Saves**: cartridge RAM goes to `<user dir>/VBWarioLand.json` (`vbwlsave::json`) a second after the game
  last wrote it and at the end, written beside and renamed (headless runs only with `RC_USER_DIR`); a raw
  `VBWarioLand.sav` is read when there is no JSON. The layout is in SAVES.md, `vbwlsave` edits both.

## Hardware (hw/, crate `rc-hw`)

| Module | Job |
|--------|-----|
| `vip` | The drawing process (worlds 31 to 0: normal, H-bias, affine, object groups), the frame buffers, the display timeline, brightness, palettes, the registers and interrupts. Each world is drawn into an image of its own that is composited into the frame buffer and kept as a layer (RENDERING.md); with the options a game module sets, wider views (`Vip::wide`), letters for the outline font (`Vip::text`) and smooth motion (`Vip::motion`: a margin around each window, where each quad was a frame before). |
| `scene` | The VIP's output: layer quads over an atlas, with parallax and motion, and the letters to draw from the font; `compose`, an eye's picture from them (the reference). |
| `colors` | A colour pack's colours (tiles, contexts, markers, auto pixels), looked up per character when its bytes change; the colours by depth and palette where it paints nothing. |
| `text` | Glyph tables (letters by the keys and flips of their characters) and the glyphs the scene gives. |
| `vsu` | Five wave channels and noise with interval, envelope, sweep and modulation; the mixer and the high-pass filter; 41 667 samples a second. |
| `timer` | The 16-bit timer at 20 or 100 µs, its zero status and interrupt request; when it next reaches zero. |
| `pad` | The game pad's hardware read (512 µs) and its key interrupt; the software read only latches the buttons **(open: clocked bit by bit)**. |

The VIP's timeline per 20 ms display frame: frame clock high and `FRAMESTART` at 0 ms; at a game frame's start
(every `FRMCYC + 1` display frames, when drawing is on) `GAMESTART`, and the whole frame is drawn at once into the
pair not on display while the status follows the hardware (28 row groups of 100 µs, `SBHIT`, `XPEND` at
2.8 ms); the left picture 3–8 ms (`LFBEND`), the clock low at 10 ms, the right picture 13–18 ms (`RFBEND`, the
frame is handed to the host). Wait control and the link port are registers only.

## Renderer (render/, crate `rc-render`)

wgpu with no window of its own (RENDERING.md): `Renderer::prepare` takes a scene (the atlas rows in use, the
quads, the glyphs), `Renderer::draw` draws it in a `View` with a `Camera` into a target, smoothed by OmniScale
(`smooth`), a frame behind by `behind` (smooth motion), the glyphs from the built-in outline font
(`glyphs`, rasterized per size with ab_glyph). Natively the target is the SDL window's surface or an
offscreen texture (`rc_platform::offscreen`); in the browser a canvas. Tests render on a real adapter: both
eyes against `scene::compose`, a wider view, smoothing, the glyphs at any size, a frame behind.

## Platform (platform/, crate `rc-platform`)

A small API between the shell and the host; nothing above it names SDL.

- `Host::frame(scene) -> Input` and `Host::audio(samples)`; `Options` (scale, full screen, integer scaling,
  view, depth, volume).
- **`sdl`**: SDL3 for the window, events, keyboard, gamepads (and their gyros), the device's gyros, the mouse,
  the audio stream (its rate nudged by the queue) and the user directory; the wgpu surface made from SDL's
  native handles (`handles.rs`: X11, Wayland, Win32, a Metal view on macOS and iOS, the `ANativeWindow` on
  Android); presentation with the display (FIFO) while a game frame lasts 20 ms.
- **`tilt`**: the camera's tilt from gyro speeds (integrated, settling to the centre) or the pointer.
- **`touch`**: the on-screen buttons: their layout by window size, fingers to buttons (the left pad with
  diagonals), the circles the renderer draws over the picture.
- **`settings`**: `WarioLandVirtualBoyRecomp.cfg` in the user directory.
- **`offscreen`**, **`png`**: the renderer's picture without a window, and a PNG writer (screenshots).
- **`null`**: no window, for scripted runs, tests and benchmarks.
- SDL3 is linked from the system in development and built from source, statically, for CI and the templates
  (`sdl-static`). On Android SDL's `SDLActivity` will host the shell's `libmain.so`; on iOS SDL's UIKit backend.

## Browser (games/vbwarioland-web, web/)

One WebAssembly module built with wasm-bindgen holds the runtime, the hardware and the renderer (wgpu on
WebGPU, else WebGL2, on a canvas). It exports `create(canvas, rom, colorpack, save)` and a `Player` with
`frame(keys, back)` (one 20 ms display frame, or one back with `set_rewind`), `rumble()`, `render(width, height, tiltX, tiltY)`, `audio()`, `save()` and the
view and depth; `identify`, `colorpack()` (the pinned pack's URL and hash) and `is_colorpack`; and `Emu`, the
game without a picture, for tests. `web/index.html` and `web/app.js` are the start page (the dump, the colour
pack, a package for every system of `platforms.json` through `rc-web` in a worker, or play here),
`web/play.html` and `web/player.js` the player (web/README.md). Generated code cannot be shipped on a public
page, so the player makes the game's code with `rc-emit-wasm` in the browser from the player's dump.

## Games (games/vbwarioland/)

| File | Purpose |
|------|---------|
| `game.toml` | Manifest: the dump (size, hashes, header facts), the colour pack (URL, size, hash, license), discovery seeds and the seeds file. |
| `seeds.txt` | Block starts the traces add, addresses only (`recomp seeds`). |
| `assets/glyphs.txt` | The glyph table of the game's simple text (the status bar's and the save points' digits), by character keys. |
| `src/wide.rs`, `src/rumble.rs` | The wider view's knowledge of the levels (their layers, the objects' limits) and the rumble read from the game's sound effects; shared with the browser's crate. |
| `Cargo.toml`, `build.rs`, `src/main.rs` | The shell: arguments and settings, finding and checking the dump and the colour pack, the lifted code when built in, saves, the window, scripted runs and the debugging options (DEVELOPMENT.md). `build.rs` includes `generated/` when it exists and warns when the manifest changed since the lift. |
| `lifted/shard00..07` | The shard crates; each includes its `generated/vbwarioland/shard_NN.rs` when it exists, else is empty. |

## Generated and local files (git-ignored)

- `generated/vbwarioland/`: `shard_00.rs` … `shard_07.rs`, `table.rs`, `lift-inputs.txt`. Derived from the
  game's code: **never committed**, never uploaded.
- `traces/`: run traces, recorded sessions and their frame hashes (addresses the game ran, the player's input).
- `orig/`: the dump and the colour pack.
- `target/`: build output, also `target/web-test/` and templates.

## Repository layout

```
.github/workflows/      ci.yml (audit, fmt/clippy/test on three systems, wasm, the colour pack's URL),
                        templates.yml (every shell template, the converter per desktop system),
                        pages.yml (the browser site) and release.yml, both calling templates.yml
Cargo.toml              the workspace
colorpack/              VBoyColor's .vbcp, read clean-room (rc-colorpack)
docs/                   PLAN, ARCHITECTURE, RENDERING, DEVELOPMENT, TARGETS, RESEARCH
games/vbwarioland/      game.toml, seeds.txt, the shell, the lifted-code shards
games/vbwarioland-web/  the browser player
games/vbwarioland-save/ the save editor (vbwlsave)
hw/                     VIP, VSU, timer, pad, colours, the scene (rc-hw)
platform/               SDL3 I/O, the wgpu surface, tilt, touch, settings, offscreen, null (rc-platform)
recomp/crates/          the recompiler and the `recomp` CLI
render/                 the wgpu renderer (rc-render)
runtime/                machine, interpreter, dispatcher, idle (rc-runtime); runtime/abi/ (rc-abi)
tools/                  audit.sh, hooks/, build-web, web-test/
web/                    the browser page
orig/ generated/ traces/   yours and local (git-ignored)
```
