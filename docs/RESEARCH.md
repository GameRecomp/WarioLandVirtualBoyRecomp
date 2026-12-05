# Research

<p align="center"><img src="../tools/icons/vbwarioland.svg" width="64" height="64" alt=""></p>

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
- **After the tiles**: 347 880 bytes, with `VBGOCTX1` at `0x180a8c`; no `VBGOCTXL`, no `VBGOAMB1`. Measured
  (2026-12-03) up to `VBGOCTX1`, each section a `u32` count and records:
  1. 179 **layer** records of 208 bytes: key, world (`u32`, 17–31 here), mask, 64 colours (174 keys are
     tiles of the pack);
  2. 67 records of 12 bytes: key and an 8 × 8 bitmap (`u64`): the **auto pixels**, those painted
     magenta, which the public description says keep the mode's colours (measured 2026-12-05);
  3. 35 **palette** records of 208 bytes: key, palette (`u32`, 0–3), mask, 64 colours (all keys tiles);
  4. 1089 **map cell** records of 216 bytes: a place (`u32`: bits 12–15 the BG map, 0–11 the cell, as the
     VIP addresses them; the upper half 0, 2 or 3 **(open)**), key, mask, 8 bytes always zero, 64 colours
     (the colours agree with the mask in every pixel only at that offset);
  5. a `u32`, 63: the reference brightness **(open: its scale)**.
  The record size of section 4 was found by searching sizes and key offsets for known keys (216, key at
  4: 162 of the first 200 known; no other size above 14).
- **`VBGOCTX1`** (measured 2026-12-05, 67 320 bytes up to the ROM record): a `u32` count (128), then per
  character (a sprite) a `u32` count and that many keys (1 to 167; 2819 of the 2866 keys are tiles of the
  pack); then a `u32` count (266) and records of 208 bytes: key, character (`u32`, below 128), mask, 64
  colours. No record's key is among its own character's keys, and 161 keys have one to four records: the
  keys per character are its **markers** (tiles only it has), the records a tile several characters share,
  coloured as each of them, as the public description says ("the shared tile takes that character's colors
  wherever one of its markers was drawn nearby"). How near is not described; we take 32 pixels.
- **Not every pose is painted**: the game streams Wario's poses into the same characters (the public
  description names Wario Land for it). Over the recorded session 139 of 1124 object keys are not in the
  pack, and painted ones leave pixels unpainted; and a character drawn in one frame may hold the next pose
  by the time the frame is shown, so colours were looked up for the wrong bytes (Wario flickering between
  colour and red every few frames). Colours are now taken when the VIP draws (RENDERING.md, steps 4–5).
- **Map cell colours are where the captures saw them**: the save points' screen is painted only by map cell
  (no tile colours), at map 9 from cell `0x921` on for one panel row; the game draws the same row into map
  1 from cell `0x3c9` on at the first save point (seen 2026-12-05), so places differ between save points.
  Such tiles now take their most common context colours elsewhere (RENDERING.md, "Colour").
- **The CPU draws into the frame buffers in the intro**: in every other frame after the VIP drew pair 0,
  a few pixels in column 0 (rows 0–3); seen 2026-12-05. What they are for **(open)**.
