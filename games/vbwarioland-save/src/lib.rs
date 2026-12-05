// SPDX-License-Identifier: MIT
//! Virtual Boy Wario Land's cartridge RAM, read and written as the game does (docs/SAVES.md has the
//! layout in full; found by watching the game save and load, 2026-12-03).
//!
//! The cartridge RAM is eight bits wide: the game keeps its bytes on even addresses (the shell's
//! `VBWarioLand.sav` holds both byte lanes of the 16-bit bus; the odd ones carry what the game's
//! halfword stores leave there and are never read). Byte *d* of a record lies at its base + 2·*d*.
//!
//! - Three **files**, records of 32 bytes (24 used) at 0x000, 0x050 and 0x0A0, each followed by its
//!   sum (four bytes at +0x40). Each record is kept eight times: at its base and 0x100, 0x200, …,
//!   0x700 further on. When it starts, the game takes for each file the first copy whose marker
//!   (byte 22) is 1 and whose sum matches, and clears the file (all 0xFF) when there is none.
//! - The **header** at 0x0F0: the file played last, a byte that says the header is valid, and the
//!   brightness.
//!
//! The game writes the file being played every frame while it runs. An edit here goes into all
//! eight copies and the sums are made again, so the game takes the file as its own.

use std::fmt;

pub mod json;

/// The shell's file: the cartridge RAM's 64 KiB address range, both byte lanes.
pub const SIZE: usize = 0x1_0000;
/// The files' first copies.
pub const BASES: [usize; 3] = [0x000, 0x050, 0x0a0];
/// Copies of each file, this far apart.
pub const COPIES: usize = 8;
pub const COPY_STRIDE: usize = 0x100;
/// Bytes of a record the sum covers, and how many of them the game uses.
pub const LEN: usize = 32;
pub const USED: usize = 24;
/// The sum's four bytes, after the record.
pub const SUM_AT: usize = 0x40;
/// Byte 22 and 23 of a record are 1 in every file the game wrote.
pub const MARKER: usize = 22;
/// The header's bytes.
pub const LAST_FILE: usize = 0x0f0;
pub const HEADER_VALID: usize = 0x0f2;
pub const BRIGHTNESS: usize = 0x0f4;

/// A named value of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub key: &'static str,
    /// Its first byte in the record and its length (little-endian).
    pub at: usize,
    pub len: usize,
    /// Where the game keeps it while it runs (CPU address).
    pub wram: u32,
    pub max: u32,
    pub what: &'static str,
}

/// Every value a file holds, in record order.
pub const FIELDS: [Field; 13] = [
    Field {
        key: "room",
        at: 0,
        len: 4,
        wram: 0x0500_2e60,
        max: u32::MAX,
        what: "the room the file resumes in (5 a begun file, 31 the first stage's start, 33-63 \
               odd the save points: see `rooms`)",
    },
    Field {
        key: "time",
        at: 4,
        len: 4,
        wram: 0x0500_b980,
        max: u32::MAX,
        what: "play time in frames of 1/50 s (counted while a level runs)",
    },
    Field {
        key: "coins",
        at: 8,
        len: 4,
        wram: 0x0500_b988,
        max: 99_999,
        what: "the coin total (the level's coins are counted into it; halved at a game over)",
    },
    Field {
        key: "lives",
        at: 12,
        len: 2,
        wram: 0x0500_87a4,
        max: 99,
        what: "lives (3 again after a game over)",
    },
    Field {
        key: "mode",
        at: 14,
        len: 1,
        wram: 0x0500_b984,
        max: 1,
        what: "a switch the game sets from progress flags; 1 changes the gargoyle over the file's \
               door and the enemies (its meaning: open)",
    },
    Field {
        key: "stage",
        at: 15,
        len: 1,
        wram: 0x0500_b985,
        max: 255,
        what: "the stage the file has reached, shown on its door (the map opens stages up to it)",
    },
    Field {
        key: "b16",
        at: 16,
        len: 1,
        wram: 0x0500_87b0,
        max: 255,
        what: "a byte the game shows as a number on some screens (open)",
    },
    Field {
        key: "b17",
        at: 17,
        len: 1,
        wram: 0x0500_9090,
        max: 255,
        what: "game state saved with the file (open)",
    },
    Field {
        key: "b18",
        at: 18,
        len: 1,
        wram: 0x0500_9091,
        max: 255,
        what: "game state saved with the file (open)",
    },
    Field {
        key: "b19",
        at: 19,
        len: 1,
        wram: 0x0500_9092,
        max: 255,
        what: "game state saved with the file (open)",
    },
    Field {
        key: "b20",
        at: 20,
        len: 1,
        wram: 0x0500_9093,
        max: 255,
        what: "game state saved with the file (open)",
    },
    Field {
        key: "b21",
        at: 21,
        len: 1,
        wram: 0x0500_9094,
        max: 255,
        what: "game state saved with the file (open)",
    },
    Field {
        key: "marker",
        at: MARKER,
        len: 2,
        wram: 0,
        max: 0xffff,
        what: "0x0101 in every file the game wrote (a copy without it is not taken)",
    },
];

