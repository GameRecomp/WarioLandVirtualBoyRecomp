# Architecture

## Overview

```
 your cartridge dump         recompiler (Rust, recomp/)                     build (cargo, Rust only)
 ───────────────────         ───────────────────────────────────            ───────────────────────────────
 Wario Land.vb ──► identify ─► discover ─────► lift ────► emit Rust ───►   generated/vbwarioland/*.rs
  (orig/, yours)   rc-manifest  rc-discover    rc-v810    rc-emit-rust      + runtime/ + hw/ + render/
                   rc-vb          ▲                                         + platform/ + games/vbwarioland/
                                  └── run traces (traces/, from the interpreter)         │
                 games/vbwarioland/game.toml (hashes, colour pack URL, seeds)            ▼
                                                                            native program (SDL3 + wgpu)
 colour pack: recomp colorpack fetch ─► orig/*.vbcp ─► rc-colorpack ─► the VIP's layers in colour

 end users (no compiler):  dump ─► recomp convert ─► Cranelift (rc-emit-native) ─► shell template + code blob
                           dump ─► converter page ─► WebAssembly (rc-emit-wasm) ─► browser player
```

The recompiler runs **ahead of time**. It finds the code in the pinned cartridge image and turns every function
into native code. The program links that code against the runtime (CPU state, memory map, scheduler,
interrupts, dispatcher, interpreter), the hardware (VIP, VSU, timer, keypad), the renderer (wgpu) and the
platform (SDL3). At run time the game reads its graphics, levels and music from the player's own ROM image.
Nothing of the game is in this repository.

This follows WarioLand3Recomp (`../WarioLand3Recomp`) and through it TechnoMageRecomp. What differs:

| WarioLand3Recomp | WarioLandVirtualBoyRecomp | Why |
|------------------|---------------------------|-----|
| SM83 Game Boy Color cartridge | V810 Virtual Boy cartridge | the game |
| `rc-gb`, `rc-sm83` | `rc-vb`, `rc-v810` | another CPU and header |
| functions by (ROM bank, address) | functions by address | no banks; ROM mirrored over its area |
| SDL3 draws (renderer, streaming texture, tiles through `SDL_RenderGeometry`) | **SDL3 for I/O only, wgpu draws** | the 3D effect as layers (RENDERING.md) |
| the PPU's picture | **the VIP's worlds as layers**, the frame buffers the reference | depth on any screen: per eye, anaglyph, tilt |
| tile packs of our own format | **VBoyColor's colour packs**, fetched | colour painted by others; not ours to ship |
| a 2D canvas in the browser | the same wgpu renderer in the browser | one renderer everywhere |

## Pipeline (recomp/)

