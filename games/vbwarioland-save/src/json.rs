// SPDX-License-Identifier: MIT
//! The save as JSON (docs/SAVES.md, "The JSON save"): what the shell and the browser write,
//! readable and editable by hand, made into the cartridge RAM when the game starts. As
//! WarioLand3Recomp's JSON save.
//!
//! Every byte the game reads has a place of its own: each file's values by name (the ones whose
//! meaning is open by their byte, `b16`–`b21`), the header, and any other byte of the cartridge
//! RAM that is not zero in `other` (none in the saves seen so far). A save made into JSON and back
//! is the same save to the game: each file once, as the game takes it (its first valid copy),
//! written into all eight copies with their sums; a file without a valid copy is `null` and
//! cleared, as the game clears it. The odd byte lanes, which the game never reads, are made as
//! its halfword stores leave them. What the original cannot keep goes into `extra`, which the
//! game never sees and the shell keeps as it finds it (with fields of its own: when it wrote, how
//! often, how long the game ran).

use crate::{field, Error, Record, Save, BASES, COPIES, COPY_STRIDE, LEN, MARKER, SIZE, SUM_AT};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

/// The `format` of a file.
pub const FORMAT: &str = "Virtual Boy Wario Land save";
/// The `version` this writes and reads (no other).
pub const VERSION: u32 = 1;

/// A whole save.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct File {
    pub format: String,
    pub version: u32,
    /// Files 1, 2 and 3; `null`: empty.
    pub files: Vec<Option<Entry>>,
    pub header: Header,
    /// Bytes of the cartridge RAM outside the files and the header that are not zero, by offset
    /// (`0x8000`) as runs of hexadecimal bytes: none in the saves seen so far.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub other: BTreeMap<String, String>,
    /// More than the original keeps; the game never sees it.
    #[serde(default)]
    pub extra: Extra,
}

/// One file, as the game keeps it while it runs (docs/SAVES.md, "A file's record").
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Entry {
    /// The room the file resumes in (31: the first stage's start, 33–63 odd: the save points).
    #[serde(alias = "events")]
    pub room: u32,
    /// Play time in frames of 1/50 s, counted while a level runs.
    pub time: u32,
    /// The coin total, 0–99 999.
    pub coins: u32,
    pub lives: u16,
    /// 0 or 1, set by the game from progress flags (its meaning: open).
    pub mode: u8,
    /// The stage reached, the number on the file's door.
    pub stage: u8,
    /// Bytes 16–21, game state saved with the file (their meaning: open).
    pub b16: u8,
    pub b17: u8,
    pub b18: u8,
    pub b19: u8,
    pub b20: u8,
    pub b21: u8,
    /// Bytes 22–23: 0x0101 in every file the game wrote (written as 257 only when it differs).
    #[serde(default = "marker", skip_serializing_if = "is_marker")]
    pub marker: u16,
    /// Bytes 24–31, unused but in the sum: hexadecimal, when not all 0xFF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unused: Option<String>,
}

fn marker() -> u16 {
    0x0101
}

fn is_marker(m: &u16) -> bool {
    *m == 0x0101
}

/// The header at 0x0F0, the bytes as the game keeps them.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Header {
    /// The file played last, 1–3 (the byte plus one).
    pub last_file: u16,
    /// 1 when the game wrote the header (it reads the brightness only then).
    pub valid: u8,
    /// 0–5 (3 by default).
    pub brightness: u8,
}

/// What the original save cannot hold. Fields not named here stay as they are.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Extra {
    /// The program that wrote the file last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// When it wrote it (UTC, ISO 8601).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub written: Option<String>,
    /// How often the game saved into this file.
    #[serde(default)]
    pub writes: u64,
    /// How long the game ran with this file, in seconds (paused or not).
    #[serde(default)]
    pub play_seconds: u64,
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// The header's bytes the game reads (even addresses): they have names.
const HEADER: [usize; 3] = [crate::LAST_FILE, crate::HEADER_VALID, crate::BRIGHTNESS];

/// Whether offset `o` belongs to a file's copies (record, sum, the odd lanes) or the header's
/// named bytes: everything else is `other`.
fn known(o: usize) -> bool {
    let in_file = o < COPIES * COPY_STRIDE
        && BASES
            .iter()
            .any(|&b| (b..b + SUM_AT + 8).contains(&(o % COPY_STRIDE)));
    in_file || HEADER.contains(&o)
}

