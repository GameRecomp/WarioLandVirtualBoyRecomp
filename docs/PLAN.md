# Plan

<p align="center"><img src="../tools/icons/vbwarioland.svg" width="64" height="64" alt=""></p>

## Status: version 1.0.0 (2026-12-05)

The game runs natively and in the browser from the player's dump, its code lifted (Rust, Cranelift's native
code, WebAssembly) and held frame for frame to the interpreter; packages for Windows, Linux (x86-64, ARM64),
macOS, Android, iOS and the browser; the 3D picture as layers in every view, colour from VBoyColor's pack,
widescreen, smooth motion, smoothing, the round font, music by instruments, every one a setting, improved by
default. Open for the milestones marked 🔶 below: a playthrough by hand with traces (M4, M9), the packages on
devices (M7), the headings in the font and the screens that do not scroll in a wide view (M6b, M6c). Release
notes: [CHANGELOG.md](../CHANGELOG.md).

## Goals

1. **Virtual Boy Wario Land runs natively** from the player's own cartridge dump: *Virtual Boy Wario Land*
   (Nintendo, 1995), `Virtual Boy Wario Land (Japan, USA)` ([TARGETS.md](TARGETS.md)). The game's code is
   translated ahead of time ("static recompilation") into native code; around it runs a replacement for the
   Virtual Boy's hardware. No emulator core and no interpreter on the hot path.
2. **Platforms as WarioLand3Recomp and TechnoMageRecomp: Windows and Linux (x86-64 and ARM64), macOS, Android,
   iOS and the browser.** `platforms.json` lists them; the converter (CLI and page) builds a package for each.
3. **Our code is Rust only.** The recompiler, the runtime, the hardware, the renderer, the platform layer, the
   converter and the lifted game code are Rust. No C, C++, assembly or Java sources; `tools/audit.sh` refuses
   them.
4. **SDL3 for input and output only** (window, events, keyboard, gamepads, touch, the device's and the gamepads'
   gyros, sound, the user directory), through its C API (`sdl3-sys`) behind `rc-platform`. **SDL draws
   nothing.**
5. **wgpu draws, and the 3D effect is layers** ([RENDERING.md](RENDERING.md)). The VIP hands the renderer its
   worlds (and objects) as layers with their parallax instead of two finished pictures. The renderer shows
   either eye exactly as the hardware does, both (anaglyph, side by side, cross-eyed), or one picture whose
   layers move apart by their depth as the player tilts a phone (gyro), a gamepad with a gyro, or moves the
   mouse. The same renderer runs natively and in the browser (WebGPU, WebGL2).
6. **Colour from VBoyColor's colour packs** (`.vbcp`): per-tile colours painted by hand. A pack is not ours and
   is never in this repository or our downloads: the manifest pins it (URL at a fixed revision, size,
   SHA-256), `recomp colorpack fetch` downloads it, and the browser page fetches it itself (its host allows
   CORS). Without one the game is red, as on the hardware.
7. **Performance as good as we can make it**: native code from `rustc` and Cranelift, cycles counted per
   block, the hardware caught up lazily, idle time skipped. Measured, not assumed.
8. **Same architecture and tooling as WarioLand3Recomp** (itself from TechnoMageRecomp): the workspace, the
   manifest, the converter with CLI and browser page, the shell templates, CI and packaging, the audit and
   the hooks, the conventions.
9. **Faithful.** The game logic is the original code, frame for frame: lifted and interpreted runs give the
   same pictures from the same input (the main test), and the renderer at 1× with no tilt gives each eye's
   picture pixel for pixel as the hardware composes it. Colour, tilt and the views are options.

