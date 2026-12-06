# WarioLandVirtualBoyRecomp

<p align="center"><img src="tools/icons/vbwarioland.svg" width="128" height="128" alt=""></p>

<p align="center"><b><i>Virtual Boy Wario Land</i> (1995), rebuilt as a native program:<br>
in colour, in 3D on any screen, widescreen, smooth, its music played by real instruments.</b></p>

<p align="center"><b>→ <a href="https://gamerecomp.github.io/WarioLandVirtualBoyRecomp/">Open the converter in your browser</a> ←</b><br>
Give it your own cartridge dump: it builds the game for Windows, Linux, macOS, Android, iOS or the Nintendo Switch (homebrew), or plays it right there.</p>

> Unofficial fan project, not affiliated with or endorsed by Nintendo. This repository contains **no game code
> and no game data**: you need your own dump of the cartridge.

## What it is

WarioLandVirtualBoyRecomp is not an emulator. The game's own code is translated ahead of time ("static
recompilation") into native code and runs on a small replacement for the Virtual Boy's hardware, written in
Rust, with SDL3 for the window, input and sound and wgpu for the picture. The game plays as on the console,
frame for frame; around it comes what the console could not do:

- **No headset needed**: the Virtual Boy's 3D picture is kept as layers with their depth. Play it as one eye
  sees it, with red/cyan glasses, in a Cardboard viewer, or as one picture whose layers move apart as you tilt
  your phone or move the mouse.
- **In colour**: the hand-painted colour pack of [VBoyColor](https://github.com/yuk27/VBoyColor), fetched for
  you; what it does not paint gets colours by its depth instead of the original red.
- **Widescreen**: 16:9, 21:9 or as wide as your window, the level going on beside the original picture, the
  status bar in the middle, enemies and objects alive as far as you can see.
- **Smooth**: scrolling and figures drawn between the game's 50 frames a second at every refresh of your
  display, the pixels enlarged smoothly (OmniScale) at your screen's resolution, the status bar's digits in a
  round outline font, pictures the game shows every other frame blended as the Virtual Boy shows them.
- **Music by instruments**: the game's music read note by note from the sound chip and played by a
  SoundFont's instruments (one comes built in); the sound effects stay the chip's.
- **Comfort**: readable saves, fast forward and rewind, gamepads with rumble, touch controls, a settings menu
  over the game.

Every one of these is a setting. Switched off, you get the original: one eye's 384 × 224 picture in red, and
the chip's sound.

## Getting started

**You need** the cartridge's dump `VirtualBoyWarioLand.vb` (*Virtual Boy Wario Land (Japan, USA)*, 2 MiB,
SHA-256 `abfb74c9…214c7198`). It is checked by its checksum, no other file is accepted, and it never leaves
your machine.