impl Entry {
    fn from_record(r: &Record) -> Entry {
        let g = |k: &str| r.get(field(k).unwrap());
        let unused = &r.0[crate::USED..];
        Entry {
            room: g("room"),
            time: g("time"),
            coins: g("coins"),
            lives: g("lives") as u16,
            mode: g("mode") as u8,
            stage: g("stage") as u8,
            b16: g("b16") as u8,
            b17: g("b17") as u8,
            b18: g("b18") as u8,
            b19: g("b19") as u8,
            b20: g("b20") as u8,
            b21: g("b21") as u8,
            marker: g("marker") as u16,
            unused: unused.iter().any(|&b| b != 0xff).then(|| hex(unused)),
        }
    }

    fn to_record(&self, n: usize) -> Result<Record, Error> {
        let mut r = Record::new_file();
        let values: [(&str, u32); 13] = [
            ("room", self.room),
            ("time", self.time),
            ("coins", self.coins),
            ("lives", u32::from(self.lives)),
            ("mode", u32::from(self.mode)),
            ("stage", u32::from(self.stage)),
            ("b16", u32::from(self.b16)),
            ("b17", u32::from(self.b17)),
            ("b18", u32::from(self.b18)),
            ("b19", u32::from(self.b19)),
            ("b20", u32::from(self.b20)),
            ("b21", u32::from(self.b21)),
            ("marker", u32::from(self.marker)),
        ];
        for (k, v) in values {
            r.set(field(k).unwrap(), v)
                .map_err(|e| Error::Value(format!("files[{}]: {e}", n - 1)))?;
        }
        if let Some(u) = &self.unused {
            let b = unhex(u, &format!("files[{}].unused", n - 1))?;
            if b.len() != LEN - crate::USED {
                return Err(Error::Value(format!(
                    "files[{}].unused: {} bytes, not {}",
                    n - 1,
                    b.len(),
                    LEN - crate::USED
                )));
            }
            r.0[crate::USED..].copy_from_slice(&b);
        }
        if r.0[MARKER] != 1 {
            return Err(Error::Value(format!(
                "files[{}].marker: the game takes no file whose byte 22 is not 1 (use null for an \
                 empty file)",
                n - 1
            )));
        }
        Ok(r)
    }
}

impl File {
    /// The save as the game would take it.
    pub fn from_save(s: &Save) -> File {
        let files = (1..=3)
            .map(|n| s.record(n).ok().map(|r| Entry::from_record(&r)))
            .collect();
        let mut other = BTreeMap::new();
        let mut o = 0;
        while o < SIZE {
            if known(o) || s.bytes[o] == 0 {
                o += 1;
                continue;
            }
            let start = o;
            while o < SIZE && !known(o) && s.bytes[o] != 0 {
                o += 1;
            }
            other.insert(format!("0x{start:04x}"), hex(&s.bytes[start..o]));
        }
        File {
            format: FORMAT.into(),
            version: VERSION,
            files,
            header: Header {
                last_file: u16::from(s.last_file()) + 1,
                valid: s.bytes[crate::HEADER_VALID],
                brightness: s.brightness(),
            },
            other,
            extra: Extra::default(),
        }
    }

    /// The cartridge RAM this file stands for.
    pub fn to_save(&self) -> Result<Save, Error> {
        if self.format != FORMAT {
            return Err(Error::Value(format!(
                "format {:?}: not {FORMAT:?}",
                self.format
            )));
        }
        if self.version != VERSION {
            return Err(Error::Value(format!(
                "version {}: this program reads version {VERSION}",
                self.version
            )));
        }
        if self.files.len() != 3 {
            return Err(Error::Value(format!(
                "files: {} entries, not 3 (null for an empty file)",
                self.files.len()
            )));
        }
        let mut s = Save {
            bytes: vec![0; SIZE],
        };
        for (i, f) in self.files.iter().enumerate() {
            let n = i + 1;
            // Cleared first, as the game does (the bytes a record leaves, the sums' odd lanes,
            // stay 0xFF as in every save it wrote).
            s.erase(n)?;
            if let Some(e) = f {
                s.put(n, &e.to_record(n)?)?;
            }
        }
        let h = &self.header;
        let last = h
            .last_file
            .checked_sub(1)
            .and_then(|v| u8::try_from(v).ok())
            .ok_or_else(|| Error::Value(format!("header.last_file {}: 1 to 3", h.last_file)))?;
        s.bytes[crate::LAST_FILE] = last;
        s.bytes[crate::HEADER_VALID] = h.valid;
        s.bytes[crate::BRIGHTNESS] = h.brightness;
        for (at, bytes) in &self.other {
            let o = crate::parse_number(at)
                .map(|v| v as usize)
                .ok_or_else(|| Error::Value(format!("other: {at:?} is no offset")))?;
            let b = unhex(bytes, &format!("other[{at}]"))?;
            if o + b.len() > SIZE || (o..o + b.len()).any(known) {
                return Err(Error::Value(format!(
                    "other[{at}]: outside the cartridge RAM or over a file or the header"
                )));
            }
            s.bytes[o..o + b.len()].copy_from_slice(&b);
        }
        Ok(s)
    }
}