Non-goals: shipping or downloading the ROM (Nintendo's game: the player brings the dump); shipping colour
packs; the link cable; save states (open question 6); VR headsets for v1.0 (side by side serves viewers).

## Starting point

| Piece | Source | Work here |
|-------|--------|-----------|
| Workspace, conventions, audit, hooks, CI layout | WarioLand3Recomp (`78572aa`) | taken over in M0; the audit refuses `.vb`, `.vbcp` and capture files |
| `rc-manifest` | WarioLand3Recomp | **adapted**: ROM by hash and header facts, **colour packs** by URL, size and hash; flat addresses as seeds |
| `rc-vb` | – | **new**: header, vectors, mirroring, CRC-32 |
| `rc-colorpack` | – | **new**: VBoyColor's `.vbcp` read clean-room (decision log) |
| `rc-v810`, `rc-ir`, `rc-discover` | – | **new**: the V810 has nothing in common with the SM83; no banks |
| `rc-emit-rust` | WarioLand3Recomp's design | **new**: calls of the runtime's executor with constant instructions; every call through the dispatcher |
| `rc-emit-native`, `rc-emit-wasm` | WarioLand3Recomp's design | **to come**: the blob format, targets and loading taken over |
| `rc-convert` | TechnoMageRecomp's idea | **new**: a stored zip of our own; the shell template with the dump and the colour pack |
| `rc-web` | TechnoMageRecomp | **to come**: the converter page |
| runtime: bus, scheduler, interrupts, exceptions, dispatcher, interpreter | – | **new** (`rc-runtime`, `rc-abi`) |
| hardware: VIP, VSU, timer, keypad, wait control | – | **new** (`rc-hw`); the VIP's output is layers |
| renderer | – | **new** (`rc-render`, wgpu) |
| platform | WarioLand3Recomp's SDL3 layer | **adapted**: SDL for I/O only, a wgpu surface on its window, gyros |
| web page and player | TechnoMageRecomp / WarioLand3Recomp | **new**: one wasm-bindgen module (runtime, hardware, renderer), `web/player.js`; the test harness taken over |

## Order of work

```
 M0 ─ M1 interpreter + hardware ─ M2 find the code ─ M3 lift ─ M4 in game ─ M5 speed ───────────── M9
                  │                                                                                  │
                  ├── M6 platform (SDL3 I/O, from M1 on, in parallel) ───────────────────────────────┤
                  ├── M6b layers and colour (the VIP's layers, the views, colour packs) ─────────────┤
                  └── M6c wider views (the level beside the picture) ────────────────────────────────┤
                                                       M7 converter ─ M8 browser ────────────────────┘
```

M1 is the backbone: an exact interpreter with the whole Virtual Boy around it plays the game before a line is
lifted, gives the run traces discovery needs, and is the reference every later step is checked against.

## Milestones

Status: ✅ done · 🔶 in progress · ⬜ not started

| #  | Milestone | Status | Exit criterion |
|----|-----------|--------|----------------|
| M0 | Foundation | 🔶 | Plan and docs; workspace builds (stubs), also for `wasm32-unknown-unknown`; the manifest pins the dump and the colour pack; `recomp identify`/`info`/`colorpack`; audit, hooks, CI; the shell opens an SDL3 window and wgpu draws layers in every view. |
| M1 | Interpreter and hardware | 🔶 | The V810 interpreter (with the NVC's additions and the FPU) and the whole Virtual Boy (VIP, VSU, timer, keypad, wait control, cartridge RAM) in the runtime; public test programs pass; the game boots and plays its first level interpreted, with sound and saving. |
| M2 | Find the code | 🔶 | `recomp discover`: a code map with jump-table hints; with run traces of a playthrough 100 % of executed ROM code is in the map. |
| M3 | Lift and build | ✅ | `rc-emit-rust` output compiles in shards; the lifted program gives the interpreter's frame hashes over a recorded session, the interpreter as fallback. (Difftests per instruction form, the original criterion, are moot: lifted and interpreted code share the executor.) |
| M4 | In game | 🔶 | The game plays through lifted; no interpreter fallback in ROM code; scripted runs give the same frames lifted and interpreted. |
| M5 | Performance | 🔶 | The measures in "Performance" in place and measured; a frame's guest work well under a millisecond natively in release builds. |
| M6 | Platform | 🔶 | SDL3: gamepads, touch, gyros, sound with rate control, full screen, the settings file, saves in the user directory; Android's surface lifecycle; checked on Windows, Linux, macOS. |
| M6b | Layers and colour | 🔶 | The VIP's worlds and objects as layers; each eye at 1× equals the VIP's own picture pixel for pixel over a recorded session; the views and tilt; colour packs: tiles, then palette, map cell, layer and per-character colours, the right eye's own pictures. |
| M6c | Wider views | 🔶 | `aspect = 16:9 | 21:9 | window`: the level goes on beside the unchanged 384 × 224 picture in every level and the start's cave scenes, the title's hills and clouds too, the game's frames unchanged; window, browser and menu. Smooth motion between the game's frames (`interpolate`, on by default since 2026-12-05). |
| M7 | Converter and native platforms | 🔶 | `rc-emit-native` (Cranelift); `recomp convert --system <s>` and the shell templates for every system, SDL3 linked statically; the colour pack in the package when the player has it; each package starts and plays. |
| M8 | Browser | 🔶 | The player as one module (runtime, hardware, renderer on WebGPU or WebGL2); the colour pack fetched by the page; tilt from the device's orientation; the browser's frame hashes equal the native ones; `rc-emit-wasm` and the converter page; plays in Chrome, Firefox and Safari. |
| M9 | Release v1.0 | 🔶 | Version 1.0.0 set, release notes (CHANGELOG.md), the docs for players (README); open: played through on every system, the tag (`v1.0.0` starts the release workflow). |

### M0 – Foundation

- [x] Plan, architecture, rendering, research and target docs; `CLAUDE.md`, `CONTRIBUTING.md`, `README.md`
- [x] Workspace skeleton: `rc-vb`, `rc-manifest`, `rc-colorpack`, `rc-v810`, `rc-ir`, `rc-discover`,
      `rc-emit-rust`, `rc-emit-native`, `rc-emit-wasm`, `rc-convert`, `rc-web`, `rc-cli`, `rc-abi`,
      `rc-runtime`, `rc-hw`, `rc-render`, `rc-platform`, `vbwarioland`, `vbwarioland-web` (stubs that build;
      the browser's crates and the renderer also for `wasm32-unknown-unknown`)
- [x] `rc-vb`: header (Shift-JIS title), vectors, mirroring, CRC-32 (tests on a synthetic image)
- [x] `games/vbwarioland/game.toml`: the dump by size, SHA-256, SHA-1, CRC-32 and its header facts; the colour
      pack by URL at a pinned commit, size and SHA-256; `recomp identify` and `recomp info` recognise both
- [x] `rc-colorpack`: the tile records and the ROM record of version 3; the tile key (FNV-1a) found by
      measurement; `recomp colorpack fetch` (curl, checked) and `colorpack info`
- [x] `rc-abi`: the `Cpu` layout (fixed offsets, tested)
- [x] `rc-hw::scene`: layers with parallax as the VIP's output, and `compose`, the reference picture of an eye
- [x] `rc-render`: wgpu, one instanced quad per layer rectangle, views left, right, anaglyph (write masks),
      side by side, cross-eyed and layers with tilt; **each eye equals `compose` pixel for pixel** (a test
      on a real adapter); a test scene of our own
- [x] `rc-platform`: SDL3 window, events, keyboard (both pads), gamepads (both pads by stick, gyro),
      device gyros, mouse tilt; a wgpu surface from SDL's native handles (X11, Wayland, Win32, Cocoa/UIKit
      through a Metal view, Android); pacing by presentation; the null backend
- [x] The shell finds the dump and the colour pack, checks them, and shows the test scene (V switches views)
- [x] `tools/audit.sh`, `tools/hooks/` (pre-commit, commit-msg)
- [x] `CMakeLists.txt` + `.vscode/` as the optional IDE front end (as WarioLand3Recomp): cargo underneath,
      the default target lifts again when the dump, the manifest, the seeds or the recompiler changed,
      `run`, `run-headless` (into the first level by script), `colorpack`, `vbwlsave`, the checks as CTest
      tests, launch configurations for gdb and the Visual Studio debugger
- [x] CI skeleton: audit, fmt/clippy/test on Linux, Windows, macOS (SDL3 built from source), the wasm crates
- [ ] CI green on GitHub (not pushed yet)
- [x] SDL3 from source, linked statically (`--features sdl-static`), built and run here (the program needs
      only libc, libm and libgcc)
- [x] Icon (`tools/icons/vbwarioland.svg`, a drawing of our own: no Nintendo artwork): the page's icon
- [x] The icon drawn in code (`rc_platform::icon`, the SVG's shapes): on the window and task bar (SDL), in
      the macOS bundle (`.icns`), the iOS app's PNGs (both made by `recomp template`); the Windows
      executable's own icon would need a resource compiler (the window's icon shows in the task bar)

### M1 – Interpreter and hardware

- [x] `rc-v810::decode`: formats I–VII, lengths, operands, control flow, the bit-string and floating-point
      sub-opcodes, the NVC's `CLI`, `SEI`, `XB`, `XH`, `REV`, `MPYHW`; `recomp disasm` for looking
- [x] `rc-runtime::interp`: the whole instruction set with its flags, the FPU (single precision, its
      exceptions), the bit-string instructions (a word per step, interruptible), `HALT`, `TRAP`, `RETI`,
      `LDSR`/`STSR`, `CAXI`; the documented cycle counts **(open: the FPU's and bit strings' exact timings,
      the instruction cache's effect, wait states)**; the integer operations in `rc_abi::ops`, the executor
      `Machine::exec_op` shared with the lifted code
- [x] Memory map: VIP, VSU, hardware control, cartridge expansion, WRAM, cartridge RAM, cartridge ROM,
      mirrored over the 27-bit bus; word accesses as two halfwords; VIP byte-write quirks
- [x] Wait states: the game sets `WCR` to one ROM wait state at once; memory charged alike (decision log)
- [x] Interrupts and exceptions: the interrupt levels and their masks, regular, duplexed and fatal
      exceptions, the vectors at the top of the address space; tests on hand-assembled programs
- [x] `rc-hw::vip`: the drawing process (worlds 31 down to 0, normal, H-bias, affine and object worlds, the
      four object groups), the display timeline (frame clock, left and right pictures, two pairs),
      brightness, palettes, the registers and interrupts; frames the CPU drew itself shown from the frame
      buffers
- [x] VIP drawing time by content (`Vip::draw_cost`, from measurements on the hardware; decision log)
- [ ] VIP details: the column table and `REST`, `SBOUT`,
      mid-drawing changes **(open)**
- [x] `rc-hw::vsu`: five wave channels (the fifth with sweep and modulation) and noise, envelopes,
      intervals, the mixer and the high-pass filter; sound through an SDL audio stream with rate control;
      `RC_WAV` **(open: the output level, checked by ear)**
- [x] Timer (two tick rates; the interrupt acknowledged by disabling it, as the game does), the pad's
      hardware read and its interrupt, the link port's registers (no partner)
- [x] Cartridge RAM with the battery to `<user dir>/VBWarioLand.sav`, written a second after the game
      writes it and at the end **(open: its real size and width; 64 KiB kept)**
- [ ] Public test programs (fetched by a tool, pinned by hash, never committed): Pizza Gauntlet exists, as
      source only (needs a V810 assembler of our own; decision log)
- [x] The game boots interpreted: the precaution screen, the automatic-pause option, the file select, in
      colour from the pack (scripted Start presses), with sound
- [x] Into the first level by scripted input: walking, jumping, scrolling, an enemy, a life lost
- [x] A save made (a file begun at the file select writes the cartridge RAM) and loaded (the next start's
      file select shows the file as begun)
- [ ] Through the first level; played by hand
- [x] Scripted runs (`RC_INPUT`, `RC_FRAMES`, `RC_SCREENSHOT`), `RC_TRACE=state` and `RC_TRACE=pc`
- [x] Frame hashes (`RC_FRAMEHASH`), sessions recorded (`RC_RECORD`) and replayed (`RC_INPUT=@file`)
      identically, `RC_TRACE=code` for the discovery

### M2 – Find the code

- [x] Recursive descent from the reset vector, the traced interrupt entries, the seeds, call targets and
      everything the traces saw, keyed by ROM offset; problems (illegal opcodes, overlaps) reported
- [x] Jump tables (`JMP [reg]` targets) from the traces (80 sites with the first trace)
- [x] `recomp seeds`: the roots the traces add, in `games/vbwarioland/seeds.txt` (addresses only); with them
      the discovery finds all traced code without traces, and code lifted that way gives the same hashes
- [ ] Traces of a whole playthrough (played by hand), seeds from them
- [x] Code copied to WRAM: none in the sessions (every interpreted instruction is in ROM, inside a block where
      an interrupt returned); jump tables from the traces, kept as seeds **(open: the rest of the game)**
- [x] `codemap.json` (regions, code runs, entries, blocks, jump targets, problems: offsets and counts only);
      coverage per 64 KiB region (code, run by the traces, fill, other) from `recomp discover`

### M3 – Lift and build

- [x] `rc-emit-rust`: each instruction a call of the runtime's executor for its kind with the instruction
      as a constant (`Machine::exec_op::<K>`, the interpreter's own code); functions by entry, blocks as
      `loop { match }`, every block start in the dispatch table; eight shard crates; `recomp lift`
- [x] The dispatcher: a table by ROM halfword, the interpreter elsewhere (`RC_MODE`, `RC_TRACE=misses`)
- [x] The lifted program runs the recorded session into the first level (3500 frames) with **the same
      frame hashes as the interpreter**; 13 000 of 515 million instructions interpreted
- [x] Difftests of native code against the interpreter (`rc-emit-native/tests/difftest.rs`): 3000 random
      instructions of every kind native code does itself or reaches WRAM with, random registers, flags,
      timing and WRAM, the whole CPU state and WRAM compared (the code module is held to the interpreter
      by the session's hashes in the browser test)
- [ ] Difftests per instruction kind against hardware-documented results (lifted and interpreted share the
      executor, so they would test the executor, not the lifter: worth it with public test programs, M1)

### M4 – In game

- [ ] A playthrough lifted, misses logged and seeded until there are none in ROM code
- [x] Recorded sessions replayed on both and compared frame by frame (the first level's start)
- [x] The save format in full (docs/SAVES.md) and a save editor, `vbwlsave` (`games/vbwarioland-save`): every
      file, copy, sum and the header, values by name, every byte raw; its in-game test loads an edited save
- [ ] Saving and loading, every part of the game (played through)

### M5 – Performance

- [x] Measuring (`RC_PROFILE`: game, drawing, colours, host per frame)
- [x] The service inside lifted code (returns to the dispatcher only when control changes); the timer
      scheduled by its next zero; background rows drawn a cell at a time; colours only for the layers'
      pictures: lifted about 240 → 480–530 frames a second on the recorded session, hashes unchanged
- [x] Waiting loops skipped (`rc_runtime::idle`): a backward branch whose body only loads and computes, that
      ends two passes alike with nothing else between, adds the passes up to the next hardware event at once;
      in the executor, so both modes skip alike; the recorded session's hashes and instruction count are
      unchanged, 67 % of its cycles skipped (CPU time a frame, lifted: about 1000 → 700 µs)
- [x] The waiting loop that counts its passes in WRAM skipped too: a straight body whose stored words and
      what is computed from them are only moved and added to by immediates, with neither the branch's
      flags nor any address depending on them, and that grow alike pass after pass, skips up to the next
      event (stopping well short of a wrap or sign change); 80 % of the session's cycles skipped, hashes
      and instruction count unchanged; CPU time a frame: lifted 0.57 ms, native 0.6, interpreter 1.35
- [ ] Per-block cycle batching, constant addresses resolved at lift time; the VIP's drawing (now the largest
      part, ~1.8 ms a frame)

### M6 – Platform

- [x] SDL3 input: keyboard (both pads), gamepads (d-pad and sticks for both pads, the right trigger fast
      forward, their gyros), the device's gyros, the mouse tilt; full screen (F11, Alt+Enter); pacing by
      presentation (code done, checked on a Linux desktop without gyros only)
- [x] Settings file `WarioLandVirtualBoyRecomp.cfg` in the user directory: view, depth, colour, scale, full
      screen, integer scaling, volume; the command line over it
- [x] `show_fps` (off): the game's frames a second and the display's rate in the top left corner, in the
      window (the menu's letters, at the picture's scale) and the browser (the page test reads it); the
      menu scrolls (13 lines in sight, a bar at the right edge)
- [x] On a touch screen: Start and Select together open the menu, a menu button in the top right corner
      (as TechnoMageRecomp's pause button), the pad works the menu (A confirms, B goes back) and is drawn
      over it; Android's back button opens it (trapped, no longer ending the app), and the window is
      always the whole screen there (sticky immersive). The browser's pad opens its settings the same way
- [x] A settings menu over the game (`rc_platform::menu`, F1 or Back and Start; the game waits), drawn by
      the renderer over the game's place; changes apply at once, "save and close" writes the file;
      `fast_forward` and `menu` settings; the original (left eye, red) by default
- [x] Rumble (`rumble`, on by default, as WarioLand3Recomp's): the game module reads the sound driver's
      request bytes as the timer interrupt is taken (`rc_runtime::machine::IrqPeek`: the runtime takes
      interrupts in every back end; the same rumbles from the interpreter, lifted Rust and native code over
      a session) and rumbles on those that hit hard (`games/vbwarioland/src/rumble.rs`: Wario hurt, a life
      lost, Wario landing on an enemy or hitting a block from below, a block smashed); a gamepad's two motors
      (SDL, the browser's `vibrationActuator`), else on a touch screen the phone's vibrator (SDL's haptics,
      `navigator.vibrate`); not while fast forward runs, the menu is open or the game goes back
      **(open: the effects of a charge hitting an enemy, of the hats and the bosses)**
- [x] Rewind (`rewind`, off by default, as WarioLand3Recomp's): while R, the left trigger or the on-screen
      button below L is held, the game goes back a frame each frame (`rc_runtime::rewind`: the machine's
      state before every frame, the memory as differences between frames, about 3–5 KiB a frame, 32 MiB:
      some two minutes). Going back puts the state two frames before the one shown back and runs two
      frames from it (the VIP draws a picture in the frame before it shows it), so each frame shown is the
      game's own: over the recorded session the 300 frames shown going back are the 300 before, hash for
      hash, and the layers equal the frame buffers. Silent, no rumble, no saving while it runs; the
      cartridge RAM saved again afterwards when it went back before a save. The browser the same
      (`Player.frame(keys, back)`)
- [ ] Gamepads, touch, rumble and rewind tried by hand on devices **(open)**
- [x] Settings: the keyboard (by SDL's key names, several per button; gamepads by position need none), the
      tilt source (`auto`, `gyro`, `mouse`, `off`), vsync (off: one picture per game frame); `--tilt`,
      `--no-vsync`
- [x] Sound: an SDL audio stream at the VSU's rate (SDL converts), its rate nudged by the queue, volume
- [x] Touch in the native shell: the left pad (with diagonals), A, B, L, R, Start, Select drawn by the
      renderer over the picture, as on the browser page; shown with the first touch (`touch = false`: never)
      **(open: checked on a touch screen; the right pad, which the game may not use)**
- [ ] Gyros checked on devices: axes and signs per orientation, recentring **(open)**
- [x] Android: the surface let go in the background and made again from the window's new handles in the
      foreground (iOS keeps its layer) **(open: checked on a device)**
- [ ] Windows, Linux, macOS checked by hand; the OpenGL backend where Vulkan, D3D12 and Metal are missing

### M6b – Layers and colour

- [x] The VIP records, for every world it draws, its picture (shade, character and texel per pixel) into
      the atlas and a quad with its parallax (`GP − MP` for backgrounds); objects one quad each with their
      own parallax; a quad per eye where the eyes' pictures differ, one for both where they agree; equal to
      the frame buffers for every world type (unit tests)
- [x] Each eye from the layers equals the VIP's frame buffer pixel for pixel over a recorded session
      (`RC_CHECK_LAYERS`: the 3500 frames into the first level, 3300 of them from the layers); frames the CPU
      drew itself fall back to the frame buffer as one layer per eye
- [x] The layers view for pictures a game draws per eye: the left-only picture's disparity against the
      right-only pictures over it (the shift that lays most opaque pixels on one another) places it midway
      at half that depth (`Quad::layers_shift`, used by the layers view only)
- [x] Colour packs, step 1: tile colours by key, looked up when a character changes; unpainted pixels red;
      fades scale the colours by the shade's level against its brightest seen **(open: the pack's
      reference brightness)**
- [x] Step 2, the measured part: layer, palette and map cell colours (RESEARCH.md), chosen while the VIP
      draws (map cell, then palette, then layer, then the tile) and kept as a set number in the pixel tags
- [x] Step 2, per-character contexts (`VBGOCTX1`, measured): a shared sprite tile coloured as the sprite
      whose markers are drawn nearby (step 4)
- [x] The section of key and bitmap records: the pixels painted magenta, left to the mode's colours
      (the blocks); they take a teal per shade measured on VBoyColor's README picture (`AUTO`)
- [ ] Step 2, the rest: the reference brightness **(open)**
- [x] Colours taken when the VIP draws, not when the frame is shown (streamed poses flickered red); unpainted
      sprite pixels take their shade's colour from the sprite around them (step 5)
- [x] Tiles painted only in contexts take their most common colours where no context matches (the save
      points' panels); pixels the CPU drew after the VIP laid over the layers instead of showing the frame
      buffers (the intro was red in every other frame)
- [x] `flicker = blend`: pictures shown every other frame half transparent in every frame (the intro's
      beam, a hurt Wario), on by default; `original` as they are
- [x] Step 3: the right eye's own pictures take their left partner's colours (by place, kept per character
      texel; the title's figure: from about 15 000 red pixels to about 300)
- [x] Higher resolutions: not needed (decision log): tilt moves layers by fractions of a screen pixel already
- [x] The round font (`font`, on by default, menu ROUND FONT, the page's settings), as WarioLand3Recomp's:
      the status bar's and the save points' digits and colons found by a glyph table of character keys
      (`games/vbwarioland/assets/glyphs.txt`, 22 letters of 8 × 16) and drawn from M PLUS Rounded 1c at the
      window's resolution, in the frame's colours (ink, shadow, outline); a test at a save point with set
      totals (RENDERING.md, "Outline font")
- [x] Smooth motion (`interpolate`, on by default, menu SMOOTH MOTION, the page's settings), as
      WarioLand3Recomp's: worlds keep their window and scroll their content inside it (a margin of 8
      pixels drawn around it), objects found by index and moved as groups; drawn at every refresh a frame
      behind (the game's 50 frames a second on a 60 Hz display no longer jerk); tests on the GPU and over
      the first level's walk (RENDERING.md, "Smooth motion"). **Untested on a display faster than 60 Hz**
- [ ] The headings and the map's numbers from the font too (letters across cells, as WarioLand3Recomp's map
      names) **(open)**

### M6c – Wider views

As WarioLand3Recomp's M6c, without its zoom (the maintainer's call): the view's shape a setting, the
original's picture unchanged in the middle, the game's state only read.

- [x] Research (RESEARCH.md, "Wider views"): the planes are BG worlds on 512 × 512 rings filled a cell or
      two ahead; the levels' layout as layers (block map, blocks, size), 745 in the ROM and four in WRAM;
      the status bar a world of its own; levels scroll across and down; objects to 95 pixels beyond
      the screen
- [x] `Scene::view`, `compose_view`; the renderer draws the view (its placement, the background, the
      shader in view pixels; the menu over the screen's part); a GPU test against `compose_view`
- [x] `rc_hw::vip::Wide`: worlds with a game module's plane drawn across the view (the BG map on the
      screen, the plane beside it), the frame buffers the screen's only; other worlds and objects drawn
      on into the view while a level shows
- [x] `games/vbwarioland/src/wide.rs`: each world across the screen matched with its layer (kept while
      it agrees), its columns beside the screen built as the game builds them, the view stopped at the
      level's sides; shared with the browser player
- [x] Setting `aspect = original | 16:9 | 21:9 | window` (settings file, menu ASPECT, `--aspect`, the
      browser's settings); the window opens in the view's shape
- [x] Test over the scripted session (`tests/wide.rs`): the game's frames the same, the screen's part of
      the view the plain picture in every frame and either eye, the level beside it; frame hashes the
      same with and without a wide view; stages across and down looked at from several save points
- [x] The maintainer's report (the status bar moved with Wario, bars beside the picture now and then):
      the status bar stays in the view's middle; planes known by their BG map (the game renumbers its
      worlds); the room's list of layers decides each plane's layer (the look on screen is ambiguous,
      blank planes agree with dozens); `MX`'s whole halfword; a level narrower than the view in its
      middle; the view shown with the pictures drawn for it
- [x] Objects made, kept and drawn as far as the view reaches (as WarioLand3Recomp's; the maintainer's
      report: enemies did not appear beside the picture, objects vanished at the screen's edge, a
      sprite's part showed in the status bar's row): the game's limits found (RESEARCH.md), the runtime
      replaces their immediates (`Machine::set_patches`, the functions holding them interpreted),
      `wide::Objects`; held by a test (made 96 pixels further out, drawn beyond the screen); objects
      no longer move with the status bar
- [x] The other pairs of limits looked at (RESEARCH.md): kinds that end themselves, wake up or turn
      round by their place on the screen, the room's sprites and a breaking block's animation moved
      out too; the ring's writes (wrongly moved before) and the wrap left as they are
- [x] The start wide too (the maintainer, as WarioLand3Recomp's title): the title's hills and clouds go
      on beside the picture, its BG maps being whole planes the game only scrolls (`Wide::whole`, the
      VIP draws such a world across the view from the map as it wraps; `wide.rs` names the title's maps
      by the game's mode); the start's cave scenes were levels already. The forest by the waterfall,
      the file select and Wario's fall stay black beside the picture: their maps hold nothing beside
      the screen (RESEARCH.md). Held by `tests/wide.rs` (the title, and the start in full, not skipped:
      no world beside those pictures) and a VIP test against the screen scrolled there
- [ ] The limits of screens that do not scroll (boss stages, bonus games?) **(open)**
- [ ] A whole playthrough looked at in a wide view

### M7 – Converter and native platforms

- [x] `rc-convert`: a stored zip of our own (executables keep their mode); packages for Linux, Linux ARM64,
      Windows, Windows ARM64 (a folder with the program and `data/`) and macOS (an app bundle)
- [x] `recomp convert ROM --system S --shell TEMPLATE [--colorpack FILE | --no-colorpack]`: the dump and, if
      the player has it, the colour pack into the package's `data/` (their own copies, on their machine);
      checked end to end on Linux (unzip, run, play on the interpreter at about 500 frames a second)
- [x] Release workflow: on a version tag the templates (no lifted code, SDL3 static) and the converter for
      each system (not run yet: not pushed)
- [x] `rc-emit-native` (Cranelift): the Rust back end's functions and blocks as position-independent blobs
      (no relocations; the helpers come as an argument) for x86-64 System V and Windows and ARM64 Apple,
      Linux and Windows; register-only instructions and forward branches done in native code (flags as
      `rc_abi::ops`), the rest through the step helper (the executor); `rc_runtime::native` loads blobs
      into executable memory; `recomp native`, and `recomp convert` puts the code into every package but
      iOS's; loads and stores that hit WRAM in native code too. The recorded session gives the
      interpreter's frame hashes (also from an AppImage); CPU time a frame about 0.86 ms (interpreter 1.7,
      lifted Rust 0.7)
- [x] Native code on iOS: the shell reserves `__TEXT,__rcode` (24 MiB of zeros), the converter writes the
      blob into it (`rc_convert::macho`), the runtime runs it in place (`load_in_place`); the iOS code
      type-checked here
- [x] Native code run on ARM64 Linux, under QEMU's user mode (`tools/test-arm64`, built for
      aarch64-unknown-linux-musl and linked by `rust-lld`): the difftest's 3000 instructions as the
      interpreter's, and the recorded session with the converter's `arm64-linux` code, its 3500 frame
      hashes identical to the interpreter's
- [ ] Native code on ARM64 hardware (Apple, Android, Windows) and iOS built by CI
- [x] Templates (`recomp template`) and packages from them: AppImage (SquashFS writer of our own; runs
      here), Android APK (`tools/build-android`: SDL's `SDLActivity` compiled from SDL's source, the shell
      as `libmain.so`; built here, signed, verified by `apksigner`), iOS IPA, macOS universal binary in the
      release workflow; the writers come from WarioLand3Recomp
- [x] Licences in every package and on the page: `recomp licenses` collects, from `cargo metadata`, the
      licence texts of every crate the given packages link (their normal dependencies, and a library's
      source a build script compiles in, so SDL3 through sdl3-src), each text once with the crates that
      use it, after the project's MIT licence; `recomp template` puts them as `LICENSES.txt` into every
      template (beside the program, in the app bundles, in the APK's assets); `tools/build-web` writes
      the two modules' licences for the page, which links them. As WarioLand3Recomp's
- [x] The Windows program as a windowed one (no console window; started from a console, it writes to
      it) with its icon and version information: the build script draws the icon with the program's
      own icon code (`platform/src/icon.rs`, feature `exe-info`, part of `sdl-static`) and writes a
      `.res` the MSVC linker takes. Checked here: the resources written for `x86_64-pc-windows-msvc` (seven
      icon sizes, the version information), and the `.res` linked by `rust-lld` (as `lld-link`) into a
      small Windows test program run under Wine, where Windows' own `GetFileVersionInfoSizeW` and
      `ExtractIconExW` find the version information and the icon (none without the `.res`). The whole
      game (headless, `x86_64-pc-windows-msvc`, `rust-lld`) compiles and reaches the link with the `.res`
      and `/SUBSYSTEM:windows`; it stops only at Microsoft's import libraries and C runtime (`kernel32.lib`
      …, `msvcrt`), which come with Microsoft's SDK under its licence: the link itself is CI's (MSVC on
      GitHub's Windows runners), or `xwin` here once its licence is accepted As WarioLand3Recomp's
- [x] Windows packages as one `.exe`: the code, the dump, the colour pack and `LICENSES.txt` appended to
      the program (`rc_convert::bundle`, read by `rc_platform::bundle` wherever a file beside the program
      is read; `--licenses` prints them); tried here with the Linux program so filled: the files found
      inside, the frame hashes of the recorded session as the interpreter's (the Windows program itself
      untested). As WarioLand3Recomp's
- [x] Music by instruments (`music = instruments`, on by default), as WarioLand3Recomp's: the VSU's decoder
      (`rc_hw::music`: notes, bends, envelope, from the four plain wave channels; muted on the chip while
      they sound), `rc_platform::music` (`rustysynth`, the built-in GeneralUser GS subset or the player's
      `.sf2`), in the window and the browser; over the recorded session 672 notes and 506 bends, about as
      loud as the chip's channels, the frames unchanged. Each wave gets the instrument whose measured harmonics
      lie closest to its own (each candidate of the SoundFont played and measured at start); to tune
      it by ear, `music/instruments.toml` replaces it (patches by timbre, the bass's key, and by each
      game wave's id from `RC_MUSIC_LOG`), as WarioLand3Recomp's. Tuning by ear: the maintainer's
- [x] Render modes and colours as options (the maintainer's request): `view = 2d | anaglyph | cardboard |
      3d` (one eye; red/cyan; both eyes side by side for a Cardboard viewer; the layers with gyro
      parallax; the old names read too, right eye and cross-eyed no longer offered) and `palette = color |
      red | gray` (black and white in the renderer, at once; colour needs the pack at the start), in the
      window, its menu, the command line and the browser; the browser's start page always takes the
      colour pack (no choice there). Cardboard corrects for the viewer's lenses: the halves drawn into
      a texture, then bent inwards around each half's middle (`lens.wgsl`, the first Cardboard's
      coefficients 0.441 and 0.156, r = 0.8 at a half's side edges); not tried in a viewer
- [x] Developer lines in the menu (`developer`, off), as WarioLand3Recomp's developer page: SET COINS and
      SET LIVES in the game being played (WRAM and the file in the save, `vbwlsave::live_edit`; an
      in-game test sees the game keep them and save them), in the window and the browser
- [x] Developer: TELEPORT TO, as WarioLand3Recomp's: the first stage or any of the thirteen save points
      (the file's `room`, found by starting files in every room and `RC_WATCH`, SAVES.md "Rooms"), the
      console started again (`Machine::reset`) and Start pressed through to it; in the window, the browser
      and headless (`RC_TELEPORT`), a test for three rooms. Into a stage itself: from its save point, the
      elevator
- WarioLand3Recomp's features not taken over (2026-12-05), as they are the Color Game Boy's: the wider
  view and everything around it (objects beyond the screen, bars, rooms' sides, RC_VIEWHASH), the
  sprite limit (the VIP has none), the outline font and the translations drawn over the game's text (its
  glyph table; the translations are out there too), the game's language setting (this cartridge has a single language),
  smooth scrolling between frames (our layers come scrolled from the VIP: the scroll inside a world
  is not known to the host) and with it Android's request for 120 Hz, the tile atlas, its CPU
  smoothing and packs of tiles (our layers are whole worlds; smoothing is in the shader instead).
  "Improved by default" there: here the original stays the default (the maintainer's call for this
  game, 2026-12-03)
- [x] Smoothing (`smooth`, on by default): OmniScale in the layers' fragment shader (SameBoy's, through
      WarioLand3Recomp's port), in the window, render shots and the browser; a renderer test at 4×.
      Too slow for headless Firefox's software renderer at full speed (the page test switches it on
      and off again); no GPU measured yet
- [x] Saves as JSON (`VBWarioLand.json`, `vbwlsave::json`): every value by name, the header, other bytes
      by offset, `extra` for what the original cannot keep; the shell and the browser write it, read a raw
      `.sav` only without it; a JSON that cannot be read stops the game. The in-game test: the same memory
      and the same next save through JSON. As WarioLand3Recomp's
- [x] The browser player: a sound switch (remembered), a save file (the JSON exported, a JSON or raw
      `.sav` imported, checked, the game started again), the bar hiding after three seconds without the
      mouse, the canvas in the screen's own pixels (`device-pixel-content-box`); the page test clicks
      them through
- [x] Android's launcher icon: an adaptive icon in android/res (the SVG's shapes as vector drawables, the
      drawing inside the safe circle), compiled by aapt2 in tools/build-android; `aapt2 dump badging`
      names it. **Untested on a device**
- [ ] The APK and the IPA run on devices; iOS built by CI
- [x] The Nintendo Switch (homebrew), as WarioLand3Recomp's: `tools/build-switch` in devkitPro's image (SDL3
      with its Switch backend, std for `switch/aarch64-nintendo-switch-newlib.json` with WarioLand3Recomp's libc
      patch, the program as a static library), the code in its section `.text.rcode`, `rc_convert::nro`
      (the code in the section, the dump, the colour pack and the licences in the RomFS), the templates
      workflow's job `switch`, the page's button; the picture by SDL's renderer on the GPU
      (`rc_platform::screen`): it starts, draws, sounds, reads the pad and plays the first level
- [ ] The Switch on a console

### M8 – Browser

- [x] `vbwarioland-web`: the runtime, the hardware and the renderer (wgpu on WebGPU, else WebGL2) in one
      wasm-bindgen module; the game on the interpreter for now
- [x] `web/`: the player picks the dump; the page fetches the colour pack from the manifest's URL (CORS),
      checks its SHA-256 and keeps it in OPFS, or the player picks a `.vbcp`; the save in OPFS; tilt
      from `DeviceOrientationEvent` (with the permission iOS asks for) or the mouse; keyboard, gamepads,
      on-screen touch buttons; sound through an AudioWorklet; `tools/build-web`
- [x] `tools/web-test/run`: the recorded session in headless Firefox gives the native frame hashes
      (234 frames a second on the interpreter)
- [x] Pages workflow publishes the page with the templates of every system offered, built from the same
      commit (`templates.yml`, shared with the release); its run fails when one is missing
- [ ] Played by hand in Chrome and Firefox, on a phone with its gyro
- [x] `rc-emit-wasm`: the game's code made as WebAssembly on the page from the player's dump (0.6 s in
      Firefox), sharing the player module's memory and function table (`web/code.js`); register
      operations, forward branches and WRAM in the module, the rest through the runtime's helpers as
      native code does; the session's frame hashes as the native interpreter's, 233 frames a second
      against 192 interpreted. The converter outside a checkout and the page carry the seeds built in
- [x] The converter page (`convert.html`, `rc-web` in a worker): packages for every system of
      `platforms.json` from the site's templates (built with it by the Pages workflow), native
      code made with Cranelift in the browser; `tools/web-test/convert`: the page's package is byte for
      byte `recomp convert`'s (Linux, 8.9 s in Firefox)
- [x] One start page for every system, as WarioLand3Recomp's (`index.html`, `app.js`): the dump, colour,
      a button per system of `platforms.json`, "Play in this browser" among them; the player on
      `play.html` with a settings dialog (view, depth, colour, volume, on-screen buttons, fast forward);
      `tools/web-test/pages` drives both pages in headless Firefox, then the player once more on
      WebGL2 (WebGPU switched off) until its picture is drawn

### M9 – Release v1.0

- [x] Version 1.0.0 (`VERSION`, the workspace's crates), release notes with the known issues
      ([CHANGELOG.md](../CHANGELOG.md)), the README rewritten for players (what the game gets, how to start,
      the controls, the settings with their menu names and defaults, the user directory, saves, the known
      limitations, credits)
- [ ] Played through on every system (M4's playthrough by hand; the packages on devices)
- [ ] Tag `v1.0.0` on a commit CI built green (the release workflow builds the converters with every
      template)

## Performance

The Virtual Boy's V810 runs at 20 MHz with a 32-bit RISC instruction set: more work per frame than a Game Boy,
still small for any modern machine. The measures, roughly by their weight:

1. **Native code, no decoding.** Every ROM function lifted ahead of time.
2. **Cycles per block, one compare per block**, after the exact form is proven (M3 → M5).
3. **Idle time skipped.** `HALT` jumps to the next event; polling loops on VIP status or a variable an
   interrupt sets are recognised and skipped.
4. **Lazy hardware.** The VIP draws a frame's worlds when its drawing process would, not per pixel clock; the
   VSU fills its buffer once a frame or on a register write.
5. **Memory accesses resolved at lift time** where the address is known (`MOVHI`/`MOVEA` pairs build most
   addresses as constants): WRAM and ROM directly, I/O to its handler.
6. **Flags only where they are read.**
7. **Fewer trips through the dispatcher**: today every call and return goes through it (a table lookup);
   calls as host calls with a return check would save that, at the price of guest frames on the host stack
   (and the clean frame boundary the browser relies on): only if measurements ask for it.
8. **The picture once a frame**: the atlas rows in use go to the GPU once per game frame; the colours are
   made only for the layers' own pictures.

## Definition of done (per release)

- The game can be played to the end natively and in the browser, with and without the colour pack.
- Lifted and interpreted runs give identical frames for the scripted runs in `tools/`.
- Each eye drawn from the layers equals the VIP's own picture.
- No interpreter fallback in ROM code during a playthrough.
- The converter produces every package from the player's dump.
- Docs current: PLAN ticked, RESEARCH answered, TARGETS and the manifest in sync.

## Risks

| Risk | Impact | Plan |
|------|--------|------|
| Games that write the frame buffers with the CPU, or draw a picture per eye | no layers to separate | detect it per frame and show the frame buffer as one layer; per-eye pictures get a depth from their disparity (M6b) |
| The `.vbcp` format is only partly described | colour less exact than in VBoyColor (map cell, palette, per-character colours) | step by step from the public description and from measuring pack files; never from VBoyColor's GPL code; ask its author for a description under a permissive license **(open)** |
| The pinned pack moves or its host refuses CORS | the page cannot fetch it | pinned to a commit (immutable); the player can pick a `.vbcp` instead; CORS checked in CI from M8 on |
| Gyro axes differ by device and orientation | tilt in the wrong direction | orientation-aware mapping, a setting to invert, checked on devices (M6) |
| wgpu adapters without Vulkan, D3D12 or Metal | no picture | wgpu's OpenGL (GLES) backend as fallback, `renderer=opengl` setting as TechnoMageRecomp |
| SDL3 brings C (and Java on Android) | the "Rust only" rule | our sources stay Rust; SDL3 is a dependency built by its crate; its Java classes compiled by CI |
| Browser support | WebGPU missing (WebGL2 then), OPFS or AudioWorklet missing in old browsers | wgpu falls back to WebGL2; Chrome, Firefox and Safari current versions as targets, checked by hand |
| Copyright | the project's existence | no ROM, code, disassembly, artwork or colour pack in the repository or its downloads; the player converts their own dump on their own machine |

## Open questions

Tracked with answers in [RESEARCH.md](RESEARCH.md):

1. Does the game draw into the frame buffers with the CPU, use H-bias or affine worlds, per-eye pictures?
2. Its cartridge RAM: size, width, battery, how it saves.
3. Which instructions it uses (answered as far as traced: no FPU, no bit strings), and code it copies to WRAM.
4. The exact display rate and the VIP's timing that the game depends on.
5. The `.vbcp` sections after the tile records.
6. Save states: is there a point each frame with an empty host stack?

## Decision log

| Date | Decision |
|------|----------|
| 2026-12-03 | The project follows **WarioLand3Recomp** (and through it TechnoMageRecomp): MIT license, the workspace and crate layout, the manifest, the converter with CLI and browser page, the shell templates, CI and packaging, the conventions (`CLAUDE.md`, `CONTRIBUTING.md`, the commit rules). Platforms as `platforms.json` there. |
| 2026-12-03 | **SDL3 for input and output only, wgpu for the picture** (the maintainer's call). The 3D effect becomes layers with depth, drawn per eye or from a tilting viewpoint: that needs per-quad offsets, write masks for anaglyph and the same renderer in the browser, which SDL's renderer cannot give. wgpu is Rust and runs on Vulkan, Direct3D 12, Metal, OpenGL, WebGPU and WebGL2. The surface is made from SDL's native window handles (`raw-window-handle`); on Apple systems SDL's Metal view. SDL keeps everything else: events, input, gyros, sound, paths, and on Android and iOS the app's lifecycle. |
| 2026-12-03 | **The VIP's output is layers, its picture the reference**: the hardware's frame buffers stay the reference (frame hashes, difftests); for the screen the VIP also hands over its worlds and objects as quads with parallax over an atlas of their pictures (`rc_hw::scene`). `scene::compose` turns layers into an eye's picture as the hardware would, and the renderer must match it pixel for pixel at 1× (a test on a real adapter). First the worlds are rendered on the CPU into the atlas and the GPU only places them; drawing characters on the GPU waits until something needs it (larger than 1×). |
| 2026-12-03 | **Colour packs are VBoyColor's, fetched, never shipped**: VBoyColor (GPL-3.0) publishes a `.vbcp` per game. The manifest pins ours by a raw URL at a fixed commit, size and SHA-256; its host sends `Access-Control-Allow-Origin: *` (checked 2026-12-02), so the browser page fetches it too. The CLI downloads with curl as TechnoMageRecomp's `recomp download`. A pack goes into a package only on the player's machine, as the ROM does. |
| 2026-12-03 | **The `.vbcp` reader is clean-room**: written from the format's public description (`docs/COLOR_PACKS.md` in VBoyColor) and from measuring pack files, never from VBoyColor's source, which is GPL-3.0 while this project is MIT. Findings are recorded in RESEARCH.md with how they were measured. |
| 2026-12-03 | **The browser draws with the same renderer**, and runs as one wasm-bindgen module (runtime, hardware, renderer): unlike the sister projects no JSPI is needed, because a frame returns with nothing of the guest on the host's stack (lifted code never nests guest calls). This replaces the earlier plan of a JSPI runtime module beside a renderer module. |
| 2026-12-03 | **Pacing by presentation**: the surface presents with the display (FIFO, no tearing); a game frame lasts 20 ms and is presented as often as the display refreshes in that time, each time with the current tilt, so the layers follow the gyro at the display's rate while the game runs at the Virtual Boy's. Sound rate control as WarioLand3Recomp keeps the two clocks together. |
| 2026-12-03 | **The interpreter first** (M1), as in WarioLand3Recomp: the reference for difftests and frame comparisons, the source of run traces, the fallback for code in RAM. |
| 2026-12-03 | **The timer's interrupt is a request, not the zero status**: the game acknowledges it by writing `TCR` with the interrupt disabled and never clears the zero status; tying the request to the status re-entered the handler forever. The request is raised when the counter reaches zero and cleared by that write or by Z-Stat-Clr. |
| 2026-12-03 | **Layers are drawn from the same snapshot as the frame buffers**: the VIP draws a game frame at once when it starts (the drawing's status bits and row groups still follow the timeline), so layers and frame buffers always agree. Changes a game makes while the hardware draws are not seen **(open: whether this game makes any)**. |
| 2026-12-03 | **One executor, generic over the instruction kind**: `Machine::exec_op::<K>` holds the semantics; the interpreter dispatches to it, the lifted code calls it with the decoded instruction as a constant, so each kind is compiled once per shard and folded to that instruction. Lifted and interpreted code cannot differ in what an instruction does, only in control flow, which the frame hashes check. |
| 2026-12-03 | **Interrupts checked where acceptance can change** (after the hardware catches up, register writes, PSW changes), in both modes: exactly as checking after every instruction, cheaper. Lifted code does the runtime's service itself and returns only when control changes, so it seldom resumes mid-block on the interpreter. |
| 2026-12-03 | **Code by ROM offset**: the Virtual Boy has no banks; ROM is mirrored over its area, so the discovery, the lifted code's table and the seeds key code by its offset in the image. Lifted code runs in whichever mirror the CPU uses (the game uses `0xFFF…`); seeds written by `recomp seeds` use the `0x07…` mirror. |
| 2026-12-03 | **Every guest call through the dispatcher**: lifted `JAL` and `JMP [r31]` leave the function; the dispatcher enters the target from its table. No guest frame is ever on the host stack, so a frame always returns cleanly (no JSPI in the browser) and stack tricks need no special case. |
| 2026-12-03 | **Packages run the interpreter until the converter makes native code**: a template is the shell without lifted code; the converter adds the player's dump and colour pack. At about 500 frames a second natively, the interpreter is fast enough to play; native code from Cranelift (M7) is for battery and speed, not to make the game playable. |
| 2026-12-03 | **Seeds instead of traces for the converter**: `recomp seeds` writes the roots the traces add; addresses only, so `seeds.txt` is committed (as WarioLand3Recomp's). |
| 2026-12-03 | **Wait states: memory charged alike.** The game sets `WCR` to 1 (the ROM at one wait state) about 13 ms after power on and keeps it; cartridge RAM has one wait state for good, as WRAM does (public notes of the community). From then on all memory the game touches has the same access time, which the cycle counts charge; the first 13 ms at the ROM's default two wait states are not modelled (it would have to reach every back end, native code included, for no lasting effect). |
| 2026-12-03 | **The VIP's drawing time from published measurements** (skyfloogle's "VIP timing", taken on the hardware): a base for the frame, then per world by kind and per object by strip (`Vip::draw_cost`); the small per-strip corrections are left out, and a drawing is capped before the next frame (the hardware would run into it with TIMEERR). |
| 2026-12-03 | **Public test programs**: Pizza Gauntlet (a V810 CPU test, git.virtual-boy.com) is the only one found: assembly source, no licence, no built ROM; using it needs a V810 assembler of our own (open). |
| 2026-12-03 | **Native code exact by construction**: every instruction native code does not do itself goes through the executor; what it does itself (register operations, forward branches, WRAM loads and stores) mirrors `exec_op` and `rc_abi::ops`, and the service is due only by `cycles` in between (helpers keep `Cpu::deadline`). The frame hashes of the recorded session check all three back ends against each other. |
| 2026-12-03 | **No layers drawn larger than 1×**: the renderer places quads in output pixels, so tilt already moves the layers smoothly at any window size; drawing the characters larger would add only detail the pixel art does not have. |
| 2026-12-03 | **macOS and iOS switched off** (the maintainer's call): `platforms.json` marks them off; the converter (command line and page) refuses them, the release workflow and CI skip their jobs. Their code stays (the app bundle, the IPA with native code in the program's section), so switching them on is that file and the workflows' marked lines. |
| 2026-12-03 | **The original by default** (the maintainer's call): out of the box one eye's picture as the hardware draws it, in red; the stereo views, the layers view, colour, fast forward, the touch buttons and the menu are settings (fast forward, touch and the menu on, as they change nothing of the game). A settings menu over the game (F1, Back and Start), as WarioLand3Recomp's. |
| 2026-12-03 | **One start page for every system** (as WarioLand3Recomp's): the browser site's first page picks the dump and offers every system `platforms.json` switches on, playing in the browser among them; the player is a page of its own with the same settings as the window's menu, as far as a browser has them. |
| 2026-12-05 | **Four render modes, three palettes; the colour pack always in the browser** (the maintainer's request): 2D, anaglyph, Cardboard and 3D are the modes offered, colour (the default), red and black and white the palettes. The start page no longer asks about the pack: packages and the browser always carry it, and red or black and white are chosen in the game. |
| 2026-12-05 | **The Windows link is CI's; the instruments are tuned by ear** (the maintainer's calls): Microsoft's libraries are not fetched here (no licence accepted for them), the release workflow links the program with MSVC; the maintainer listens to the measured instrument choice and tunes it with `music/instruments.toml`. |
| 2026-12-05 | **Improved by default, every change a setting** (following WarioLand3Recomp's change of 2026-12-04, the maintainer's call there; it replaces "the original by default" of 2026-12-03 below): `smooth` and `music = instruments` start on, the counterparts of WarioLand3Recomp's smoothed tiles and instruments. Its wider view, outline font, smooth scrolling and sprite limit have none here; the view stays one eye and colour off (the views are the player's choice, the colour pack a download). Headless runs without a settings file keep the original (`Settings::original`). |
| 2026-12-05 | **Music by instruments** (WarioLand3Recomp's M6d; on by default since the entry above). The decoder reads the VSU's channel state at every sample rather than its register writes (the VSU's channels hold a frequency and an envelope, no length counters to follow); a slide bends the sounding note, a channel started again is a new note. The fifth channel and the noise stay the chip's (the game's effects). The same SoundFont subset as WarioLand3Recomp's: the map uses only its programs, so the file is the same (held to its checksum by the audit). |
| 2026-12-05 | **Smoothing on the GPU** (WarioLand3Recomp's `tiles = smooth` by OmniScale): there it smooths cached 8 × 8 tiles on the CPU at the size a screen pixel is shown at; here the layers are whole worlds redrawn every frame, so the layers' fragment shader does it per output pixel (as SameBoy's own shader), sampling only the quad's texels. Off by default (not the original). |
| 2026-12-05 | **Saves as JSON** (as WarioLand3Recomp's): the shell and the page write `VBWarioLand.json`, made from the cartridge RAM at every save and back into it at start, and read the raw `.sav` only when there is no JSON. Names for every known value, the bytes whose meaning is open by their byte (`b16`–`b21`), `other` for the rest, so nothing the game reads is lost; one copy of each file (the one the game takes) rather than all eight, since the copies only guard against a write cut off, which the shell's write-and-rename already prevents. `extra` holds what the original has no room for and is kept as found. |
| 2026-12-05 | **Rumble from the game's sound effects, read as the timer interrupt is taken** (as WarioLand3Recomp's, the maintainer's call there: on by default, gamepads and phones): the game has no rumble, but each thing that hits hard has its sound, asked for by number in one of four WRAM bytes that the sound driver (the timer interrupt) plays and clears. Native code reaches WRAM without the runtime, so the bytes are read where every back end goes through it: as the interrupt is taken (`IrqPeek`, general; the bytes, numbers and strengths in the game module). WarioLand3Recomp watches its sound stub's bank switch instead; here there are no banks. |
| 2026-12-05 | **Rewind by running frames again from kept states** (as WarioLand3Recomp's: a setting, off by default, a key, the left trigger and a touch button held to go back): a state before every frame (the buttons set) is everything a frame depends on; going back puts one back and runs frames from it, so the frame shown is drawn as the game drew it (its layers and colours) instead of keeping pictures. Simpler than there: a frame returns with nothing of the guest on the host's stack, so states are taken and put back between frames. The VIP draws a picture at the start of the frame before it shows it, so a step back runs two frames from the state two back; the frame buffers are left out of the states (the first of the two draws them again). The memory as the XOR of neighbouring frames, runs of equal bytes left out: 3–5 KiB a frame instead of 352 KiB. |
| 2026-12-05 | **`flicker = blend` on by default** (improved by default, entry below): at 50 Hz the Virtual Boy shows a picture drawn every other frame as half transparent; a host display repeats frames unevenly and it flickers instead. Detected from the pictures (a world at the same place, an object's area), not from addresses of the game, so the runtime stays general; headless runs keep the original. |
| 2026-12-05 | **Colour where the pack has none, for sprites only** (steps 4–5): the public description leaves unpainted pixels in the mode's colours, but the pack lacks some of the poses the game streams, and red patches on a coloured Wario (changing with his steps) look like a fault. A sprite's unpainted texel takes the colour its shade has nearby in the same sprite, as the description's rule for tiles painted two ways does; backgrounds keep the red, as the pack leaves it. Pack colours are taken when the VIP draws (a snapshot per atlas texel), which costs a pass over the atlas while drawing, and fixes colours looked up for bytes the game had since replaced. |
| 2026-12-05 | **The Windows program's icon drawn at build time** (as WarioLand3Recomp's, which renders its SVG with `resvg`): the build script includes the program's own icon code (`#[path]`, std only) and writes the icon and version resources as a `.res` itself, so no copy of the icon, no resource compiler and no new dependency. |
| 2026-12-05 | **A Windows package is one `.exe`** (as WarioLand3Recomp's, instead of a zip with `data/`): the converter appends the files to the template's program (a directory and a trailer at the end, `rc_convert::bundle`), and the program reads them from its own file before looking beside it. Windows ignores bytes after the last section, so nothing in the PE is rewritten and the converter page does it as well; a signature on the shell would not survive (the shells are not signed). |
| 2026-12-03 | **The page builds its own templates** (as WarioLand3Recomp's): the shells' jobs moved into a reusable `templates.yml`, called by the Pages workflow on every push to main and by the release. Slower Pages runs (each system's runner), but the page offers what `platforms.json` offers without a release existing, from the same commit; the Pages run fails when a template is missing. |
| 2026-12-05 | **Wider views from the levels' layout** (the maintainer's request, as WarioLand3Recomp's, without zoom): the BG maps hold only a cell or two ahead of the screen, so the planes beside it are built from the level layers the game builds its columns from, read from ROM and WRAM; which layer a world shows is found by comparing its cells on screen (the game keeps no list of them where it was found). The setting is `aspect`, as `view` names the render mode here. Only the layers reach beyond the screen: the frame buffers, and with them the frame hashes, stay the hardware's. The status bar stays on the screen; screens without a level are black beside the picture, as the Virtual Boy's background. |
| 2026-12-05 | **The status bar stays in the view's middle** (the maintainer's report: it moved with Wario): at a level's side the screen moves off the view's middle, and the status bar with it; now pictures that do not scroll beside the level's rows are drawn in the view's middle, as the VIP draws (it knows the worlds as they are then). |
| 2026-12-05 | **The wider view changes the game's objects** (the maintainer's choice, as WarioLand3Recomp's): with a view wider than the screen the game's limits for making, keeping and drawing objects move out (making and keeping by half the extra width, so enemies keep their distance to the view's sides; drawing by all of it). The limits are immediates in the code: the runtime replaces them by address (`Machine::set_patches`) and runs the functions holding them on the interpreter, which keeps the lifted, native and WebAssembly code as they are and costs some 240 interpreted instructions a frame. Part of the view, no setting of its own; with the original's view nothing changes. |
| 2026-12-05 | **Colours where the pack paints nothing** (the maintainer's reports: the second stage, a side room, the bonus game, Wario on the far plane were red): the pinned pack leaves whole rooms and some poses unpainted, and red among the pack's colours looks broken. With `palette = color` such pixels take colours by shade, a world's by its depth and an object's by its palette, as VBoyColor's Auto mode is described (colours of our own); `red` stays the original. |
| 2026-12-05 | **The round font, for the digits** (the maintainer: "the ttf font like in warioland3 for simple fonts, like the status bar and the stats between levels"): as WarioLand3Recomp's, but the VIP finds the letters in its worlds by a glyph table of character keys and the renderer draws them at the window's resolution over the cells (their background filled in its copy of the atlas only, so screenshots and the frame hashes stay the original's). The built-in font is WarioLand3Recomp's cut of M PLUS Rounded 1c, which has no times sign: that stays the game's. On by default, as there. |
| 2026-12-05 | **macOS and iOS switched on again** (the maintainer's call): `platforms.json` offers them, the converter (command line and page) makes their packages, CI checks on macOS and the templates workflow builds the macOS shell and the IPA (with WarioLand3Recomp's one minimum iOS for Rust and SDL3, 14.0). Not yet built by CI here nor run on a Mac or a device. |
| 2026-12-05 | **Fills among unpainted pixels; planes with every world's rows** (the maintainer's screenshot of the second stage: blue gray squares in the far background, a black rectangle beside it): a plain fill the pack paints only on the save points' panels took its fallback colour inside the unpainted far background; it now takes the colours by depth where almost nothing around it is painted (the panels stay pixel for pixel). The far background shows one BG map in two worlds (its upper rows plain, its lower ones with H-bias); the wider view's plane had only the lower rows. The blocks' sand corner is the pack's own (a chipped corner in the original). |
| 2026-12-05 | **Smooth motion as the layers' motion** (the maintainer: "smooth animations like warioland3"): the game's 50 frames a second on 60 Hz displays showed every fifth twice. As WarioLand3Recomp, drawn a frame behind at every refresh; here the VIP knows each world's window and content and each object's index, so the renderer moves quads and scrolls their texels (into a margin drawn around each window) instead of composing pictures again. Objects that touch move as one, by their parts' most common step. On by default, as there; headless and screenshots keep the frames. |
| 2026-12-05 | **Smooth motion: objects by character, groups by majority** (the maintainer: the Nintendo logo on the title, the switch and the bats on the file select shook): the logo's objects change indices with others every frame and Wario's club changes its pose, which matching by index (and a group's most common step, however few made it) took for steps of up to 16 pixels. An object is now found by its character (at its index, else the nearest), a group moves only by a step more than half its parts made, and a step back to where it was two frames ago stays as it is. |
| 2026-12-05 | **The Nintendo Switch, with SDL's renderer on the GPU** (the maintainer: "port to switch, as WarioLand3Recomp"; "hw renderer if you use SDL as the renderer"): wgpu builds its GLES backend for Windows, Linux, Android and FreeBSD only and loads EGL dynamically, which homebrew cannot do; patching wgpu-core and wgpu-hal for Horizon was judged too uncertain. So on the Switch alone SDL draws: its renderer copies each quad of the scene from the atlas texture to its place, as the wgpu renderer does (parallax, tilt, smooth motion, anaglyph through two textures); the outline font and OmniScale are wgpu's. Everything else as WarioLand3Recomp's: SDL3 with neomody77's Switch backend, std on a target of our own with its libc patch, the code in the program's text segment (no executable memory for homebrew), the dump and the colour pack in the RomFS. On the Switch the pixels are drawn as they are by default (the maintainer's request, as WarioLand3Recomp's `tiles = plain` there). |
| 2026-12-05 | **WebGL2 checked by the page test; renderer errors shown** (the maintainer's report: a black screen in the browser): browsers without WebGPU get wgpu on WebGL2, which refused the renderer twice: OmniScale's `countOneBits` (GLSL ES 3.00 has no `bitCount`; now counted by hand) and the overlay's 8-byte uniform (WebGL2 binds them in 16-byte rows; padded). The panic inside `create` left its promise waiting on a black canvas; the renderer is now made in an error scope, so the page says why it could not start, and panics reach the console with their message. Firefox with WebGPU, which the page test used, accepts both, so `tools/web-test/pages` runs the player again with WebGPU off and checks that a picture is drawn. |
| 2026-12-05 | **The title wide from its own BG maps** (the maintainer: the intro wide too, as WarioLand3Recomp's title): the title's planes are whole in their BG maps (written once, scrolled each at its speed, never written while the title shows), so beside the screen they are the maps as they wrap, read by the VIP as it draws (`Wide::whole`: no copy that could be a frame stale); the game module names them by the game's mode (2) and keeps them after it only while a map stays as it was. The forest scene by the waterfall is a picture the size of the screen (its maps blank beside it): black there, as screens without a level, rather than a continuation made up. |
| 2026-12-06 | **The stray store at address 0 left out in colour** (the maintainer: a red pixel flickering at the top left): the game writes a counter through a null pointer into the left frame buffer's first byte, which the layers took for the CPU's drawing. With a colour pack those bytes are not laid over the layers (the game module names them, `Vip::stray_stores`); `palette = red` keeps the original's four red pixels. The frame buffers and their hashes are unchanged. |
| 2026-12-06 | **Only the eyes the view shows, drawn** (the maintainer: the Switch at 15–20 frames a second): the VIP drew both eyes' layers whatever the view; a view of one eye now asks for one (`Vip::eyes_shown`), about a third less work a frame, the picture unchanged; headless runs and the hashes keep both. On the Switch adaptive vsync, smooth motion off by default (its margins). Measuring on the Switch: `show_fps` writes where the time goes into `log.txt`. |
| 2026-12-06 | **The layers on several cores, the colours cheaper** (the maintainer: the Switch at 20 frames a second, 30 in red): colour step 5 keeps its answers by what its search saw, fill sets looked up once a frame, the colour loop on row slices (−40 % on the PC); the Switch uploads only the atlas's changed rectangles (in the emulator 17–19 → 1–3 ms a picture); the worlds' pictures, the snapshot and the colours spread over a rayon pool (`rc_hw::parallel`, `threads`), pinned to the Switch's three cores. Results put together in order: every picture the same with one thread or three. A pool rather than threads every frame: starting threads on the Switch cost more than the work. |
