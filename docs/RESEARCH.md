# Research

Findings about the game, the hardware and the colour packs, in our own words, with how they were measured.
Unknowns are marked **(open)**. No disassembly, no listings, no game text.

## The cartridge

Measured from the dump with `recomp info` ([TARGETS.md](TARGETS.md)): 2 MiB; the header sits `0x220` bytes
before the image's end (title, five reserved bytes, maker, game code, version), the vectors in the last `0x200`
bytes. The title is Shift-JIS: `VB ` and the game's name in half-width katakana. Maker `01`, game code `VWCJ`,
version 0. The image is mirrored over the cartridge ROM area (`0x0700_0000`), so the reset vector at
`0xFFFF_FFF0` reads the image's last 16 bytes; the code there builds an address in a register and jumps to it.

## Colour packs

The format's public description (VBoyColor's `docs/COLOR_PACKS.md`, "Formats") names the version (3), what it
holds (tile colours, then palette and map cell colours and a reference brightness, optional per-character
sections `VBGOCTX1`/`VBGOCTXL` and `VBGOAMB1`) and that it ends with `VBGOROM1`, CRC-32 and size, always the
last 16 bytes. The rest was measured on the pinned pack (2026-12-02), without VBoyColor's code:

- **Header**: `VBGOCP03`, then a `u32` count (6348 here). Little-endian throughout.
- **Tile records**: 6348 records of 204 bytes follow at once: a `u32` key, a `u64` mask and 64 RGB triples.
  Checked: the keys are strictly ascending and unique, and the records end exactly where the next section
  starts.
- **The key is the 32-bit FNV-1a hash of the character's 16 bytes.** Found by hashing every 16-byte-aligned
  block of the ROM with candidate functions: FNV-1a matched 3181 blocks (139 distinct pack keys: most of the
  game's graphics are compressed), CRC-32, Adler-32, djb2, MurmurHash3, MD5 and SHA-1 none (expected by chance:
  about 0.2).
- **Pixel order and mask**: for those 139 characters, mask bit `y * 8 + x` agrees with "the pixel is not
  shade 0" in 84 % of pixels (column order 67 %, mirrored rows 63 %), so the mask is row by row and means
  "painted": painting covers some transparent pixels too (fills), and leaves some pixels unpainted. Colours
  are per pixel, not per shade: only 43 of the 139 have one colour per shade.
- **ROM record**: `VBGOROM1`, CRC-32 `133e9372`, size 2 MiB: this dump.
- **After the tiles**: 347 880 bytes, with `VBGOCTX1` at `0x180a8c`; no `VBGOCTXL`, no `VBGOAMB1`. The
  layout of the palette, map cell and brightness part and of the context section **(open)**.

The pack is served from raw.githubusercontent.com with `Access-Control-Allow-Origin: *` and its full size
(checked 2026-12-02), byte-identical to a copy the maintainer had.

## The hardware (to be measured against the game in M1)

Known from public documentation, to be confirmed by the interpreter and test programs:

- CPU: NEC V810 core (the NVC) at 20 MHz, 32 registers, instructions of 16 and 32 bits, a single-precision
  FPU, bit-string instructions, a 1 KiB instruction cache. Interrupt levels 0 (keypad) to 4 (VIP), vectors
  at `0xFFFF_FE00 + 0x10 · level`; exceptions at `0xFFFF_FF60..` ; reset at `0xFFFF_FFF0`.
- Address space (27 bits decoded): VIP, VSU, hardware control (link, keypad, timer, wait control), cartridge
  expansion, WRAM (64 KiB), cartridge RAM, cartridge ROM.
- VIP: two frame buffers per eye, 2048 characters, 14 background segments of 64 × 64 cells, 32 worlds,
  1024 objects in four groups, four background and four object palettes, three brightness levels.
- VSU: five wave channels (32 samples of 6 bits; the fifth with sweep and modulation) and a noise channel.
- Keypad bits (`rc_hw::keypad`): from public documentation **(open: checked by the game in M1)**.

## The game on the interpreter

- 2026-12-03: boots from the reset vector, clears its memory, turns the display on (`DPCTRL`: display,
  sync, refresh) and drawing (`XPCTRL`), and shows the precaution screen; Start leads to the automatic-pause
  option and the file select (scripted presses). `FRMCYC` is 0 (a game frame every display frame); the
  brightness registers are A 21, B 64, C 48 at first, A 32, B 80, C 48 later. The menus use the four object
  groups and some 160–190 layer quads.
- **The sound driver runs in the timer interrupt**: the game sets the timer to 200 ticks of 100 µs (one
  interrupt every 20 ms), and its handler first writes `TCR` with the interrupt disabled (that acknowledges
  it), drives the VSU's six channels and enables the interrupt again. It never uses Z-Stat-Clr.
- The interpreter runs about 300 frames a second here (release build), some 145 000 instructions a frame.
- Entering a file: the title takes A or Start, the file select Up (or Start) on the left pad; the story
  scene follows, then the first level's cave (timer from 20:00).
- **Code (first trace, into the first level)**: all of it runs in the `0xFFF…` mirror of the ROM; 22 279
  instructions executed, 337 call targets, one jump table site (in the trace), only the timer interrupt
  enters (the game does not enable VIP interrupts there). The discovery finds 59 028 instructions
  (195 KB), 17 121 blocks and 615 entries with no problems.
- **Speed (lifted, release, the recorded session)**: 530 frames a second; per frame about 0.5 ms the
  game's code, 0.8 ms drawing, 0.4 ms colours.
- The game's sound starts with the title, some 16 s in with the scripted presses; the level of the mix
  against other sounds **(open: checked by ear)**.

## Open questions (docs/PLAN.md)

1. **Drawing (open).** Does the game draw into the frame buffers with the CPU? Which world modes does it use
   (H-bias, affine)? Does it draw pictures per eye (its title is said to)?
2. **Saves (open).** The size and data width of the cartridge RAM and how the game saves.
3. **Code (open).** Which instructions it uses (FPU, bit strings), code copied to WRAM, jump tables.
4. **Timing (open).** The exact display rate (about 50 Hz) and the VIP timing the game depends on.
5. **Colour packs (open).** The sections after the tile records (above).
6. **Save states (open).** Is there a point each frame where the host stack is empty?