- **Pictures every other frame**: the intro's beam of light (objects, both eyes) and a hurt Wario
  (his right eye's objects) are shown every other frame.
- **Auto pixels are the blocks** (2026-12-05): no bitmap of section 2 shares a pixel with its tile's
  painted mask (54 of its 67 keys are tiles of the pack, 13 bitmaps are whole tiles), and the keys are
  the characters of the level's blocks (world 23, characters `0x700`–`0x773` in the first level): the
  pack paints their outlines and leaves the rest to the mode, so they stayed red. VBoyColor's README
  shows them in teal ("the blocks in teal", its Auto mode); measured on its picture (the original and
  the coloured frame side by side), each of the three reds there is one colour: 135 → `(17, 58, 80)`,
  205 → `(44, 133, 156)`, 254 → `(160, 217, 219)`.
- **Step 2 applied** (the public description's order, most specific first: map cell, palette, layer, the
  tile): pixels still red on the title 1336 → 75, on the file select 768 → 0, in the level 8 → 2.

The pack is served from raw.githubusercontent.com with `Access-Control-Allow-Origin: *` and its full size
(checked 2026-12-02), byte-identical to a copy the maintainer had.

## The hardware

From the public documentation (Planet Virtual Boy's *Sacred Tech Scroll*), implemented in `rc-hw` and
`rc-runtime`, and confirmed so far only as far as the game runs on it (no public test programs yet):

- CPU: NEC V810 core (the NVC) at 20 MHz, 32 registers, instructions of 16 and 32 bits, a single-precision
  FPU, bit-string instructions, a 1 KiB instruction cache. Interrupt levels 0 (keypad) to 4 (VIP), vectors
  at `0xFFFF_FE00 + 0x10 · level`; exceptions at `0xFFFF_FF60..` ; reset at `0xFFFF_FFF0`.
- Address space (27 bits decoded): VIP, VSU, hardware control (link, keypad, timer, wait control), cartridge
  expansion, WRAM (64 KiB), cartridge RAM, cartridge ROM.
- VIP: two frame buffers per eye, 2048 characters, 14 background segments of 64 × 64 cells, 32 worlds,
  1024 objects in four groups, four background and four object palettes, three brightness levels.
- VSU: five wave channels (32 samples of 6 bits; the fifth with sweep and modulation) and a noise channel.
- Keypad bits (`rc_hw::keypad`): Start, A, the left pad's up and right work as documented in the game's menus
  and the first level; the others **(open)**.
- What the documentation leaves open and the implementation assumes: the FPU's and bit strings' cycle
  counts, wait states, what a word access to the 16-bit bus does (two halfword accesses here), the cartridge
  RAM's organisation (64 KiB of plain bytes here), the exact drawing time (a fixed 2.8 ms here), the
  brightness against the LEDs **(open)**.

## The game on the interpreter

- 2026-12-03: boots from the reset vector, clears its memory, turns the display on (`DPCTRL`: display and
  sync) and drawing (`XPCTRL`), and shows the precaution screen; Start leads to the automatic-pause
  option and the file select (scripted presses). `FRMCYC` is 0 (a game frame every display frame); the
  brightness registers are A 21, B 64, C 48 at first, A 32, B 80, C 48 later. The menus use the four object
  groups and some 160–190 layer quads.
- **The sound driver runs in the timer interrupt**: the game sets the timer to 200 ticks of 100 µs (one
  interrupt every 20 ms), and its handler first writes `TCR` with the interrupt disabled (that acknowledges
  it), drives the VSU's six channels and enables the interrupt again. It never uses Z-Stat-Clr.
- The interpreter runs some 170–300 frames a second here (release build, by scene), about 147 000
  instructions a frame in the first level.
- Entering a file: the title takes A or Start, the file select Up (or Start) on the left pad; the story
  scene follows, then the first level's cave (timer from 20:00).
- **Code (first trace, into the first level)**: all of it runs in the `0xFFF…` mirror of the ROM; 22 279
  instructions executed, 337 call targets, 80 `JMP [reg]` sites (other than returns) with 192 targets, only
  the timer interrupt enters (`INTENB` stays 0: the game uses no VIP interrupt there). The discovery finds
  59 028 instructions (195 KB), 17 121 blocks and 615 entries with no problems; with the 193 seeds of
  `seeds.txt` it finds the same without traces.
- **Code (second session, 2026-12-03: into the first level, then walking, jumping and turning there)**:
  22 581 addresses executed; the discovery finds 59 405 instructions (196 KB) with the trace, and the same
  without it after 7 more seeds (200). Lifted, 13 522 instructions of the session still run interpreted.
  The session is made by script (3500 frames, then kept as `traces/level1.txt` with `RC_RECORD`, and its
  hashes as `traces/level1-interp.hash` with `RC_MODE=interp RC_FRAMEHASH`):
  `RC_INPUT=200:s:5,400:s:5,600:s:5,800:s:5,1000:s:5,1200:s:5,1400:s:5,1600:s:5,2050:r:700,2200:a:15,2350:a:15,2500:a:25,2650:a:15,2800:l:150,2960:r:500,3100:a:20,3300:a:20`.
- **Where the code lies** (`recomp discover`, per 64 KiB region): all of it in `0x120000..0x1F0000` of the
  image (up to 57 % of a region), the reset jump at the very end; the first 1.1 MiB holds no code the
  discovery finds and little fill (graphics, maps and sound data, by its look: **(open)** whether any code
  is copied out of it to WRAM). About 56 KB of the image is fill (`0xFF`/`0x00` runs), most in the last
  two regions.
- **Instructions used** (the executed addresses, decoded): no floating point, no bit strings, no `HALT`,
  `TRAP` or `CAXI`; `DIV`/`DIVU` at 106 places, `MUL` at 29, `LDSR` at 2, one `RETI`, one `CLI`, one `SEI`. The
  game waits by polling, not with `HALT` (relevant for skipping idle time, M5).
- **Speed (the recorded session, 3500 frames, release build)**: lifted about 480–530 frames a second (from
  about 240 before the measures of M5), the interpreter about 170–260; per frame about 0.5 ms the game's code,
  0.8 ms drawing, 0.4 ms colours (`RC_PROFILE`). In Firefox (WebAssembly, interpreter) 234 frames a second.
- **Speed (the second session, 2026-12-03, which plays longer in the level)**: lifted about 270 frames a
  second on this machine: per frame about 0.7 ms the game's code, 1.75 ms drawing (more objects than the
  first session), 0.9 ms colours (0.15 ms of it step 3).
- **Waiting**: 44 % of the session's instructions are one loop of four (a pointer loaded from the stack
  frame, a VIP status halfword through it, two bits tested, back while clear); it waits for the VIP.
  Skipped up to the next hardware event (`rc_runtime::idle`), 67 % of all cycles go by without running.
  The next busiest wait counts its passes in a WRAM word (a store each pass); skipped too since, 80 % of
  all cycles go by without running.