**In the browser** (easiest): open the [converter page](https://gamerecomp.github.io/WarioLandVirtualBoyRecomp/),
choose your dump, then

- **play in the browser**: the game is converted and kept in your browser, ready for the next time; or
- **build for your system**: Windows (`.exe`, x86-64 or ARM64), Linux (AppImage, x86-64 or ARM64), macOS (an
  app), Android (APK), iOS (an IPA to sideload) or the Nintendo Switch (a homebrew `.nro`): one file that runs
  as it is.

The page fetches the colour pack from VBoyColor's repository and checks it; nothing else to download.

**On your machine**: download the converter for your system from the
[releases](https://github.com/GameRecomp/WarioLandVirtualBoyRecomp/releases), unpack it and run

```sh
recomp colorpack fetch --dest .                         # the colour pack, beside your dump, once
recomp convert VirtualBoyWarioLand.vb --system linux
```

(or `windows`, `windows-arm64`, `linux-arm64`, `macos`, `android`, `ios`, `switch`). The game is written to `out/`.

- **Linux**: the AppImage starts as it is, or with `--appimage-extract-and-run` where FUSE is missing.
- **macOS**: open the app with right-click → Open the first time (it is not notarized).
- **Android**: install the APK.
- **iOS**: install the IPA with a sideloading tool (AltStore, Sideloadly), which signs it for your device.
- **Nintendo Switch** (homebrew): copy the `.nro` to `/switch/` on the SD card and start it from the homebrew
  menu (over a game, as "title override", it gets the most memory). The pixels are drawn as they are and smooth
  motion is off by default there, and the round font is not available.

## Controls

The Virtual Boy's controller has two pads; the game plays with the left one.

| | Keyboard | Gamepad | Touch screen |
|---|---|---|---|
| Left pad (move) | arrow keys | d-pad or left stick | on-screen pad |
| Right pad | I J K L | right stick | |
| A / B | X / Z | right / bottom face button (where they sit on the Virtual Boy's controller) | on-screen buttons |
| L / R | Q / W | shoulder buttons | buttons in the top corners |
| Start / Select | Enter / Backspace | Start / Back | on-screen buttons |
| Settings menu | F1 | Back + Start (Switch: − and +) | menu button (top right) or Start + Select; Android: back |
| Fast forward | Tab (held) | right trigger (held) | |
| Rewind (when on) | R (held) | left trigger (held) | button below L (held) |
| Next view | V | | |
| Full screen | F11 or Alt+Enter, Escape to leave | | always on phones |

In the 3D view the mouse tilts the layers (right button held), as do a phone's or a gamepad's gyros. The keys
can be changed in the settings file (`key_left_up`, `key_a`, … `key_fast_forward`, `key_rewind`).

## Settings

**F1** opens the menu over the game, which waits meanwhile. Most changes show at once (those marked `*` at the
next start); SAVE AND CLOSE keeps them. Everything is also in `WarioLandVirtualBoyRecomp.cfg`, written with
explanations on the first start, in your user directory:

| System | User directory |
|---|---|
| Windows | `%APPDATA%\GameRecomp\WarioLandVirtualBoyRecomp\` |
| Linux | `~/.local/share/GameRecomp/WarioLandVirtualBoyRecomp/` |
| macOS | `~/Library/Application Support/GameRecomp/WarioLandVirtualBoyRecomp/` |
| Android, iOS | the app's own storage |
| Nintendo Switch | `sdmc:/switch/WarioLandVirtualBoyRecomp/` (with `log.txt`) |
| Browser | the browser's storage for the page |

| Setting (menu) | What it does | Default |
|---|---|---|
| `view` (VIEW) | `2d`: one eye, as the hardware draws it; `anaglyph`: both eyes for red/cyan glasses; `cardboard`: both side by side, for a phone in a Cardboard viewer; `cross-eyed`; `3d`: one picture whose layers move apart as you tilt | `2d` |
| `depth`, `tilt` (DEPTH, TILT BY) | how far the layers move in the 3D view, and what tilts them: `auto` (gyros and the mouse), `gyro`, `mouse`, `off` | `1.5`, `auto` |
| `aspect` (ASPECT) | `16:9`, `21:9` or `window`: the level goes on beside the picture; `original`: 384 × 224 | `original` |
| `palette` (COLOURS) | `color`: the colour pack, and colours by depth where it paints nothing; `red`: the original; `gray`: black and white | `color` |
| `interpolate` (SMOOTH MOTION) | scrolling and figures drawn between the game's frames, a frame behind | on (Switch: off) |
| `smooth` (SMOOTH PIXELS) | the pixels enlarged smoothly (OmniScale; on the Switch bilinear); off: squares | on (Switch: off) |
| `font` (ROUND FONT) | the digits of the status bar and of the save points in a round outline font (not on the Switch) | on (Switch: off) |
| `flicker` (FLICKER) | `blend`: pictures shown every other frame (a beam of light, a hurt Wario) half transparent in every frame, as on the Virtual Boy; `original`: they flicker | `blend` |
| `music` (MUSIC) | `instruments`: the music by a SoundFont's instruments; `chip`: the sound chip | `instruments` |
| `volume` (VOLUME) | 0 to 100 | `100` |
| `rumble` (RUMBLE) | when Wario is hurt or loses a life, lands on an enemy, hits a block from below or a block breaks: the gamepad's motors, else the phone's vibration | on |
| `rewind` (REWIND) | held, the game goes back a frame each frame, up to about two minutes (32 MiB of memory); each frame shown going back is one the game showed | off |
| `scale`, `fullscreen`, `integer_scale`, `vsync` (WINDOW SIZE, FULL SCREEN, WHOLE PIXELS, VSYNC) | the window | `2`, off, off, on |
| `touch` (TOUCH BUTTONS) | the on-screen buttons, shown once you touch the screen | on |
| `fast_forward`, `show_fps`, `menu` (FAST FORWARD, SHOW FPS) | the fast forward key, the frame rate in a corner, the menu itself | on, off, on |
| `threads` | threads that draw the layers and their colours: 0 one per core (three at most), 1 one | 0 |
| `developer` (DEVELOPER) | the menu's developer lines: set the coins and the lives, teleport to the start or any save point | off |

**Your own music**: a General MIDI SoundFont (`.sf2`) in `music/` of the user directory takes the built-in
one's place ([docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)).

The browser has the same settings in its Settings dialog (and the menu on F1), all but the window's, plus
buttons to export or import the save and to mute the sound; on a phone it tilts the layers by the phone's
orientation.

## Saves

The game saves into `VBWarioLand.json` in the user directory: readable, every value the game keeps by name
(coins, lives, play time, the stage reached, the brightness), with when and how long you played. Coming from
an emulator? Put its save there as `VBWarioLand.sav` (64 KiB): it is read when there is no JSON yet (in the
browser, "Save file" imports it).

`vbwlsave` (in this repository: `cargo run --release -p vbwarioland-save -- help`) shows and edits a save
(the three files, their copies and checksums, every value by name) and converts between JSON and `.sav`. The
format: [docs/SAVES.md](docs/SAVES.md).

## Known limitations

- Checked in long scripted runs, frame for frame against the reference, and by hand on Linux; not yet played
  through from start to end. The Windows, macOS, Android and iOS packages and browsers other than Firefox have
  had the least testing (macOS, iOS and the Switch none on a device yet).
- The colour pack does not paint every room and pose (the second stage, the bonus games, Wario on the far
  plane): those get colours by their depth, which are ours, not the pack's.
- Widescreen: screens that do not scroll (save points, boss rooms, bonus games) stay as they are, black beside
  them.
- Smooth motion is untested on displays faster than 60 Hz.
- Music by instruments: not every song's instruments are tuned by ear yet.

Found a problem? [Open an issue](https://github.com/GameRecomp/WarioLandVirtualBoyRecomp/issues). Please never
attach the game's files, the colour pack or recordings of the game.

## For developers

How it works and how to build and test it: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md),
[docs/RENDERING.md](docs/RENDERING.md) and [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). The plan and decisions:
[docs/PLAN.md](docs/PLAN.md); what was found about the game: [docs/RESEARCH.md](docs/RESEARCH.md); the dump
and the colour pack: [docs/TARGETS.md](docs/TARGETS.md). Release notes: [CHANGELOG.md](CHANGELOG.md). Rules
for contributions: [CONTRIBUTING.md](CONTRIBUTING.md). It is built on the toolchain of
[WarioLand3Recomp](https://github.com/GameRecomp/WarioLand3Recomp) and
[TechnoMageRecomp](https://github.com/GameRecomp/TechnoMageRecomp), and like them written entirely in Rust.

## Credits and licences

[MIT](LICENSE) applies to the code in this repository. *Virtual Boy Wario Land* is the property of its rights
holders.

- **The colour pack** is [VBoyColor](https://github.com/yuk27/VBoyColor)'s (GPL-3.0): not part of this project
  or its downloads, fetched from VBoyColor's repository at a pinned revision. Its reader here is our own,
  written from VBoyColor's public description of the format.
- **OmniScale** (`smooth`), ported from [SameBoy](https://github.com/LIJI32/SameBoy) through
  WarioLand3Recomp: Copyright (c) 2015-2026 Lior Halphon, Expat (MIT) licence (`LICENSES/OmniScale.txt`).
- **M PLUS Rounded 1c** Bold, the outline font: Copyright 2016 The Rounded M+ Project Authors, SIL Open Font
  License 1.1 (`LICENSES/MPLUSRounded1c.txt`), cut down by WarioLand3Recomp.
- **[RustySynth](https://github.com/sinshu/rustysynth)**, the synthesizer: Copyright (C) 2021–2022 Nobuaki
  Tanaka, MIT (`LICENSES/rustysynth.txt`).
- **[GeneralUser GS](https://www.schristiancollins.com)** v2.0.3 by S. Christian Collins, the instruments: its
  licence allows using and changing it in software (`LICENSES/GeneralUser-GS.txt`); cut down to the
  instruments the music plays.
- **SDL3**, **wgpu** and the Rust crates the program is made of: every package carries `LICENSES.txt` with all
  their licences (the converter page links it; `recomp licenses` writes it).
