# Changelog

## Unreleased

- **Nintendo Switch** (homebrew), as WarioLand3Recomp's: the converter (`recomp convert --system switch`,
  and the page) builds one `.nro` with the game's native code inside the program (no JIT) and your dump and
  the colour pack in its RomFS; SDL3 with a Switch backend, Rust's std built for the Switch. The layers are
  drawn on the GPU by SDL's renderer there (smooth motion and the views included; the pixels as they are by
  default, no round font). Saves and settings in `sdmc:/switch/WarioLandVirtualBoyRecomp/`. Tried in an
  emulator only so far.
- iOS and macOS: clang's runtime library linked for SDL3 (the iOS shell did not link on CI).

## 1.0.0 (2026-12-05)

The first release: *Virtual Boy Wario Land* (1995) as a native program for Windows, Linux, macOS, Android and
iOS, and in the browser, built from your own cartridge dump `Virtual Boy Wario Land (Japan, USA)`.

### The game

- The game's code recompiled ahead of time: to Rust, to native code (Cranelift, made by the converter on your
  machine or page) and to WebAssembly (in the browser), on a Rust replacement for the Virtual Boy (the V810
  CPU with its floating point, the VIP, the VSU, the timer, the controller, the cartridge's saves), each held
  frame for frame to the runtime's own interpreter. Waiting loops skipped exactly; the VIP's drawing time by
  what it draws.
- Packages for Windows (one `.exe`, x86-64 and ARM64), Linux (AppImage, x86-64 and ARM64), macOS (an app),
  Android (APK) and iOS (an IPA to sideload); the converter as a program (`recomp convert`) and as a page that
  also plays the game in the browser. The dump never leaves your machine.

### Around it, every one a setting

- The 3D picture as layers with their depth, drawn by wgpu: one eye as the hardware draws it, anaglyph,
  Cardboard (side by side, with the lenses' correction), cross-eyed, or one picture whose layers move apart as
  you tilt a phone or a gamepad with a gyro, or move the mouse.
- Colour from VBoyColor's hand-painted colour pack, fetched and checked by the converter and the page (never
  shipped): the tiles' colours, their colours by map cell, palette and layer, a sprite's colours on tiles it
  shares, the right eye's own pictures from the left's; what the pack does not paint in colours by its depth;
  red or black and white instead.
- Widescreen (16:9, 21:9, as wide as the window): the level goes on beside the original picture, the status
  bar stays in the middle, enemies and objects made and kept as far as the view reaches.
- Smooth motion: scrolling and figures drawn between the game's 50 frames a second at every refresh.
- The pixels smoothed by OmniScale at the screen's size; the status bar's and the save points' digits in a
  round outline font.
- Pictures the game shows every other frame blended, as the Virtual Boy shows them.
- Music by instruments: the music read note by note from the sound chip, played by a built-in SoundFont
  (GeneralUser GS's instruments) or one of your own.
- Fast forward; rewind (off by default); gamepads with rumble; touch controls; full screen.
- A settings menu over the game (F1), the settings file with explanations.
- Saves as readable JSON (`VBWarioLand.json`), an emulator's `.sav` read; `vbwlsave` to show and edit them.
- A developer menu: set the coins and the lives, teleport to the start or any of the thirteen save points.

### Known limitations

- Not yet played through from start to end; the Windows, macOS, Android and iOS packages and browsers other
  than Firefox have had the least testing.
- The colour pack does not paint every room and pose: those get colours by their depth.
- Widescreen: screens that do not scroll stay as they are.
- Smooth motion untested on displays faster than 60 Hz.
