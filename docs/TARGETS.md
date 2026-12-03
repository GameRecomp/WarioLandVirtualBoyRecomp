# Targets

<p align="center"><img src="../tools/icons/vbwarioland.svg" width="64" height="64" alt=""></p>

What the project runs, pinned by hash in `games/vbwarioland/game.toml`. Only these are accepted: the
recompiler's seeds and hints are addresses in exactly this code.

## Virtual Boy Wario Land (Japan, USA)

One cartridge was sold in Japan and North America.

| Field | Value |
|-------|-------|
| No-Intro name | `Virtual Boy Wario Land (Japan, USA)` |
| Size | 2 097 152 bytes (2 MiB) |
| SHA-256 | `abfb74c94c07808d368139db2e875cd91608f95e4ab892ac9b9d0442214c7198` |
| SHA-1 | `274c328fbd904f20e69172ab826bf8f94ced1bdb` |
| CRC32 | `133e9372` |
| Header title | `VB ﾜﾘｵﾗﾝﾄﾞ` (Shift-JIS, half-width katakana) |
| Maker | `01` (Nintendo) |
| Game code | `VWCJ` |
| Version | 0 |

`recomp info <file>` prints these facts for any dump and says whether it is this one.

## Colour pack

| Field | Value |
|-------|-------|
| From | VBoyColor (github.com/yuk27/VBoyColor), GPL-3.0 |
| File | `colorpacks/Virtual Boy Wario Land (Japan, USA).vbcp` at commit `9d1e5178a913d7244cd8d9ae0c3054f79915fc62` |
| Size | 1 642 900 bytes |
| SHA-256 | `8513b61aba437864bfd6db05f82074e96459d741a5c501c582256ef4043c64bf` |
| Format | `VBGOCP03`, 6348 tiles, made for the ROM above (CRC-32 and size in its last 16 bytes) |

`recomp colorpack fetch` downloads it into `orig/`; `recomp colorpack info <file>` describes any pack. A newer
pack is pinned here (and in the manifest) by its commit and hash first.

## Not (yet) supported

Other dumps are added only after they are measured: by hash here and in the manifest first.