/// The field named `key` (`events`, its name before its meaning was known, for `room`).
pub fn field(key: &str) -> Option<&'static Field> {
    let key = if key == "events" { "room" } else { key };
    FIELDS.iter().find(|f| f.key == key)
}

/// The rooms a file can resume in that the developer menu offers: the first stage's start and
/// the thirteen save points (the elevator between the stages), with the stage reached the game
/// sets at each (found 2026-12-05 by starting files in every room, docs/SAVES.md). Rooms 329-341
/// are the same save points without raising the stage reached; 39, 49 and 59 the boss stages'
/// rooms, which end at once when started without the stage before them.
pub const ROOMS: [(u32, &str, u8); 14] = [
    (31, "START", 0),
    (33, "SAVE POINT 1", 1),
    (35, "SAVE POINT 2", 2),
    (37, "SAVE POINT 3", 3),
    (41, "SAVE POINT 4", 4),
    (43, "SAVE POINT 5", 5),
    (45, "SAVE POINT 6", 6),
    (47, "SAVE POINT 7", 7),
    (51, "SAVE POINT 8", 8),
    (53, "SAVE POINT 9", 9),
    (55, "SAVE POINT 10", 10),
    (57, "SAVE POINT 11", 11),
    (61, "SAVE POINT 12", 12),
    (63, "SAVE POINT 13", 13),
];

/// Makes the file played last (file 1 when none is begun) resume in `room` with the stage
/// reached at least the room's, as the editor would: the game goes there when the file is
/// started.
pub fn teleport(sram: &mut [u8], room: u32) -> Result<(), Error> {
    let stage = ROOMS
        .iter()
        .find(|r| r.0 == room)
        .map(|r| r.2)
        .ok_or_else(|| Error::Value(format!("room {room}: not one of `ROOMS`")))?;
    let mut save = Save::parse(sram)?;
    let mut n = usize::from(save.last_file()) + 1;
    let mut r = match save.record(n) {
        Ok(r) => r,
        Err(_) => {
            n = 1;
            save.record(1).unwrap_or_else(|_| Record::new_file())
        }
    };
    r.set(field("room").unwrap(), room)?;
    let s = field("stage").unwrap();
    let reached = r.get(s).max(u32::from(stage));
    r.set(s, reached)?;
    save.put(n, &r)?;
    save.set_header(Some(n), None)?;
    sram.copy_from_slice(&save.bytes);
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Size(usize),
    File(usize),
    Empty(usize),
    Value(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Size(n) => write!(
                f,
                "{n} bytes: a Virtual Boy Wario Land save (VBWarioLand.sav) has {SIZE}"
            ),
            Error::File(n) => write!(f, "file {n}: the files are 1, 2 and 3"),
            Error::Empty(n) => write!(
                f,
                "file {n} is empty (no copy is valid): begin it in the game, or `new` it here"
            ),
            Error::Value(s) => f.write_str(s),
        }
    }
}

impl std::error::Error for Error {}

/// A file's 32 record bytes (the game's bytes, without the odd lanes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Record(pub [u8; LEN]);

impl Record {
    /// What the game writes when a file is begun: the flags of a new file, three lives,
    /// everything else 0, the marker; the unused bytes stay 0xFF.
    pub fn new_file() -> Record {
        let mut r = [0u8; LEN];
        r[0] = 0x05;
        r[12] = 3;
        r[MARKER] = 1;
        r[MARKER + 1] = 1;
        r[USED..].fill(0xff);
        Record(r)
    }

    pub fn get(&self, f: &Field) -> u32 {
        (0..f.len).fold(0, |v, i| v | u32::from(self.0[f.at + i]) << (8 * i))
    }

    pub fn set(&mut self, f: &Field, v: u32) -> Result<(), Error> {
        if v > f.max {
            return Err(Error::Value(format!("{} = {v}: at most {}", f.key, f.max)));
        }
        for i in 0..f.len {
            self.0[f.at + i] = (v >> (8 * i)) as u8;
        }
        Ok(())
    }

    /// The sum the game keeps: of the record's 16 words with only their even-address bytes.
    pub fn sum(&self) -> u32 {
        (0..LEN / 2)
            .map(|k| u32::from(self.0[2 * k]) | u32::from(self.0[2 * k + 1]) << 16)
            .fold(0, u32::wrapping_add)
    }
}

/// How one copy of a file stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyState {
    pub at: usize,
    pub record: Record,
    pub stored_sum: u32,
    /// The marker is 1 and the sum matches: the game would take it.
    pub valid: bool,
}