- **WCR**: the game writes 1 (the ROM at one wait state) once, about 13 ms after power on.
- **Drawing time** now follows the content (`Vip::draw_cost`); the recorded session plays as before, its
  hashes differ from frame 251 on (the game's waits end at other times), the new ones are the reference.
- **No code in WRAM** in the sessions: every instruction the lifted code leaves to the interpreter is in
  ROM, inside a block where an interrupt returned.
- **The sound driver's requests** (2026-12-05, the timer handler at `0xFFFE402A` read, the bytes logged at
  each timer interrupt over sessions into the first level, the frames around each looked at, nothing kept):
  the handler returns at once while 0x050000E0 (busy) or 0x050000D8 is set; otherwise it takes the music
  requests at 0x050000EC (and EE, each against the number playing in the byte after it) and four effect
  requests at 0x050000F0–F3 (one per group of effects), plays each from its group's table and clears the
  byte. Seen at 0xF0: 0x02 a jump, 0x04 and 0x2B/0x2C the menus, 0x08 Wario landing on an enemy or hitting a
  block from below, 0x0C Wario hurt (spikes, an enemy), 0x0E steps (each frame while he walks), 0x1C a
  charge starting, 0x31 a life lost; at 0xF1: 0x04 a block hit, 0x06 a coin from a block, 0x08–0x0A and
  0x20–0x22 the spiked balls bouncing; at 0xF2: 0x02 and 0x68 the hopping enemies; at 0xF3: 0x02 Wario
  landing, 0x08 a block smashed. **(open)**: a charge hitting an enemy, the hats, keys, treasures and the
  bosses' effects (the rumble's table grows with them).
- The game's sound starts with the title, some 16 s in with the scripted presses; the level of the mix
  against other sounds **(open: checked by ear)**.

## The game's rooms (2026-12-05)

The mode the game runs (title, file select, a stage, a save point…) is the word at 0x0500B96C; the room it is
in, 0x0500B970. A file's first saved word is the room it resumes in, copied into the mode when it is started;
the save points are rooms 33–63 (odd but 39, 49, 59: the boss stages' rooms), each raising the stage
reached to its number, and again 329–341 without raising it (SAVES.md "Rooms"). `RC_WATCH` (every load and store in a WRAM range, with the instruction) and `RC_WRAM`
(WRAM at a frame) found it.

## Wider views (2026-12-05)

Measured on the first level (the recorded session, walked on to the right), for a view wider than the
screen as WarioLand3Recomp's M6c:

- **The level's layers are plain BG worlds** (mode 0), each on one BG map of 512 × 512 pixels (`SCX`,
  `SCY` 0): 128 pixels more than the screen's 384 across, as a ring. `MX` is the camera's place in the
  level (seen up to 1159; the VIP wraps it at 512), the layers behind with their own `MX`. Worlds cover
  the screen's width (`GX` 0, `W` 383 or 384) in bands of rows (`GY`/`H`), several per eye (left-only and
  right-only worlds with maps of their own).