/// The JSON text of `save` with `extra`.
pub fn to_json(save: &Save, extra: &Extra) -> String {
    let mut f = File::from_save(save);
    f.extra = extra.clone();
    let mut text = serde_json::to_string_pretty(&f).expect("a save is always JSON");
    text.push('\n');
    text
}

/// A JSON save's cartridge RAM and its `extra`; a wrong value is an error with its name.
pub fn from_json(text: &str) -> Result<(Save, Extra), Error> {
    let f: File = serde_json::from_str(text).map_err(|e| Error::Value(format!("JSON: {e}")))?;
    let s = f.to_save()?;
    Ok((s, f.extra))
}

/// Whether `bytes` look like a JSON save rather than the raw cartridge RAM.
pub fn is_json(bytes: &[u8]) -> bool {
    bytes.len() != SIZE && bytes.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{')
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str, what: &str) -> Result<Vec<u8>, Error> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if !s.len().is_multiple_of(2) {
        return Err(Error::Value(format!("{what}: an odd number of hex digits")));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&s[i..i + 2], 16)
                .map_err(|_| Error::Value(format!("{what}: {:?} is not hexadecimal", &s[i..i + 2])))
        })
        .collect()
}

/// Now as an ISO 8601 date and time (UTC).
pub fn now_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    utc(secs)
}

/// Seconds since 1970 as an ISO 8601 date and time (the civil calendar from day numbers).
pub fn utc(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rest = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the game reads of a save: each file's chosen record, the header, every byte outside.
    fn as_the_game_reads(s: &Save) -> (Vec<Option<Record>>, Vec<u8>) {
        let files = (1..=3).map(|n| s.record(n).ok()).collect();
        let rest = (0..SIZE)
            .filter(|&o| !known(o) || HEADER.contains(&o))
            .map(|o| s.bytes[o])
            .collect();
        (files, rest)
    }

    #[test]
    fn a_save_through_json_is_the_same_to_the_game() {
        let mut s = Save::blank();
        let mut r = Record::new_file();
        r.set(field("coins").unwrap(), 4_321).unwrap();
        r.set(field("b19").unwrap(), 7).unwrap();
        r.0[30] = 0x12;
        s.put(2, &r).unwrap();
        // The first copy damaged: the game takes the second.
        s.bytes[BASES[1] + 2 * 8] ^= 1;
        s.set_header(Some(2), Some(4)).unwrap();
        s.bytes[0x8000] = 0x5a;
        s.bytes[0x8001] = 0x01;
        let extra = Extra {
            writes: 3,
            ..Extra::default()
        };
        let text = to_json(&s, &extra);
        assert!(text.contains("\"coins\": 4321"), "{text}");
        assert!(text.contains("\"0x8000\": \"5a01\""), "{text}");
        let (back, e) = from_json(&text).unwrap();
        assert_eq!(e.writes, 3);
        assert_eq!(as_the_game_reads(&back), as_the_game_reads(&s));
        // And again: the same text.
        assert_eq!(to_json(&back, &e), text);
    }

    #[test]
    fn wrong_values_are_named() {
        let s = Save::blank();
        let text = to_json(&s, &Extra::default());
        let bad = text.replacen("\"brightness\": 0", "\"brightness\": 300", 1);
        assert!(from_json(&bad).is_err());
        let mut f: File = serde_json::from_str(&text).unwrap();
        f.files[0] = Some(Entry::from_record(&Record::new_file()));
        f.files[0].as_mut().unwrap().coins = 100_000;
        let e = from_json(&serde_json::to_string(&f).unwrap()).unwrap_err();
        assert!(e.to_string().contains("files[0]") && e.to_string().contains("coins"));
        assert!(is_json(text.as_bytes()) && !is_json(&s.bytes));
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(1_780_000_000), "2026-05-28T20:26:40Z");
    }
}
