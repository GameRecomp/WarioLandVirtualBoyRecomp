# WarioLandVirtualBoyRecomp

**Play *Virtual Boy Wario Land* natively on Windows, Linux (x86-64 and ARM64), macOS, Android and iOS, or right
in your browser, from your own cartridge dump: in 3D as the Virtual Boy showed it, or with its depth as layers
that move apart when you tilt your phone, and in colour.**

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

## 3D and colour

The Virtual Boy's 3D picture is made of layers placed with a small offset per eye. The program keeps them as
layers ([docs/RENDERING.md](docs/RENDERING.md)) and shows them:

- as either eye's picture, exactly as on the hardware;
- in red and cyan for anaglyph glasses, or side by side (VR viewers, cross-eyed or parallel viewing);
- as one picture whose layers move apart by their depth when you tilt the phone (gyro), a gamepad with a
  gyro, or move the mouse.

Colour comes from the hand-painted colour pack of [VBoyColor](https://github.com/yuk27/VBoyColor) (GPL-3.0).
It is not part of this project or its downloads: `recomp colorpack fetch` or the browser page downloads it
for you from VBoyColor's repository and checks it, or you pick the `.vbcp` file yourself.

## State

**In development, not released yet.** The game runs from your dump natively and in the browser, in colour,
with sound, in every view: on the interpreter, or (built by a developer) lifted to native code that gives
the interpreter's pictures frame for frame. The converter makes packages for Linux, Windows and macOS;
native code in packages, Android, iOS and a whole playthrough are next. See [docs/PLAN.md](docs/PLAN.md).

## For developers

How it works and how to build it: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md),
[docs/RENDERING.md](docs/RENDERING.md), [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md). Rules:
[CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE) applies to the code in this repository. The game is the property of its rights holders; the
colour pack is VBoyColor's, under its license.