/// A whole save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Save {
    pub bytes: Vec<u8>,
}

impl Save {
    pub fn parse(bytes: &[u8]) -> Result<Save, Error> {
        if bytes.len() != SIZE {
            return Err(Error::Size(bytes.len()));
        }
        Ok(Save {
            bytes: bytes.to_vec(),
        })
    }

    /// A cartridge RAM as the game leaves it on its first start: the three files empty.
    pub fn blank() -> Save {
        let mut s = Save {
            bytes: vec![0; SIZE],
        };
        for n in 1..=3 {
            s.erase(n).unwrap();
        }
        s
    }

    fn base(n: usize) -> Result<usize, Error> {
        n.checked_sub(1)
            .and_then(|i| BASES.get(i))
            .copied()
            .ok_or(Error::File(n))
    }

    /// The eight copies of file `n` (1–3).
    pub fn copies(&self, n: usize) -> Result<[CopyState; COPIES], Error> {
        let base = Save::base(n)?;
        Ok(std::array::from_fn(|c| {
            let at = base + c * COPY_STRIDE;
            let record = Record(std::array::from_fn(|d| self.bytes[at + 2 * d]));
            let stored_sum = (0..4).fold(0, |v, i| {
                v | u32::from(self.bytes[at + SUM_AT + 2 * i]) << (8 * i)
            });
            let valid = record.0[MARKER] == 1 && record.sum() == stored_sum;
            CopyState {
                at,
                record,
                stored_sum,
                valid,
            }
        }))
    }

    /// The copy the game takes for file `n`, if any: the first valid one.
    pub fn chosen(&self, n: usize) -> Result<Option<CopyState>, Error> {
        Ok(self.copies(n)?.into_iter().find(|c| c.valid))
    }

    /// File `n` as the game would load it.
    pub fn record(&self, n: usize) -> Result<Record, Error> {
        self.chosen(n)?.map(|c| c.record).ok_or(Error::Empty(n))
    }

    /// Writes `r` into all eight copies of file `n`, both byte lanes as the game's halfword
    /// stores leave them, with its sum.
    pub fn put(&mut self, n: usize, r: &Record) -> Result<(), Error> {
        let base = Save::base(n)?;
        let sum = r.sum();
        for c in 0..COPIES {
            let at = base + c * COPY_STRIDE;
            for k in 0..LEN / 2 {
                let (lo, hi) = (r.0[2 * k], r.0[2 * k + 1]);
                self.bytes[at + 4 * k] = lo;
                self.bytes[at + 4 * k + 1] = hi;
                self.bytes[at + 4 * k + 2] = hi;
                self.bytes[at + 4 * k + 3] = if hi & 0x80 != 0 { 0xff } else { 0 };
            }
            for i in 0..4 {
                self.bytes[at + SUM_AT + 2 * i] = (sum >> (8 * i)) as u8;
            }
        }
        Ok(())
    }

    /// Clears file `n` as the game does (every byte of its copies 0xFF).
    pub fn erase(&mut self, n: usize) -> Result<(), Error> {
        let base = Save::base(n)?;
        for c in 0..COPIES {
            let at = base + c * COPY_STRIDE;
            self.bytes[at..at + SUM_AT + 8].fill(0xff);
        }
        Ok(())
    }

    /// Makes every sum again from each copy's own bytes (the game then takes a copy whose sum was
    /// wrong, if its marker is 1).
    pub fn fix(&mut self) {
        for &base in &BASES {
            for c in 0..COPIES {
                let at = base + c * COPY_STRIDE;
                let r = Record(std::array::from_fn(|d| self.bytes[at + 2 * d]));
                let sum = r.sum();
                for i in 0..4 {
                    self.bytes[at + SUM_AT + 2 * i] = (sum >> (8 * i)) as u8;
                }
            }
        }
    }

    /// Writes the copy the game takes over all eight, for every file that has one.
    pub fn sync(&mut self) {
        for n in 1..=3 {
            if let Ok(r) = self.record(n) {
                self.put(n, &r).unwrap();
            }
        }
    }

    pub fn last_file(&self) -> u8 {
        self.bytes[LAST_FILE]
    }

    pub fn header_valid(&self) -> bool {
        self.bytes[HEADER_VALID] == 1
    }

    pub fn brightness(&self) -> u8 {
        self.bytes[BRIGHTNESS]
    }

    /// The header: the file played last (1–3), the brightness (0–5); marked valid.
    pub fn set_header(
        &mut self,
        last_file: Option<usize>,
        brightness: Option<u8>,
    ) -> Result<(), Error> {
        if let Some(n) = last_file {
            Save::base(n)?;
            self.bytes[LAST_FILE] = (n - 1) as u8;
        }
        if let Some(b) = brightness {
            if b > 5 {
                return Err(Error::Value(format!("brightness {b}: 0 to 5")));
            }
            self.bytes[BRIGHTNESS] = b;
        }
        self.bytes[HEADER_VALID] = 1;
        Ok(())
    }
}