- **The status bar is a world of its own**: BG map 9, rows 208–223 (`GY` 208, `H` 15), `MX` 0; the
  level's worlds end at row 207 above it.
- **Affine worlds** (mode 2, BG map 10, a few dozen pixels square at varying `GX`/`GY`) are pictures
  between the planes (the spiked balls), not layers of the level.
- **How far the ring is filled ahead**: while scrolling right, the game writes the new columns 13–16
  pixels beyond the screen's right edge (one to two cells), so about 24 pixels ahead are the level's;
  the rest of the ring (about 104 pixels) is what lies behind. Too little for a wide view: the planes
  are built from the level's layout instead (below).
- **The level's layout: a layer per plane.** The game builds each column of the ring (a routine at
  `0xFFF56036`, found by watching who writes the column buffers in WRAM at `0x05006F00` and on) from a
  40-byte descriptor: byte 0 the block size (±2: 2 × 2 cells, ±4: 4 × 4), word 4 a block map (a byte
  per block, row by row), word 8 a table of blocks (each its cells, row by row: 4 or 16 halfwords as the
  BG map holds them), halfwords 12 and 14 the blocks across and down, words 16–28 four column buffers in
  WRAM (`0x05006xxx`–`0x05007xxx`), bytes 32 and 33 the cells it builds down and across. Built so, every
  plane of the first level agrees with its BG map on screen in every cell; the map holds the plane's
  column `c` in its column `c mod 64` and row `r` in row `r mod 64`.
- **Where the descriptors are**: 745 in the ROM in six runs of 40-byte records (from `0x07001EE8`,
  `0x070059F4`, `0x07009D28`, `0x0700B650`, `0x0700E3A0`, `0x0700FB3C`: found by their shape, the four
  column buffers being the surest part), and four in WRAM at `0x05007F0C` (40 bytes apart) for planes
  whose block map the game copies to WRAM (`0x05002E6E`, `0x0500380E`, `0x05003B56` in the first level:
  blocks that break).
