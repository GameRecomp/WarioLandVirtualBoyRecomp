# Development

<p align="center"><img src="../tools/icons/vbwarioland.svg" width="64" height="64" alt=""></p>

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
- Your dump: copy `VirtualBoyWarioLand.vb` (any name) into `orig/` (git-ignored). Never commit it,
  never upload it, never attach it to an issue.
- The colour pack: `cargo run -p rc-cli -- colorpack fetch` puts it into `orig/`.

## Commands

```sh
cargo run -p vbwarioland                              # the shell: finds the dump and the pack, opens the window
cargo run --release -p vbwarioland -- --view anaglyph # or 2d, right, cardboard, cross-eyed, 3d
cargo run -p vbwarioland -- --check                   # identify the dump and the pack and stop
tools/audit.sh                                        # what the pre-commit hook runs
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cargo test --workspace -- --ignored                   # tests that read orig/
cargo clippy --target wasm32-unknown-unknown -p rc-web -p vbwarioland-web -p rc-render -p rc-colorpack \
  -p rc-manifest -p rc-platform --no-default-features -- -D warnings   # the browser side
```

With `generated/` present, clippy and the tests also compile the lifted code; `RC_NO_GENERATED=1` leaves it
out, as CI does.

### `recomp` (crate `rc-cli`)

| Command | Does |
|---------|------|
| `recomp identify FILE...` | which pinned dump or colour pack each file is |
| `recomp info ROM` | header facts, CRC-32, SHA-256 and whether the manifest pins it |
| `recomp colorpack fetch [--dest DIR] [GAME]` | downloads the pinned colour pack (curl), checks size and SHA-256; default `orig/` |
| `recomp colorpack info PACK` | what a `.vbcp` holds: tiles, painted pixels, the ROM it was made for |
| `recomp discover [--trace FILE]... ROM` | the code map's size and problems (the manifest's seeds are always used), the coverage per 64 KiB region (code, the part of it the traces ran, fill, other) and `generated/<game>/codemap.json` (also written by `lift`) |
| `recomp seeds --trace FILE... ROM` | adds to `games/<game>/seeds.txt` the roots the traces add (the seeds there stay) |
| `recomp lift [--trace FILE]... ROM` | the code map as Rust into `generated/<game>/` (never commit it) |
| `recomp native [--target T] [-o FILE] ROM` | the game's code as a native blob (Cranelift) for T (default this machine) |
| `recomp template --system S --shell FILE [--appimage-runtime FILE --icon SVG] -o FILE` | a shell built for S as a template (CI) |
| `recomp convert ROM (--system S [--templates DIR] \| --template FILE) [--colorpack FILE \| --no-colorpack] [-o DIR]` | a package for S (`linux`, `linux-arm64`, `windows`, `windows-arm64`, `macos`, `android`, `ios`, `switch`; `platforms.json` lists them): zip, AppImage, one `.exe` (Windows: the code, the dump, the pack and the licences inside) or signed APK, with native code |
| `recomp disasm ROM ADDR [COUNT]` | the code at a CPU address (hex), for looking only: never commit, paste or upload it |

`recomp` uses the manifests in `games/` when run in a checkout, else the ones built into it.

### Discovery and lifting (M2, M3)

Record a session and its trace, make the seeds, lift, build the shell with the lifted code, and compare it
with the interpreter:

```sh
RC_RECORD=traces/s.txt cargo run --release -p vbwarioland            # play; the buttons are recorded
RC_INPUT=@traces/s.txt RC_TRACE=code RC_TRACE_OUT=traces/s-code.txt RC_FRAMEHASH=traces/s-interp.hash \
  cargo run --release -p vbwarioland -- --headless --frames N         # the trace and the reference hashes
cargo run --release -p rc-cli -- discover --trace traces/s-code.txt orig/*.vb
cargo run --release -p rc-cli -- seeds --trace traces/s-code.txt orig/*.vb  # games/vbwarioland/seeds.txt
cargo run --release -p rc-cli -- lift orig/*.vb                     # from the seeds; generated/ (never commit)
cargo build --release -p vbwarioland                                # about 20 s with the lifted code
RC_INPUT=@traces/s.txt RC_FRAMEHASH=/tmp/l.hash RC_TRACE=misses \
  cargo run --release -p vbwarioland -- --headless --frames N && cmp /tmp/l.hash traces/s-interp.hash
```