/// A change the developer menu makes to the running game (docs/DEVELOPMENT.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveEdit {
    Coins(u32),
    Lives(u16),
}

/// Makes `e` in the running game: in WRAM (`wram`, 64 KiB from 0x0500_0000), where the game keeps
/// the value while it runs and from where it writes the next save, and in the file played last in
/// the cartridge RAM (`sram`), as the editor makes it (all eight copies, the sums again). An error
/// when no file is begun yet.
pub fn live_edit(wram: &mut [u8], sram: &mut [u8], e: LiveEdit) -> Result<(), Error> {
    let mut save = Save::parse(sram)?;
    let n = usize::from(save.last_file()) + 1;
    let mut r = save.record(n)?;
    let (f, v) = match e {
        LiveEdit::Coins(c) => (field("coins").unwrap(), c),
        LiveEdit::Lives(l) => (field("lives").unwrap(), u32::from(l)),
    };
    r.set(f, v)?;
    save.put(n, &r)?;
    let at = (f.wram & 0xffff) as usize;
    for i in 0..f.len {
        wram[at + i] = (v >> (8 * i)) as u8;
    }
    sram.copy_from_slice(&save.bytes);
    Ok(())
}

/// Play time in frames as `h:mm:ss`.
pub fn clock(frames: u32) -> String {
    let s = frames / 50;
    format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// `h:mm:ss`, `m:ss` or a number of frames.
pub fn parse_time(t: &str) -> Option<u32> {
    let parts: Vec<&str> = t.split(':').collect();
    if parts.len() == 1 {
        return parse_number(t);
    }
    let mut s = 0u32;
    for p in &parts {
        s = s.checked_mul(60)?.checked_add(p.parse().ok()?)?;
    }
    s.checked_mul(50)
}

/// Decimal or `0x` hexadecimal.
pub fn parse_number(t: &str) -> Option<u32> {
    match t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16).ok(),
        None => t.parse().ok(),
    }
}

/// One file's values, a line each.
pub fn describe(r: &Record) -> String {
    let mut s = String::new();
    for f in &FIELDS {
        let v = r.get(f);
        let shown = match f.key {
            "room" => format!("{v}"),
            "time" => format!("{} ({v} frames)", clock(v)),
            "marker" => format!("0x{v:04x}"),
            _ => v.to_string(),
        };
        s.push_str(&format!("  {:<7} {shown:<24} {}\n", f.key, f.what));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_round_trips_through_every_copy() {
        let mut s = Save::blank();
        for n in 1..=3 {
            assert_eq!(s.record(n), Err(Error::Empty(n)));
        }
        let mut r = Record::new_file();
        r.set(field("coins").unwrap(), 12_345).unwrap();
        r.set(field("time").unwrap(), parse_time("1:02:03").unwrap())
            .unwrap();
        s.put(2, &r).unwrap();
        assert_eq!(s.record(2), Ok(r));
        assert!(s.copies(2).unwrap().iter().all(|c| c.valid));
        assert_eq!(s.record(1), Err(Error::Empty(1)));
        assert_eq!(clock(r.get(field("time").unwrap())), "1:02:03");
        assert!(r.set(field("coins").unwrap(), 100_000).is_err());
    }

    #[test]
    fn the_game_takes_the_first_valid_copy() {
        let mut s = Save::blank();
        let mut a = Record::new_file();
        a.set(field("lives").unwrap(), 7).unwrap();
        s.put(1, &a).unwrap();
        // The first copy damaged: the second one is taken; sync repairs the first.
        s.bytes[2 * 12] = 9;
        assert!(!s.copies(1).unwrap()[0].valid);
        assert_eq!(s.chosen(1).unwrap().unwrap().at, 0x100);
        s.sync();
        assert!(s.copies(1).unwrap()[0].valid);
        assert_eq!(s.record(1).unwrap().get(field("lives").unwrap()), 7);
        // Without the marker no copy counts.
        let mut b = a;
        b.0[MARKER] = 0;
        s.put(1, &b).unwrap();
        assert_eq!(s.record(1), Err(Error::Empty(1)));
    }

    /// The sum as the game computes it: its 16 words masked to 0x00FF00FF, added.
    #[test]
    fn the_sum_is_the_games() {
        let mut s = Save::blank();
        let r = Record::new_file();
        s.put(3, &r).unwrap();
        let base = BASES[2];
        let words = (0..16).map(|k| {
            let o = base + 4 * k;
            u32::from_le_bytes(s.bytes[o..o + 4].try_into().unwrap()) & 0x00ff_00ff
        });
        assert_eq!(words.fold(0, u32::wrapping_add), r.sum());
    }
}
