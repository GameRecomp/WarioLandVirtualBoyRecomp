# Virtual Boy Wario Land's saves

<p align="center"><img src="../tools/icons/vbwarioland.svg" width="64" height="64" alt=""></p>

The cartridge RAM, as found by watching the game save and load (`RC_TRACE=sram`), by following where it
copies from, and by changing single values (`RC_POKE`, edited saves) and looking at what the game shows
(2026-12-03). The editor `vbwlsave` (`games/vbwarioland-save`) reads and writes all of it; its in-game
test loads an edited save in the game and checks every value it set.

```sh
cargo run --release -p vbwarioland-save -- show VBWarioLand.sav
cargo run --release -p vbwarioland-save -- set VBWarioLand.sav coins=99999 lives=99 2.stage=5 --in-place
cargo run --release -p vbwarioland-save -- help
```

The shell and the browser keep the save as `VBWarioLand.json` (below). The cartridge RAM itself, as older
shells and other programs keep it in `VBWarioLand.sav`, is 64 KiB: the RAM's address range with both byte
lanes of the 16-bit bus. The shell reads such a file when there is no JSON, and saves into the JSON from
then on (the `.sav` is never written again). The browser's "Save file" button exports the JSON and imports
either (it replaces the browser's save and starts the game again). The editor reads both and writes either.

## Width

The game uses the cartridge RAM as eight bits wide: it reads and writes the bytes on even addresses only.
It stores a 16-bit value as two halfword stores, the value and the value shifted right by eight, so its low
byte lands at an address and its high byte two addresses on. The odd addresses carry what those stores
leave and are never read. Byte *d* of a record is at the record's address + 2·*d*.

## Layout

| Address | What |
|---|---|
| 0x000, 0x050, 0x0A0 | files 1, 2, 3: a record of 32 bytes (64 addresses), its sum at +0x40 (4 bytes) |
| 0x0F0 | the file played last (0–2) |
| 0x0F2 | 1 when the header is valid (the game reads the brightness only then) |
| 0x0F4 | the brightness (0–5, 3 by default) |
| 0x100–0x7FF | seven more copies of each file: file *n*'s copy *c* at its address + 0x100·*c* |

The automatic-pause option is not saved. At its start the game writes zeros at 0x8000 and 0x9000
(apparently a check of the RAM, not save data).

**Sum**: the record's 16 words (32-bit, as read from the 64 addresses) masked to 0x00FF00FF, added; stored as
four bytes, low first, at +0x40, +0x42, +0x44, +0x46.

**Loading** (at power on): for each file the game takes the first of its eight copies whose marker
(byte 22) is 1 and whose sum matches; if none is, the file is filled with 0xFF (empty). **Saving**: when a
file is begun and then every frame while a level runs, the game writes the record of the file being
played, its sum, and copies the 72 addresses to the seven other places.

## A file's record

Each value is a copy of where the game keeps it in WRAM (in brackets).

| Byte | Size | Key | Contents |
|---|---|---|---|
| 0 | 4 | `room` | the room the file resumes in (0x05002E60; called `events` before its meaning was known, still read under that name): 5 when begun, 7 after the story, 31 the first stage's start, 33–63 odd the save points (below) |
| 4 | 4 | `time` | play time in frames of 1/50 s, counted while a level runs (0x0500B980) |
| 8 | 4 | `coins` | the coin total, at most 99 999 (0x0500B988): a level's coins (0x050087A8, the HUD's) are counted into it one by one; a game over halves it and sets three lives |
| 12 | 2 | `lives` | lives (0x050087A4, the HUD's) |
| 14 | 1 | `mode` | 0 or 1 (0x0500B984), set from progress flags; 1 changes the gargoyle over the file's door and the enemies **(open: its meaning; perhaps the harder second round)** |
| 15 | 1 | `stage` | the stage reached (0x0500B985), the number on the file's door; the stage map raises it up to 13 as stages open |
| 16 | 1 | `b16` | 0x050087B0, drawn as a number on some screen **(open)** |
| 17–21 | 1 each | `b17`–`b21` | 0x05009090–0x05009094, game state **(open)** |
| 22–23 | 2 | `marker` | 1, 1 |
| 24–31 | | | unused (0xFF), in the sum |

Not saved: the level's coins and hearts (0x050087A8, 0x050087A6) and the level timer (minutes at 0x050087AA).

## The JSON save

`VBWarioLand.json`, written by the shell and the browser (`vbwlsave::json`), made into the cartridge RAM
when the game starts. Everything the game reads has a place in it, so the game cannot tell it from the
cartridge RAM it came from: the same memory after starting a file, the same next save (the in-game test
checks both). Each file is kept once, as the game takes it (its first valid copy), and written into all
eight copies with their sums; a file the game would find empty is `null`. Hand edits are checked: a wrong
value stops the game with its name rather than being saved over.

```json
{
  "format": "Virtual Boy Wario Land save",
  "version": 1,
  "files": [
    {
      "room": 31, "time": 1835, "coins": 0, "lives": 2, "mode": 0, "stage": 0,
      "b16": 0, "b17": 0, "b18": 0, "b19": 0, "b20": 0, "b21": 0
    },
    null,
    null
  ],
  "header": { "last_file": 1, "valid": 1, "brightness": 3 },
  "extra": { "program": "vbwarioland 1.0.0", "written": "2026-12-05T02:06:33Z", "writes": 1, "play_seconds": 0 }
}
```

- `files`: the record's values by their keys above; `marker` only when it is not 0x0101, `unused` (bytes
  24–31, hexadecimal) only when they are not all 0xFF.
- `header`: the file played last (1–3), the byte that marks the header valid, the brightness.
- `other`: any byte of the cartridge RAM outside the files and the header that is not zero, by offset, as
  runs of hexadecimal bytes (none in the saves seen so far). The odd byte lanes, never read, are made as the
  game's stores leave them.
- `extra`: what the original cannot keep, never seen by the game: the program that wrote the file, when,
  how often the game saved, how long it ran; fields of other programs are kept as they are.

## Rooms

When a file is started the game copies its `room` into its mode (0x0500B96C) and goes there (found
2026-12-05 by starting files in every room and watching 0x05002E60 with `RC_WATCH`). The save points, the
elevator with the map between the stages, are rooms 33, 35, 37, 41, 43, 45, 47, 51, 53, 55, 57, 61 and 63;
each raises the stage reached (`stage`) to its number, 1 to 13, which is why a file's `stage` alone decides
nothing. Room 31 is the first stage's start. Rooms 329–341 are the same thirteen save points again (329 + k is save
point k + 1), but they leave the stage reached as it is: with it set to the save point's number, each
shows exactly the picture of its partner among 33–63. Rooms 39, 49 and 59 lie between save points 3 and 4,
7 and 8, 11 and 12: the boss stages' rooms (an arena with its boss); started directly, without the stage
before them, they end at once in the stage summary, so TELEPORT TO leaves them out. Even rooms are other
modes. The current room is
the word at 0x0500B970. The developer menu's TELEPORT TO uses the rooms (`vbwlsave::ROOMS`).