| Stage | Crate | Job |
|-------|-------|-----|
| identify | `rc-manifest`, `rc-vb` | Load `games/vbwarioland/game.toml`; match bytes by size and SHA-256; check the header against what the manifest records. Colour packs likewise. |
| discover | `rc-discover` | The code map: run traces first, then recursive descent from the vectors and the seeds; jump tables from traces and hints. Coverage report, `codemap.json`. |
| lift, emit | `rc-v810`, `rc-emit-rust` | Each decoded instruction as calls to `rc_abi` operations (the interpreter's, cycle for cycle); functions by entry, every block enterable, shard crates, the dispatch table. Deterministic. Later `rc-ir` with `rc-emit-native` (Cranelift, M7) and `rc-emit-wasm` (M8). |
| convert | `rc-convert`, `rc-web` (M7, M8) | Without a compiler: dump → identify → discover → Cranelift → shell template + code blob (+ the dump and the colour pack in `data/`), or WebAssembly into the browser's storage. |
| CLI | `rc-cli` (`recomp`) | `identify`, `info`, `colorpack fetch`, `colorpack info`; later `disasm`, `discover`, `lift`, `convert`, `template`. |

## Runtime model (runtime/, crates `rc-runtime` and `rc-abi`)

As WarioLand3Recomp, with the V810's state:

- **State**: `rc_abi::Cpu`, `repr(C)` with fixed offsets: `r0..r31`, `pc`, the system registers (PSW, EIPC,
  EIPSW, FEPC, FEPSW, ECR, ADTRE, CHCW, TKCW, PIR), the cycle counter and the next event's deadline.
- **Memory**: the 27-bit bus split into its areas; WRAM and ROM as plain host memory for direct access, the
  rest through handlers. Lifted code resolves constant addresses at lift time (M5).
- **Cycles and events**: lifted code counts cycles as the interpreter does and compares with the deadline;
  reaching it calls the service, which catches the VIP, VSU and timer up and takes a due interrupt.
- **Calls**: `JAL` is a host call with a return check, `JMP [r31]` a return; every block start is enterable;
  surprises go back to the dispatcher, which enters lifted code at `pc` or interprets.
- **Frames**: when the VIP finishes a frame the runtime hands its scene to the platform (`Host::frame`), which
  shows it, returns the buttons and paces. In the browser the same call suspends the WebAssembly stack (JSPI).
- **Host services**: files (the cartridge RAM), clock, settings (`RC_*`), logging: `std` natively, the
  player's imports in the browser.

## Hardware (hw/, crate `rc-hw`)

| Module | Job |
|--------|-----|
| `scene` | The VIP's output: layer quads over an atlas, with parallax; `compose`, an eye's picture from them (the reference). Done in M0. |
| `vip` (M1) | The drawing process (worlds, characters, background maps, H-bias, affine, objects), the frame buffers, the display process, brightness, palettes, the column table, its interrupts; records each world's picture into the scene. |
| `vsu` (M1) | Five wave channels and noise, envelopes, sweep and modulation. |
| `timer`, `keypad`, `wait` (M1) | The timer and its interrupt, the keypad's hardware read, wait control. |

## Renderer (render/, crate `rc-render`)

wgpu, no window of its own (RENDERING.md): `Renderer::prepare` takes a scene (the atlas rows that changed, the
quads), `Renderer::draw` draws it in a `View` with a `Camera` into a target. Natively the target is the SDL
window's surface; in the browser a canvas. A test renders both eyes on a real adapter and compares them with
`scene::compose`.

## Platform (platform/, crate `rc-platform`)

A small API between the runtime and the host; nothing above it names SDL.

- `Host::frame(scene) -> Input` and `Host::audio(samples)`; `Options` (scale, full screen, integer scaling,
  view, depth).
- **`sdl`** (every native system): SDL3 for the window, events, keyboard, gamepads (and their gyros), the
  device's gyros, the mouse; the wgpu surface made from SDL's native handles (`handles.rs`: X11, Wayland,
  Win32, a Metal view on macOS and iOS, the `ANativeWindow` on Android); presentation with the display (FIFO)
  and the game's 20 ms frames.
- **`tilt`**: the camera's tilt from gyro speeds (integrated, settling to the centre) or the pointer.
- **`null`**: no window, for scripted runs, tests and benchmarks.
- SDL3 is linked from the system in development and built from source, statically, for CI and the templates
  (`sdl-static`). On Android SDL's `SDLActivity` hosts the shell's `libmain.so`; on iOS SDL's UIKit backend.

## Browser

The runtime and the hardware build for `wasm32-unknown-unknown` (`vbwarioland-web`) with plain imports from
`web/player.js`; the game's code is a second module made on the converter page by `rc-emit-wasm`; the renderer
is a third (`rc-render` with wgpu for WebGPU or WebGL2, built with wasm-bindgen). The guest gives way at each
frame (JSPI); the page hands the scene to the renderer. The dump, the colour pack (fetched by the page from the
pinned URL), the code and the cartridge RAM stay in the browser's storage (OPFS).

## Games (games/vbwarioland/)

| File | Purpose |
|------|---------|
| `game.toml` | Manifest: the dump (size, hashes, header facts), the colour pack (URL, size, hash), discovery seeds and hints. |
| `Cargo.toml`, `src/main.rs` | The shell: arguments, finding the dump and the colour pack, the checks, the window, the run. |
| `lifted/` (M3) | The shard crates the lifted Rust is built in. |
| `../vbwarioland-web/` | The browser player's runtime module. |

## Generated code (generated/, git-ignored)

`generated/vbwarioland/`: `codemap.json`, the lifted Rust, the dispatch tables. Derived from the game's code:
**never committed**, never uploaded. The same holds for run traces (`traces/`), and colour packs and captures
stay in `orig/`.

## Repository layout

```
.github/workflows/      CI: audit, fmt/clippy/test, the wasm crates
Cargo.toml              the workspace
colorpack/              VBoyColor's .vbcp, read clean-room (crate rc-colorpack)
docs/                   PLAN, ARCHITECTURE, RENDERING, DEVELOPMENT, TARGETS, RESEARCH
games/vbwarioland/      game.toml, the shell crate, later the lifted-code shards
games/vbwarioland-web/  the browser player's runtime module
hw/                     the scene of layers; later VIP, VSU, timer, keypad (crate rc-hw)
platform/               SDL3 input and output, the wgpu surface, tilt, null backend (crate rc-platform)
recomp/crates/          the recompiler and the `recomp` CLI
render/                 the wgpu renderer (crate rc-render)
runtime/                memory map, scheduler, interrupts, dispatcher, interpreter (rc-runtime)
runtime/abi/            what lifted code links against (rc-abi)
tools/                  audit.sh, git hooks
web/                    the converter page and the player (M8)
orig/                   YOUR dump and colour pack (git-ignored)
generated/              lifted Rust (git-ignored)
traces/                 run traces (git-ignored)
```