- **A room's layers are a list in the ROM** (found 2026-12-05 from the routine that fills the ring when a
  room starts, `0xFFF52030`, and the one that follows the camera, `0xFFF5223A`): each room's code passes
  a count and a list of descriptor pointers (ROM `0xFFE0xxxx`, or the WRAM slots), the lists' places
  read from a table at `0x0700410C` (16 bytes apart); the lists lie back to back from about `0x070035E0`.
  The game keeps one 24-byte entry per plane at `0x05007DA4` in the list's order: the low 4 bits of
  its first halfword the BG map, its top bits set while in use (the status bar is one too, past the
  list's layers). The first level's room: `0x022A8`, `0x022D0`, the two WRAM slots, `0x02348` for BG
  maps 0–4.
- **The look on screen does not name a layer**: other layers with the same cells where the screen is
  exist (a room at `0x07574`… is 4096 pixels wide, a layer at `0x07C7C` with the same picture there
  1024), and a plane blank on screen agrees with dozens. So wide.rs finds the room's list (the list
  that names, at each plane's place, a layer agreeing with what its world shows), keeps it while it
  fits, and takes every plane's layer from it, blank ones too; a world's own match only where no list
  fits.
- **`MX` holds the whole place**: a level 5632 pixels wide puts the camera at 5248, more than the 13
  bits the VIP reads (it wraps at 512 anyway): the game writes the place in the whole halfword.
- **The game renumbers its worlds while it runs**: it puts a world before the planes for a picture
  between them (a spiked ball), so planes are known by their BG map, not their world.
- **Levels scroll down too**: a stage below the fifth save point is 16 × 35 blocks of 32 pixels (512 ×
  1120), `MY` up to 758 (the VIP wraps it at 512 as `MX`). The planes' bounds are the layer's size; the
  camera stops at them.
- **Objects beyond the screen**: over the first level the game's objects lie from 48 pixels left of the
  screen to 95 right of it (`JX`), so a wide view shows enemies coming and going there.
- **Where the game makes, keeps and draws its objects** (2026-12-05): the camera's place is the
  halfword at `0x05002E4A` (16.16 from `0x05002E48`; its y at `0x05002E4C`; a copy at `0x0500906C`).
  The objects are 92-byte entries from `0x050087C0` (the kind in the first word, 0 when free; x and y
  in the level at +4 and +8). Measured over the first level: made 464 pixels right of the camera (80
  beyond the screen), ended 97 left of it (257 for some kinds).
  - *Made*: enemies are block attributes in the level's layout. `0xFFF86BE8` walks a grid of 32-pixel
    blocks from 64 pixels left of the camera (17 across, 12 down) when a room starts and makes the
    object (`0xFFF86574`) where a block says so; `0xFFF86DC2`/`0xFFF86E82` make the column coming
    into reach right (448) and left (-64), `0xFFF86F42`/`0xFFF87002` the row below and above. A second
    set does the same in blocks of 16 pixels (`0xFFF86CE2`, `0xFFF870C2` and on: from -32, 29
    across, the right column at 416), with the camera's copy.
  - *Kept*: `0xFFF81E04` ends an object (and gives its block back) when it lies more than r21 · 32
    pixels left of the camera or right of the screen (r21 = 3 in a level, else 8 or 12; up and down
    alike); `0xFFF81EEE` the same in steps of 16 with the copy.
  - *Drawn*: `0xFFF43000` and on puts an object into the sprite list (`0x0500B998`, 16 bytes an entry,
    128 at most, made into the OAM buffer at `0x0500C19C` by `0xFFFC1C20` and copied to the VIP) only
    while its place on the screen lies from -7 to 383 (and -7 to 223 down): sprites cut at the
    screen's edge. Parts of a sprite are cut by y only.
  - The other pairs of limits around the screen, each looked at in its code and counted as it ran
    (the first level and a stage up and down from every save point):
    - *An object's place on the screen*: each object's halfword at +14 is x minus the camera, set
      in the objects' main loop (`0xFFF82D94`). Kinds end themselves beyond -16/400 or -32/416
      (`0xFFFB2E44`, `0xFFFB2FC8`, `0xFFFBAFAE`, `0xFFF725D2`), one wakes up within -32/511
      (`0xFFF82C3E`, with the copy), one kind turns round 64 pixels beyond the screen
      (`0xFFFB7732`/`0xFFFB7802`, the same at `0xFFFB810A` and `0xFFFB90FA`).
    - *Sprites drawn by the room's code*: up to 10 from a list, only while on the screen from -32 to
      416 (`0xFFF527F2`, `0xFFF52950`, run in every level); a sprite at a fixed place of the level
      (`0xFFF5A160`, -16/400).
    - *A breaking block*: on the screen its animation is an object (`0xFFF5A35A`, `0xFFF5A406`,
      -32/416), else the block changes at once; and the BG map's ring is written only for cells
      on the screen from -32 to 416 (`0xFFF5A86A`, `0xFFF5A8E8`; with the second camera at
      `0x05002E4E`, `0xFFF5A966`). Those must stay: the ring holds 512 pixels, so a cell further
      out would land on a column the screen shows.
    - *A wrap*: outside the modes 8, 10 and 12, Wario (his place on the screen at `0x0500101A`)
      leaving it left beyond -10 comes in at 394 and back (`0xFFF328BC`); in a scrolling level the
      camera keeps him far from both. Seen running, never wrapping.
    - *Places on a screen that does not scroll*: objects moved 4 pixels a frame and ended beyond
      -10/394 (`0xFFFB275A`), ended beyond -10/390 and -10/234 (`0xFFFB16A4`), held within -24/407
      (`0xFFFD1E64`), -32/415 (`0xFFFD76DE`, `0xFFFD8B9E`, `0xFFFDA96A`, `0xFFFDFB42`) or checked
      against -16/399 (`0xFFFDE6F4`): none ran in the stages played **(open: the boss stages, the
      bonus games?)**.
    - *Not a limit*: a table indexed by x from -64 to 447 (`0xFFF9AAA6`), a choice by place
      (`0xFFF96798`).
    - *Seen*: the top bit of an object's kind says it is on the screen; objects drawn as worlds
      (the spiked balls: two affine worlds each, from `0x0500942C`, put into the frame's list by
      `0xFFFC38AE`) are shown only with it. As objects run, `0xFFF82950` sets it while their place
      plus their extent (bytes +36 and +37) lies below 384 and above 0; the left test is the sign
      of the sum (`add r6, r11` at `0xFFF82960`), with no immediate. As they are made and as some
      kinds run, `0xFFF82C3E` and `0xFFF82ED4` set it within -32 to 511. Found 2026-12-05 from the
      maintainer's report that balls still vanished in a wide view: they were made and kept, but
      not seen beyond the screen.
  In the lifted and native code all these limits are constants.
- **No objects in the status bar's rows in a level**: the status bar is a background only; objects in
  its rows are the level's (Wario sinking into the ground; as the first level starts after the intro
  he drops in and sticks in the ground, his legs in the bar's rows). The bar's ground is transparent
  (pixel 0); its glyphs' cells are opaque and hide what lies under them.
- The background is black (`BKCOL` 0), so where a wider view has nothing, black is the original's look.
- **The start, screen by screen** (2026-12-05, the game's mode at `0x0500B96C`, the recorded session's
  presses and the start not skipped):
  - *The title* (mode 2): six worlds across the screen (`GX` 0, `W` 384, mode 0, `SCX`/`SCY` 0) on BG
    maps 4–9 in bands of rows from 152 down (clouds, mountains, the ground's layers), each with its own
    `MX` growing at its own speed (from 0.02 to 3 pixels a frame) and its own `MP`. The maps are written
    once, 21 frames before the mode starts, and not again while the title shows (none of maps 0–12
    changes from then until the file select's are written, 8 frames after the title ends): each map
    is its whole plane, 512 pixels that wrap. The logo (maps 2 and 3, `GX` 36 and 64) and Wario on his
    plane (maps 0 and 1, a world per eye) are windows inside the screen.
  - *The file select* (mode 4) and *the forest by the waterfall* (mode 6, about 2000 frames: Wario
    asleep, the thieves coming): worlds across the screen that do not scroll (`MX` 0), their maps
    blank beside the screen's 48 columns (the forest's front map also holds columns 63 and 48, the
    cells its eyes' parallax needs): pictures the size of the screen, nothing to show beside them.
  - *The cave's scenes* (mode 8: the thieves at the waterfall, the treasure room) are built as levels:
    the ring written a cell or two ahead from the layers, found by wide.rs as a level's.
  - *Wario's fall* (mode 10): a shaft narrower than the screen, then Wario spinning away in an affine
    world (its parameters in map 10's memory, written every frame), black around; then the first
    level. (The close-up of Wario's face before it is one of the cave's scenes, mode 8, a picture
    whose layer wide.rs does not find: black beside it.)

## Open questions (docs/PLAN.md)

1. **Drawing (open).** Does the game draw into the frame buffers with the CPU? Which world modes does it use
   (H-bias, affine)? Does it draw pictures per eye (its title is said to)? Does it change world attributes
   while the hardware draws?
2. **Saves (answered, SAVES.md).** Three files of 24 bytes, eight copies each with a sum, a header; the
   game uses the RAM as eight bits wide (even addresses). Open: the meaning of the `mode` switch and of
   bytes 16–21, and the RAM's real size (the game addresses up to 0x7FF, and writes zeros at 0x8000 and
   0x9000 when it starts).
3. **Code (answered in part).** The instructions it uses and its jump tables, as far as traced (above);
   code copied to WRAM, and the rest of the game, **(open)**.
4. **Timing (open).** The exact display rate (about 50 Hz) and the VIP timing the game depends on.
5. **Colour packs (open).** The sections after the tile records (above).
6. **Save states (answered).** Between frames: `run_frame` returns with nothing of the guest on the host
   stack, so a state is taken and put back there (rewind, `rc_runtime::rewind`). Not kept on disk yet.

## A stray store at address 0

In some scenes (the start of the opening, frames 1561–1576 of the recorded session, and more) the game
writes a changing byte (`a1`, `a2`, … `af`, then 0) to address 0: a value stored through a null pointer,
it seems. Address 0 is VRAM, the left frame buffer 0's first byte: the first four pixels of its first
column. The VIP has drawn that frame by then, so the CPU's change shows (in red) in the top left corner
of the left eye for those frames, on the hardware too. The layers take what the CPU draws after the VIP
as a picture of its own; with a colour pack that byte is left out (`quirks::STRAY_STORES`,
`Vip::stray_stores`), in red it stays as the hardware shows it.
