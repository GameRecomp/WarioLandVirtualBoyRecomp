# Development

## Setup

```sh
git config core.hooksPath tools/hooks    # once per clone: audit before each commit, commit message check
```

- Rust stable (`rust-toolchain.toml` adds rustfmt, clippy and `wasm32-unknown-unknown`).
- **SDL3** for development builds: the system's library is linked (found through pkg-config or vcpkg).
  Ubuntu 25.04 and later: `apt install libsdl3-dev`; older systems use `--features sdl-static` below.
- **SDL3 from source, linked statically** (as CI and the templates do): `cargo build -p vbwarioland --features
  sdl-static`. Needs CMake and a C compiler for SDL itself, and on Linux the headers SDL builds in:

  ```sh
  sudo apt install cmake build-essential libx11-dev libxext-dev libxrandr-dev libxcursor-dev libxfixes-dev \
    libxi-dev libxss-dev libxtst-dev libxkbcommon-dev libwayland-dev libegl1-mesa-dev libgles2-mesa-dev \
    libdrm-dev libgbm-dev libasound2-dev libpulse-dev libudev-dev libdbus-1-dev
  ```

- A graphics driver wgpu can use: Vulkan, Direct3D 12, Metal or OpenGL (a software Vulkan such as llvmpipe
  works for tests).
- Your dump: copy `Virtual Boy Wario Land (JU) [!].vb` (any name) into `orig/` (git-ignored). Never commit it,
  never upload it, never attach it to an issue.
- The colour pack: `cargo run -p rc-cli -- colorpack fetch` puts it into `orig/`.

## Commands

```sh
cargo run -p rc-cli -- info orig/*.vb                 # header facts and the manifest match
cargo run -p rc-cli -- identify orig/*                # which pinned dump or colour pack a file is
cargo run -p rc-cli -- colorpack fetch                # the pinned colour pack into orig/ (curl, checked)
cargo run -p rc-cli -- colorpack info orig/*.vbcp     # what a pack holds
cargo run -p vbwarioland                              # the shell: finds the dump and the pack, opens the window
cargo run -p vbwarioland -- --check                   # identify both and stop
cargo run -p vbwarioland -- --view anaglyph           # or left, right, side-by-side, cross-eyed, layers
tools/audit.sh                                        # what the pre-commit hook runs
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cargo test --workspace -- --ignored                   # tests that read orig/
cargo clippy --target wasm32-unknown-unknown -p rc-web -p vbwarioland-web -p rc-render -p rc-colorpack \
  -p rc-manifest -p rc-platform --no-default-features -- -D warnings   # the browser side
```

Discovery and lifting (M2, M3): record a session and its trace, build the code map, lift it, build the
shell with it, and compare it with the interpreter:

```sh
RC_RECORD=traces/s.txt cargo run --release -p vbwarioland            # play; the buttons are recorded
RC_INPUT=@traces/s.txt RC_TRACE=code RC_TRACE_OUT=traces/s-code.txt RC_FRAMEHASH=traces/s-interp.hash \
  cargo run --release -p vbwarioland -- --headless --frames N         # the trace and the reference
cargo run --release -p rc-cli -- discover --trace traces/s-code.txt orig/*.vb
cargo run --release -p rc-cli -- lift --trace traces/s-code.txt orig/*.vb   # generated/ (never commit)
RC_INPUT=@traces/s.txt RC_FRAMEHASH=/tmp/l.hash RC_TRACE=misses \
  cargo run --release -p vbwarioland -- --headless --frames N && cmp /tmp/l.hash traces/s-interp.hash
```

Without `generated/` (or with `RC_NO_GENERATED=1`, as CI) the shell runs the interpreter.

Packages (M7): a template is the shell built without lifted code (as the release workflow does, with
`--features sdl-static`); `recomp convert` puts your dump and colour pack beside it:

```sh
RC_NO_GENERATED=1 CARGO_TARGET_DIR=target/template cargo build --profile dist -p vbwarioland --features sdl-static
cargo run --release -p rc-cli -- convert orig/*.vb --system linux --shell target/template/dist/vbwarioland --out out
```