The frame hashes of a recorded session must be identical lifted (`RC_MODE` unset) and interpreted
(`RC_MODE=interp`) after every change to the runtime, the hardware or the lifter. Without `generated/` (or with
`RC_NO_GENERATED=1`) the shell runs the interpreter; the build warns when `game.toml` changed since the lift.

### Packages (M7)

A template is the shell built without lifted code (with `--features sdl-static`); `recomp convert` puts
your dump and colour pack beside it. The templates workflow (`templates.yml`) builds every system's template
on GitHub's runners; the Pages workflow calls it on every push to main, so the page always has a template
for each system `platforms.json` offers (and fails without one), and the release workflow attaches a
converter per desktop system with all of them:

```sh
RC_NO_GENERATED=1 CARGO_TARGET_DIR=target/template cargo build --profile dist -p vbwarioland --features sdl-static
target/release/recomp template --system linux --shell target/template/dist/vbwarioland \
    --appimage-runtime runtime-x86_64 --icon tools/icons/vbwarioland.svg -o template-linux.zip
target/release/recomp licenses -o LICENSES.txt   # what template puts into every package (cargo metadata)
target/release/recomp convert orig/*.vb --template template-linux.zip -o out   # out/VBWarioLand-linux.AppImage (Windows: one VBWarioLand-windows.exe)
tools/build-android shell.apk                  # Android SDK, NDK, JDK, CMake (ANDROID_HOME, ANDROID_NDK_HOME)
target/release/recomp template --system android --shell shell.apk -o template-android.zip
```

The program finds the dump and the pack in `data/` beside itself (Android: in the APK's assets). The APK
is signed with the converter's built-in key (APK Signature Scheme v2). macOS gets an app bundle in a zip (a
universal program, the native code for both machines), iOS an IPA with the native code in the program's own
section (no JIT there); both templates are built on GitHub's macOS runners, with clang's runtime library
linked for SDL3 and one minimum system for Rust and SDL3. Checked here: the AppImage runs, the APK builds and
`apksigner` verifies it (not run on a device); the macOS and iOS packages not yet on a device.

### Nintendo Switch (homebrew)

