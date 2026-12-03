# WarioLandVirtualBoyRecomp – orientation for a new working session

Static recompilation of Nintendo's *Virtual Boy Wario Land* (1995) into native code, on a Rust runtime that
replaces the Virtual Boy's hardware, with **SDL3 for input and output only** and **wgpu for the picture**: the
VIP's worlds become layers with depth (per eye, anaglyph, side by side, or tilted by a gyro), coloured by
VBoyColor's colour packs. Seventh project on the toolchain of `../WarioLand3Recomp` (the template for this one)
and `../TechnoMageRecomp` (github.com/GameRecomp). Start here, then read `docs/PLAN.md` (milestones, decision
log), `docs/ARCHITECTURE.md`, `docs/RENDERING.md`, `docs/RESEARCH.md` and `docs/TARGETS.md`.

## State (2026-12-03)

M1 nearly done: the interpreter and the whole Virtual Boy play the game into its first level (scripted),
in colour, with sound; a save is made and loaded. M2/M3: `recomp discover|seeds|lift` (seeds.txt lets the
discovery find all code without traces; `codemap.json` and coverage per region); lifted code gives the same
frame hashes as the interpreter. M5: waiting loops skipped exactly (`rc_runtime::idle`). M6b: the layers
equal the frame buffers over a session (`RC_CHECK_LAYERS`); colour step 3 (the right eye's own pictures).
M8: the browser player gives the native hashes in headless Firefox. M7: `recomp convert` makes zips for
Linux, Windows and macOS; a release workflow builds the templates. M6: settings (keys, tilt source, vsync),
touch buttons drawn by the renderer. The recorded session lives in `traces/` (git-ignored: make it again
with the `RC_INPUT` script in RESEARCH.md if it is gone). Next: a whole playthrough traced and seeded
(M2/M4), Android and iOS packages, `rc-emit-native` and `rc-emit-wasm`, colour pack step 2, the VIP's
drawing time, CI on GitHub (not pushed yet).

```sh
cargo run -p rc-cli -- info orig/*.vb
cargo run -p rc-cli -- colorpack fetch        # the pinned .vbcp into orig/
cargo run --release -p vbwarioland -- --view anaglyph   # SDL3 window, wgpu
RC_INPUT=200:s:5 RC_SCREENSHOT=/tmp/a.png@400 cargo run --release -p vbwarioland -- --headless --frames 401
cargo run --release -p rc-cli -- lift orig/*.vb   # lifted code into generated/ (from seeds.txt)
tools/web-test/run                            # the browser build against the native frame hashes
tools/audit.sh                                # what the pre-commit hook runs
```

## Facts that matter

- Input (git-ignored, in `orig/`): the player's dump `Virtual Boy Wario Land (Japan, USA)`, 2 MiB, SHA-256
  `abfb74c9…214c7198`, and the colour pack (`.vbcp`). **Not abandonware**: nothing ships the ROM; the converter
  takes the player's own file.
- The colour pack is VBoyColor's (**GPL-3.0**; this project is MIT): pinned by URL at a commit and SHA-256,
  fetched (CORS allowed), never committed or shipped. `rc-colorpack` is **clean-room**: never read or port
  VBoyColor's code; measure pack files and use its public `docs/COLOR_PACKS.md` only.
- The tile key of a pack is FNV-1a over the character's 16 bytes (measured, docs/RESEARCH.md).
- No banks: functions by address; ROM is mirrored over `0x0700_0000..0x0800_0000`, reset at `0xFFFF_FFF0`.
- The VIP's output is `rc_hw::scene::Scene` (layers with parallax); its frame buffers stay the reference.
- Lifted and interpreted code share the executor (`Machine::exec_op::<K>`); the frame hashes
  (`RC_FRAMEHASH`) of a recorded session must stay identical in both modes after every change.
- The guest runs on the main thread; `Machine::run_frame` runs one 20 ms display frame and returns with no
  guest frame on the host stack (every guest call goes through the dispatcher), so the browser needs no JSPI.
- Packages and the browser run the interpreter (generated code is never shipped); `seeds.txt` (addresses
  only, committed) lets the discovery find all code without traces.

## Conventions (same as the sister projects)

- **Rust only** for our sources: no C/C++/assembly/Java; SDL3 is the one C dependency, built by `sdl3-sys`.
  `tools/audit.sh` refuses such sources and every cartridge, colour pack, save or archive file.
- Recompiler, runtime and hardware stay general; game-specific behaviour goes into `games/vbwarioland/`.
- Never commit, upload or paste the ROM, the colour pack, generated code, traces, captures, disassembly or
  decompiled code. Addresses and behaviour described in our own words are fine.
- Every source file starts with `SPDX-License-Identifier: MIT`; no absolute home paths.
- Docs, code and comments in English (the maintainer writes in German).
- Commits in logical steps; author **and** committer `TerminShock <357108427+TerminShock@users.noreply.github.com>`
  (as in the initial commit). Never the local git identity. Messages describe the change only: no AI tools, models
  or attribution trailers (`tools/hooks/commit-msg` enforces it).
- No personal data anywhere in the repository.
- Keep the docs current: tick `docs/PLAN.md`, findings to `docs/RESEARCH.md` (unknowns **(open)**), decisions to
  the decision log, new dumps and packs to `docs/TARGETS.md` and the manifest first.