The browser player (M8): `tools/build-web SITE` assembles the page and the module (needs
`wasm-bindgen-cli` 0.2.130; `PROFILE=release` for a quicker build), served from any static server on
`localhost` or https (OPFS and `crypto.subtle` need a secure context). `tools/web-test/run [FRAMES]`
replays `traces/level1.txt` in headless Firefox and compares its frame hashes with
`traces/level1-interp.hash`.

`recomp disasm ROM ADDR [COUNT]` prints the code at a CPU address (hex). Disassembly is for looking only:
never commit, paste or upload it (CONTRIBUTING.md).

Planned (docs/PLAN.md): `discover` (M2), `lift` (M3), `convert` and `template` (M7),
`tools/build-web` (M8).

## Run options

| Option | Meaning |
|--------|---------|
| `ROM` (argument), `RC_ROM` | the dump to run; else the first pinned one in `orig/`, then in `data/` beside the program |
| `--colorpack FILE`, `RC_COLORPACK` | the colour pack; else the manifest's file name beside the ROM, in `orig/`, `data/` and the user directory |
| `--no-colorpack` | the original red |
| `--headless`, `RC_HEADLESS` | no window (the null backend) |
| `--frames N`, `RC_FRAMES` | stop after N frames |
| `--scale N`, `--fullscreen`, `--integer-scale` | the window |
| `--view V`, `--depth X` | the view (RENDERING.md) and how far layers move at full tilt |
| `--check` | identify the dump and the colour pack and stop |
| `--demo` | the renderer's test scene instead of the game |
| `RC_INPUT=N:keys:frames,...` | hold keys from frame N (`u d l r` left pad, `U D L R` right pad, `a b`, `q w` L and R, `s` start, `e` select) |
| `RC_SCREENSHOT=a.png@N,...` | the left eye at frame N as PNG, composed from the layers (keep them out of the repository) |
| `RC_WAV=file.wav` | the sound of the run |
| `RC_TRACE=state` | CPU and VIP state every 50 frames |
| `RC_TRACE=pc` | the most executed addresses at the end |
| `RC_TRACE=code`, `RC_TRACE_OUT=file` | the run trace for the discovery (interpreter only; default `traces/run-<pid>.txt`) |
| `RC_TRACE=misses` | ROM addresses the interpreter ran in lifted mode |
| `RC_FRAMEHASH=file` | each frame's hash of both eyes' frame buffers |
| `RC_RECORD=file`, `RC_INPUT=@file` | record the buttons of every frame; replay them |
| `RC_MODE=interp` | the interpreter even when lifted code is built in |
| `RC_PROFILE=1` | where a frame's time goes |
| `RC_RENDER_SHOT=a.png@N`, `RC_TILT=x,y` | the renderer's picture of frame N in `--view` (offscreen, any GPU or software adapter), tilted by x, y in -1..1 |
| `RC_NO_GENERATED=1` (build) | build without `generated/` |
| `RC_USER_DIR` | where saves and settings go (default: SDL's per-user directory) |

## Settings

`WarioLandVirtualBoyRecomp.cfg` in the user directory (`RC_USER_DIR`, else SDL's per-user directory, e.g.
`~/.local/share/GameRecomp/WarioLandVirtualBoyRecomp/` on Linux) holds the view, the depth, the window,
the volume and colour on or off; it is written with explanations on the first start. The command line
wins over it. Headless runs ignore it unless `RC_USER_DIR` is set.

## Keys

Left pad: arrows · right pad: I J K L · A: X · B: Z · L: Q · R: W · Start: Enter · Select: Backspace ·
Tab (held): fast forward · V: next view · right mouse button (held): tilt · Alt+Enter or F11: full screen ·
Escape: leave full screen. Gamepads: the d-pad or the left stick is the left pad, the right stick the right
pad; A right (east), B below (south), the shoulders L and R, Start, Back as Select, the right trigger fast
forward; a gamepad's gyro tilts the layers.

## Testing

- Unit tests per crate (`cargo test --workspace`), no game data needed. The renderer's test draws on a real
  adapter (software ones count) and skips without one.
- Tests that need the dump or the colour pack are `#[ignore]`d and read them from `orig/`:
  `cargo test --workspace -- --ignored`.
- From M1: test programs on the interpreter; from M3: difftests and frame-hash comparisons, lifted against
  interpreted; from M6b: each eye from the layers against the VIP's frame buffers over a recorded session.