As WarioLand3Recomp's. The shell is built inside devkitPro's Docker image, pinned by digest (as the templates
workflow's job `switch` does); `tools/build-switch` fetches and pins the rest: SDL3 release-3.4.18 (commit
`829a65d7`) with the Switch backend of [neomody77/sdl3-switch](https://github.com/neomody77/sdl3-switch)
(commit `182e5112`, its patch checked by SHA-256), built as a static library with devkitPro's `Switch.cmake`;
rustup and the nightly of `switch/rust-toolchain.toml`; std built for
`switch/aarch64-nintendo-switch-newlib.json` (`-Zbuild-std`) from a copy of its source whose libc is patched
for aarch64 Horizon (`switch/libc-horizon-aarch64.patch`, WarioLand3Recomp's); the game program as a static
library (feature `nro-info`: the icon as a JPEG); devkitA64's gcc links it with SDL3, Mesa's EGL/GLES, libnx
and newlib; elf2nro makes the `.nro` with the icon and the NACP. wgpu has no backend for the Switch: there
SDL's renderer (OpenGL ES through Mesa) draws the layers on the GPU (`platform/src/screen.rs`, RENDERING.md),
and memmap2 is left out (homebrew may make no memory executable: the game's code runs from the program's
own section, `.text.rcode`, which the converter fills).

```sh
docker run --rm -u "$(id -u):$(id -g)" -e HOME=/tmp/home -v "$PWD:/src" -w /src \
  devkitpro/devkita64@sha256:1fc388c3a0d34bd2045a6dadcb1020e069d5f876a187fd705de14b4440c00282 \
  tools/build-switch build/VBWarioLand-shell.nro      # about 2 GB image; build/switch/, target/switch/
  # (-v "$HOME/.cargo:/tmp/home/.cargo" -v "$HOME/.rustup:/tmp/home/.rustup": the host's toolchains)
cargo run --release -p rc-cli -- template --system switch --shell build/VBWarioLand-shell.nro \
  -o templates/template-switch.zip
cargo run --release -p rc-cli -- convert orig/VirtualBoyWarioLand.vb --system switch   # out/VBWarioLand-switch.nro
```

The `.nro` holds the Linux ARM64 code in its section and the dump, the colour pack and `LICENSES.txt` in
its RomFS. It goes to `/switch/` on the SD card and starts from the homebrew menu (launched over a game, as
"title override", it gets the most memory). The user directory is `sdmc:/switch/WarioLandVirtualBoyRecomp/`;
the program writes what it prints into `log.txt` there.

**In an emulator** (no Switch here): Ryubing 1.4.0 (`ryujinx-1.4.0-linux_x64.tar.gz` from
git.ryujinx.app's releases, SHA-256 `a1fba9f2…a19307eeb9`) runs homebrew without keys or firmware; never give
it Nintendo's keys or system files. Run it in a container (Debian with Xvfb, xdotool, ImageMagick, Mesa's
Vulkan drivers), never on your own display, with the software page table:

```sh
Xvfb :99 -screen 0 1280x800x24 &
DISPLAY=:99 HOME=/tmp/emu SDL_AUDIO_DRIVER=disk SDL_AUDIO_DISK_OUTPUT_FILE=/tmp/sound.raw \
  publish/Ryujinx --no-gui --memory-manager-mode SoftwarePageTable out/VBWarioLand-switch.nro
DISPLAY=:99 xdotool key p                                  # with the profile below: + (Start)
DISPLAY=:99 xwd -root -silent | convert xwd:- shot.png     # keep screenshots and sound out of the repository
```

Ryujinx's keyboard: Z = A, X = B, the arrows; its + and − are SDL's `+` and `-` keys, so the first run's
`Config.json` (in `.config/Ryujinx/`) gets `button_plus = "P"` and `button_minus = "M"`. The game asks for
Start on the precaution screen (after a moment), on AUTOMATIC PAUSE, the title and the file select; in a
level Start pauses. A `WarioLandVirtualBoyRecomp.cfg` in the emulator's SD card (`sdcard/switch/…`) sets
`show_fps`. Checked so (2026-12-05): the program starts, finds its code (17 253 blocks) and the files in its
RomFS, draws on the GPU (`opengles2`), sounds, reads the pad (A and B the pad's own) and plays the first level.
The emulator runs it at 6 to 21 frames a second there (software rendering on a loaded machine); not tried
on a Switch.

### The browser player (M8)

```sh
tools/build-web SITE [TEMPLATES]   # the pages and the modules (wasm-bindgen-cli 0.2.130; PROFILE=release: quicker)
python3 -m http.server -d SITE 8000   # any static server on localhost or https (OPFS, crypto.subtle)
tools/web-test/run [FRAMES]   # headless Firefox: traces/level1.txt replayed on the code module, hashes against level1-interp.hash
tools/web-test/convert [SYS]  # headless Firefox: the converter worker's package against recomp convert's
QEMU=…/qemu-aarch64 tools/test-arm64 [FRAMES]   # ARM64 native code under QEMU: the difftest and the session's hashes
tools/web-test/pages [SYS]    # headless Firefox: the start page's buttons, a package, the player and its settings; the player on WebGL2
```

The site is one start page for every system, as WarioLand3Recomp's: the dump (kept in the browser; the colour
pack fetched and checked by the page, always carried), and a button for each system `platforms.json` switches
on: Windows, Linux (both also ARM64), macOS, Android, iOS and the Nintendo Switch make a package with the converter module; "Play
in this browser" opens the player page (`play.html`). Its bar has full screen, the settings (also F1, or Back
and Start on a gamepad: the view and its shape, depth, colours (colour from the next start), smoothing, smooth
motion, the round font, volume, music, flicker, the on-screen buttons, fast forward, rumble, rewind, the frame
rate, the developer lines; kept in `localStorage`, improved by default as the window's; the game waits while
they are open), the save file's export and import, the sound, and the way back to the start page.

The test needs `traces/level1.txt` and `traces/level1-interp.hash` (a recorded session and its interpreted
hashes, made as above) and works in `target/web-test/` (a snap-packaged Firefox reads only the home directory).

### Saves

`VBWarioLand.json` in the user directory is the save (SAVES.md, "The JSON save"), made from the cartridge
RAM at every save and back into it at start; without it the raw `VBWarioLand.sav` is read (never written
again), and a JSON that cannot be read stops the game before it is saved over. `vbwlsave` reads both and
writes the format the output's name says:

```sh
cargo run --release -p vbwarioland-save -- show VBWarioLand.json
cargo run --release -p vbwarioland-save -- set VBWarioLand.json coins=99999 2.lives=9 --in-place
cargo run --release -p vbwarioland-save -- convert VBWarioLand.sav VBWarioLand.json
cargo run --release -p vbwarioland-save -- diff before.json after.json   # what a save changed, by name
```

`games/vbwarioland-save/tests/in_game.rs` loads an edited save in the game (interpreted; needs the dump in
`orig/`), checks that the game took every value, and that the same save through JSON gives the same memory
and the same next save: `cargo test --release -p vbwarioland-save`.

## VS Code (optional)

`CMakeLists.txt` is a front end over cargo for IDEs (CMake Tools; nothing is compiled by CMake itself), as
WarioLand3Recomp's:

```sh
cmake --preset release && cmake --build --preset release     # lift if needed, build (build/release/bin/)
cmake --build --preset release --target run                  # play (RC_ROM: your dump, the first .vb in orig/)
cmake --build --preset release --target run-headless         # into the first level by script, no window
cmake --build --preset release --target colorpack            # the pinned colour pack into orig/
ctest --preset release                                       # audit, fmt, clippy, cargo test
```

Presets: `release`, `dev` (full debug information), `template` (the converter's shell). `.vscode/` has the
tasks (Ctrl+Shift+B builds) and launch configurations for gdb (`rust-gdb`) and, on Windows, the Visual
Studio debugger; open the folder, let CMake Tools configure (the preset `release`), then F5. Needs CMake 3.25
and Ninja, and the extensions `.vscode/extensions.json` recommends.

## Run options

| Option | Meaning |
|--------|---------|
| `ROM` (argument), `RC_ROM` | the dump to run; else the first pinned one in `orig/`, then in `data/` beside the program |
| `--colorpack FILE`, `RC_COLORPACK` | the colour pack; else the manifest's file name beside the ROM, in `orig/`, `data/` and the user directory |
| `--palette color\|red\|gray`, `--color`, `--no-colorpack` | the colours: the colour pack's, the original red, black and white (default: the setting `palette`, `color`) |
| `--headless`, `RC_HEADLESS` | no window (the null backend) |
| `--frames N`, `RC_FRAMES` | stop after N frames |
| `--scale N`, `--fullscreen`, `--integer-scale` | the window |
| `--aspect A` | the view's shape (setting `aspect`): `original`, `16:9`, `21:9`, `window`; headless, `RC_SCREENSHOT` captures the whole view (RENDERING.md, "Wider views") |
| `--view V`, `--depth X` | the view (RENDERING.md; `2d`, `right`, `anaglyph`, `cardboard`, `cross-eyed`, `3d`; default the setting, `2d`) and how far layers move at full tilt |
| `--smooth`, `--interpolate`, `--font`, `--instruments`, `--blend-flicker`, `--rumble`, `--rewind` | the improvements of the settings of the same names, for headless runs (which keep the original without `RC_USER_DIR`); the font is the renderer's (`RC_RENDER_SHOT` draws it, `RC_SCREENSHOT` keeps the game's frame); smooth motion shows only in the window and the page, between frames |
| `--check` | identify the dump and the colour pack and stop |
| `--demo` | the renderer's test scene instead of the game |
| `RC_INPUT=N:keys:frames,...` | hold keys from frame N (`u d l r` left pad, `U D L R` right pad, `a b`, `q w` L and R, `s` start, `e` select) |
| `RC_SCREENSHOT=a.png@N,...` | the left eye at frame N as PNG, composed from the layers (keep them out of the repository) |
| `RC_WAV=file.wav` | the sound of the run |
| `RC_WATCH=ADDR[-END]` | every load and store in that WRAM range, with the instruction's address (`RC_MODE=interp`: native code reaches WRAM itself) |
| `RC_WRAM=file@N` | WRAM (64 KiB from 0x0500_0000) at frame N, for research |
| `RC_MUSIC_LOG=1` | with `--instruments`: every note the VSU's decoder reads, by frame and sample |
| `RC_TRACE=state` | CPU and VIP state every 50 frames |
| `RC_TRACE=pc` | the most executed addresses at the end |
| `RC_TRACE=code`, `RC_TRACE_OUT=file` | the run trace for the discovery (interpreter only; default `traces/run-<pid>.txt`) |
| `RC_TRACE=misses` | ROM addresses the interpreter ran in lifted mode |
| `RC_CHECK_LAYERS=1` | every frame, both eyes composed from the layers against the VIP's frame buffers, pixel for pixel; stops at the first difference (no colour pack in such a run) |
| `RC_TRACE=sram` | the cartridge RAM's reads and writes, a line per run of accesses by the same code (frame, pc, offset, values) |
| `RC_POKE=N:ADDR=VALUE[/W],...` | write VALUE (hexadecimal; W bytes: 1, 2, 4) at the CPU address ADDR before frame N, for research |
| `RC_FRAMEHASH=file` | each frame's hash of both eyes' frame buffers |
| `RC_REWIND=N:frames,...` | headless: rewind on, held from frame N for some frames (with `RC_FRAMEHASH`, the frames shown going back are the earlier ones in reverse: frame N shows frame N−2's picture, N+1 N−3's, …) |
| `RC_RUMBLE_LOG=1` | headless: each rumble the game module asks for on stderr, with its frame |
| `RC_RECORD=file`, `RC_INPUT=@file` | record the buttons of every frame; replay them |
| `RC_MODE=interp` | the interpreter even when lifted code is built in |
| `RC_NATIVE=file`, `RC_MODE=rust` | run a native code blob (`recomp native ROM`; packages carry `data/code-<target>.bin`, used first); `rust`: never native code |
| `RC_NO_IDLE_SKIP=1` | run every pass of the game's waiting loops (they are skipped up to the next hardware event otherwise; the frame hashes are the same) |
| `RC_PROFILE=1` | where a frame's time goes |
| `RC_RENDER_SHOT=a.png@N`, `RC_TILT=x,y` | the renderer's picture of frame N in `--view` (offscreen, any GPU or software adapter), tilted by x, y in -1..1 |
| `RC_WINDOW_SHOT=a.png@N` | what the window shows at frame N (its size, view, tilt, touch buttons), drawn again into a texture by the same renderer; the frames before it run unpaced and undrawn |
| `RC_TOUCH=x,y` | the touch buttons over an `RC_RENDER_SHOT`, with a finger at x, y in 0..1 of the picture |
| `RC_NO_GENERATED=1` (build) | build without `generated/` |
| `RC_USER_DIR` | where saves and settings go (default: SDL's per-user directory); headless runs read and write neither unless it is set |

## Settings

`WarioLandVirtualBoyRecomp.cfg` in the user directory (`RC_USER_DIR`, else SDL's per-user directory, e.g.
`~/.local/share/GameRecomp/WarioLandVirtualBoyRecomp/` on Linux) holds the view, the view's shape
(`aspect`, docs/RENDERING.md "Wider views"; the menu's ASPECT), the depth, the window,
the volume, the colours (`palette = color | red | gray`; the old `color = true/false` is read too), what tilts the layers (`tilt = auto | gyro | mouse | off`), vsync, the touch
buttons (`touch`), fast forward (`fast_forward`), rewind (`rewind`, off), rumble (`rumble`, on), the menu (`menu`), the frames a second on screen
(`show_fps`), smoothing (`smooth`, OmniScale, docs/RENDERING.md), the round font (`font`, docs/RENDERING.md "Outline font"), smooth motion (`interpolate`, docs/RENDERING.md "Smooth motion"), the developer lines (`developer`), the music (`music = chip | instruments`, below), pictures every other frame (`flicker = blend | original`,
docs/RENDERING.md) and the keyboard (`key_a = X`, several
keys separated by commas, by SDL's key names; a name SDL does not know is reported when the window opens);
it is written with explanations on the first start. The command line wins over it. Headless runs ignore
it unless `RC_USER_DIR` is set.

**Improved by default, every change a setting** (as WarioLand3Recomp's since 2026-12-04): `smooth = true`, `font = true`, `interpolate = true`,
`music = instruments`, `flicker = blend` and `palette = color` (the colour pack wherever it is: every package and the browser
carry it); `view = 2d` (one eye, as the hardware draws it) stays, the render modes (`anaglyph`, `cardboard`,
`3d`; the old names `left`, `side-by-side`, `layers` are read too) being the player's choice (README.md, "Settings"). Fast forward
and the menu are on: neither changes the game. Headless runs without `RC_USER_DIR` use
`Settings::original()` (everything off), so render shots and recordings stay the original's.

**Music by instruments** (`music = instruments`, the default; `--instruments` for headless runs; `chip`: the original): the
VSU's decoder (`rc_hw::music`) reads notes from the four plain wave channels (a note when a channel sounds,
a bend when its key slides, a new note when the game starts the channel again), mutes those channels on the
chip while their notes sound, and `rc_platform::music` plays them with a SoundFont (`rustysynth`): the
first `.sf2` in `music/` of the user directory, else the one built in (GeneralUser GS cut to seven
instruments by WarioLand3Recomp). The instrument comes from the note: a bass below the G under middle C,
else the one whose sound is closest to the wave's: at start each candidate of the SoundFont (flute,
clarinet, square lead, strings, organ, synth strings) plays an A alone and its harmonics 1–8 are measured,
and each game wave gets the candidate whose harmonics (against the fundamental, compared as logarithms)
lie closest to its own (`RC_MUSIC_LOG` lists the choice per wave at the end, in the map file's form). Channel 5 (sweep and
modulation, the effects) and the noise stay the chip's. To tune it by ear, `music/instruments.toml` in the user directory
replaces the map (as WarioLand3Recomp's): `bass_below = 55` (a MIDI key), `spectral = true` to keep the
measured choice (off with a map file), patches `bass`, `soft`, `hollow`, `bright` (by the wave's timbre) as `{ program = 1-128, volume = 0-127 }` (General MIDI's numbers; what is left out keeps the
default), and `[waves]` with a patch per game wave by its id in hexadecimal, as `RC_MUSIC_LOG` prints it
(`(wave 39fa8fd2)`); a wrong file is reported and the built-in map plays. The frames are the same either way (the recorded
session's hashes); the browser's settings have it too.

**The menu** (F1, Back and Start on a gamepad, Start and Select on the touch buttons or their menu button
in the top right corner, Android's back button; `menu = false` turns it off) shows the settings over the
game, which waits while it is open: the arrows or the d-pad choose and change, Enter or A confirms,
Escape, Backspace or B closes without saving, "save and close" writes the file. Changes apply at once,
the colour pack at the next start. It shows 13 lines at a time and scrolls, a bar at its right edge
showing where. `show_fps` (off) writes the game's frames a second and the display's rate in the top left
corner, in the menu's letters at the picture's scale (in the browser: its settings). With `developer` the menu shows
SET COINS, SET LIVES and TELEPORT TO (the first stage or a save point, SAVES.md "Rooms": the file played is
set to resume there, the console starts again and Start is pressed through to it, unpaced; `RC_TELEPORT=ROOM@N`
headless). SET COINS and SET LIVES: left and right choose a value, A sets it in the game being played when the menu
closes (`vbwlsave::live_edit`: in WRAM, where the game keeps it, and in the file played in the save; the
browser's settings have the same). `RC_MENU=N` opens it at frame N (with `RC_WINDOW_SHOT=a.png@N`: a
picture of it, then it closes).

## Keys

The defaults (the settings change them): left pad: arrows · right pad: I J K L · A: X · B: Z · L: Q · R: W · Start: Enter · Select: Backspace ·
Tab (held): fast forward · R (held, with `rewind`): rewind · F1: the menu · V: next view · right mouse button (held): tilt · Alt+Enter or F11: full screen ·
Escape: leave full screen. Gamepads: the d-pad or the left stick is the left pad, the right stick the right
pad; A right (east), B below (south), the shoulders L and R, Start, Back as Select, the right trigger fast
forward, the left trigger rewind; a gamepad's gyro tilts the layers and its motors rumble. Touch screens: buttons drawn over the picture appear with the
first touch (the left pad, B, A, L, R, Select, Start, as on the browser page; with `rewind` a button below L).

## Testing

- Unit tests per crate (`cargo test --workspace`), no game data needed: the decoder, the ALU's flags,
  hand-assembled programs on the interpreter (arithmetic, memory, calls, exceptions, the FPU, bit strings,
  interrupts waking `HALT`), the timer, the pad, the VSU, the VIP (its layers composed equal its frame buffers
  for every world type), the scene, the colour pack reader, the manifest, the discovery, the emitter, the zip,
  the settings. The renderer's test draws both eyes on a real adapter (software ones count) and compares them
  with the reference; it skips without an adapter.
- Tests that need the dump or the colour pack read them from `orig/`: those of the game
  (`games/vbwarioland/tests`: the wider view, the far background, the font, smooth motion, the teleport)
  say so and pass without them; a few in other crates are `#[ignore]`d (`cargo test --workspace --
  --ignored`).
- Frame hashes of recorded sessions: lifted against interpreted natively, and the browser against native
  (`tools/web-test/run`). The sessions and hashes stay in `traces/` (local).
- Each eye from the layers against the frame buffers over a recorded session: `RC_CHECK_LAYERS=1` (with any
  settings, smooth motion's margins too).
- Open: public test programs for the V810 and the VIP.

## Continuous integration

- `ci.yml` (every push): the audit; fmt, clippy and the tests on Linux, Windows and macOS with SDL3 built from
  source (a software Vulkan on Linux for the renderer's test); clippy for the browser's crates; and that the
  colour pack's pinned URL still serves the same file with CORS.
- `pages.yml` (pushes to `main`): `tools/build-web` and GitHub Pages.
- `release.yml` (version tags): the templates (no lifted code, SDL3 static) and `recomp` for each system,
  attached to the release.
