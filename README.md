# WarioLandVirtualBoyRecomp

<p align="center"><img src="tools/icons/vbwarioland.svg" width="128" height="128" alt=""></p>

**Play *Virtual Boy Wario Land* natively on Windows, Linux (x86-64 and ARM64) and Android, or right in your
browser, from your own cartridge dump: as the Virtual Boy showed it, and if you like in 3D on a flat screen,
with its depth as layers that move apart when you tilt your phone, or in colour.** (macOS and iOS are switched
off for now.)

**→ [Open the converter in your browser](https://gamerecomp.github.io/WarioLandVirtualBoyRecomp/)**: give it
your own cartridge dump and it builds the game for your system, or lets you play it right there.

WarioLandVirtualBoyRecomp is an unofficial project that rebuilds the game as a native program: no emulator. The
game's own code is translated ahead of time ("static recompilation") into native code and runs on a small Rust
replacement for the Virtual Boy's hardware. SDL3 handles the window, input and sound; the picture is drawn
with wgpu. It is built on the toolchain of [WarioLand3Recomp](https://github.com/GameRecomp/WarioLand3Recomp)
and [TechnoMageRecomp](https://github.com/GameRecomp/TechnoMageRecomp), and like them written entirely in Rust.

> Unofficial fan project. Not affiliated with or endorsed by Nintendo.
> This repository contains **no game code and no game data**. You need your own dump of the cartridge.

## Supported dump

| Game | Dump |
|------|------|
| Virtual Boy Wario Land | `Virtual Boy Wario Land (Japan, USA)`, 2 MiB, SHA-256 `abfb74c9…214c7198` |

Pinned by its checksum ([docs/TARGETS.md](docs/TARGETS.md)); the converter refuses any other file.

## Playing (once it is ready)

1. Download the converter for your system from the releases, or open the
   [converter page](https://gamerecomp.github.io/WarioLandVirtualBoyRecomp/): it makes the package for any
   system, or plays the game right there.
2. `recomp convert VirtualBoyWarioLand.vb --system linux` (or `windows`, `android`,
   `linux-arm64`, `windows-arm64`) writes the game ready to run (Linux: an AppImage; Android: an APK).
3. Or play on the browser page: your dump stays in your browser.
4. Options are in `WarioLandVirtualBoyRecomp.cfg`, written with explanations on the first start, or in the
   menu (F1, Back and Start on a gamepad, Start and Select on the touch buttons, their menu button,
   or Android's back button) ([docs/DEVELOPMENT.md](docs/DEVELOPMENT.md), "Settings").

## The original, or improved: every change a setting

Out of the box the game is drawn improved, as WarioLandVirtualBoyRecomp's sister project WarioLand3Recomp
does: in the colour pack's colours, its pixels smoothed, its music played by instruments. The picture is
otherwise the Virtual Boy's: one eye's picture exactly as the hardware draws it (the render modes anaglyph,
Cardboard and 3D are yours to choose), and the game itself plays as on the console. Everything that is not the original is a setting (in
`WarioLandVirtualBoyRecomp.cfg` or the menu, F1); switched off, it is the original again:

| Setting | What it changes | Default |
|---|---|---|
| `view` (render mode) | `2d`: one eye, as on the hardware; `anaglyph`: both eyes for red/cyan glasses; `cardboard`: both eyes side by side, for a phone in a Cardboard viewer; `3d`: one picture whose layers move apart as you tilt the phone (gyro parallax) or move the mouse | `2d` |
| `aspect` | the view's shape: `16:9`, `21:9` or `window` (the window's), the level going on beside the unchanged picture; `original`: 384 × 224 | `original` |
| `palette` | `color`: the hand-painted colour pack, and colours of our own by depth and palette where it paints nothing; `red`: the original; `gray`: black and white | `color` |
| `depth`, `tilt` | how far the layers move, and what tilts them (gyros, the mouse) in the 3d mode | 1.5, auto |
| `fast_forward` | fast forward while Tab or the right trigger is held | on |
| `rewind` | the game goes back while R, the left trigger or the on-screen button below L is held, a frame each frame, up to about two minutes (32 MiB of memory); every frame shown going back is the one the game showed | off |
| `rumble` | rumble when Wario is hurt or loses a life, lands on an enemy, hits a block from below or a block breaks: a gamepad's motors, else the phone's vibration (window and browser) | on |
| `menu` | the settings menu over the game | on |
| `touch` | on-screen buttons on touch screens | on (when touched) |
| `show_fps` | the game's frames a second and the display's rate in the top left corner | off |
| `smooth` | the pixels enlarged smoothly (OmniScale: edges and curves through them); off: squares, as the original | on |
| `interpolate` | smooth motion: scrolling and figures drawn between the game's 50 frames a second at every refresh of the display (a frame behind); off: each frame as it is | on |
| `font` | the digits of the status bar and of the save points drawn from an outline font (M PLUS Rounded 1c), as sharp as the window is large; off: the game's own | on |
| `music` | `instruments`: a SoundFont's instruments play the music's notes (one is built in; your own `.sf2` in `music/` of the user directory takes its place); `chip`: the original | `instruments` |
| `flicker` | `blend`: pictures the game shows every other frame (a beam of light, a hurt Wario) half transparent in every frame, as the Virtual Boy shows them; `original`: every other frame (flickers on today's displays) | `blend` |
| `developer` | the menu's developer lines: set the coins and the lives of the game being played | off |

What the runtime does to run faster (lifted and native code, skipped waiting loops) gives the original's
pictures frame for frame and needs no setting.

## 3D and colour

The Virtual Boy's 3D picture is made of layers placed with a small offset per eye. The program keeps them as
layers ([docs/RENDERING.md](docs/RENDERING.md)) and can show them as either eye's picture (exactly as on the
hardware), for anaglyph glasses, side by side, or as one picture whose layers move apart by their depth when
you tilt the phone, a gamepad with a gyro, or move the mouse.

Colour comes from the hand-painted colour pack of [VBoyColor](https://github.com/yuk27/VBoyColor) (GPL-3.0).
It is not part of this project or its downloads: `recomp colorpack fetch` or the browser page downloads it
for you from VBoyColor's repository and checks it, or you pick the `.vbcp` file yourself.

## Saves

The program saves into `VBWarioLand.json` in your user directory: every value the game keeps by name
(coins, lives, play time, the stage reached, the brightness), readable and editable by hand, and what the
original cannot keep (when it was saved, how often, how long you played). A raw `VBWarioLand.sav` (64 KiB,
as other programs write it) is read when there is no JSON. The browser keeps the same JSON; its "Save file"
button exports it and imports either kind. `vbwlsave` (in this repository, `cargo run --release -p
vbwarioland-save -- help`) shows and edits both: the three files, their copies and checksums, every value by
name ([docs/SAVES.md](docs/SAVES.md)).

## State

**In development, not released yet.** The game runs from your dump natively and in the browser, in every
view, in red or in colour, with sound: on the interpreter, on native code the converter makes (Cranelift), or
in the browser on WebAssembly made from your dump; each gives the interpreter's pictures frame for frame.
The converter (command line and page) makes packages for Linux (AppImage), Windows and Android (APK). Not
played through yet; the Windows and Android packages are untested on their systems. See
[docs/PLAN.md](docs/PLAN.md).

## For developers

How it works and how to build it: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md),
[docs/RENDERING.md](docs/RENDERING.md), [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). Rules:
[CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE) applies to the code in this repository. The game is the property of its rights holders; the
colour pack is VBoyColor's, under its license.
