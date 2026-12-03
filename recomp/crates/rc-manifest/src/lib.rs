// SPDX-License-Identifier: MIT
//! The game manifests (`games/<id>/game.toml`) and the catalogue of what they pin.
//!
//! A manifest names a game, the ROM dumps it runs (by size and SHA-256, with what their header
//! says), the colour packs made for them (where to fetch them, by size and SHA-256) and the
//! discovery seeds for the recompiler. [`Catalog::identify`] and [`Catalog::identify_colorpack`]
//! match bytes against every manifest. Nothing here reads files except [`Catalog::load_dir`]; the
//! browser converter parses manifests built into it.

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::path::Path;

pub type Error = String;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub game: Game,
    #[serde(default, rename = "rom")]
    pub roms: Vec<RomEntry>,
    #[serde(default, rename = "colorpack")]
    pub colorpacks: Vec<ColorPackEntry>,
    #[serde(default)]
    pub discover: Discover,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Game {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub title_ja: Option<String>,
    /// File and folder names of the packages.
    pub stem: String,
}

/// One pinned cartridge dump.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RomEntry {
    pub id: String,
    /// The dump's name in the No-Intro catalogue.
    pub name: String,
    #[serde(default)]
    pub languages: Vec<String>,
    pub size: u64,
    pub sha256: String,
    #[serde(default)]
    pub sha1: Option<String>,
    pub crc32: String,
    /// The header's title, decoded as [`rc_vb::decode_title`] does.
    pub title: String,
    pub maker: String,
    pub game_code: String,
    pub version: u8,
    #[serde(default)]
    pub notes: Option<String>,
}

/// A colour pack for one of the ROMs: someone else's work, fetched from where it lives.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColorPackEntry {
    pub id: String,
    /// The [`RomEntry::id`] it colours.
    pub rom: String,
    pub name: String,
    /// The project it comes from.
    pub source: String,
    /// Its license (SPDX), shown to the player; the pack is never part of our downloads.
    pub license: String,
    /// Where to fetch it: a pinned revision, served with CORS for the converter page.
    pub url: String,
    /// The file name it is saved under (and looked for under).
    pub file: String,
    pub size: u64,
    pub sha256: String,
}

/// Seeds and hints for the code discovery (M2).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Discover {
    /// Entry points as hex addresses (`"07001000"`).
    #[serde(default)]
    pub seeds: Vec<String>,
    /// Places that are data, not code (hex addresses): the discovery never decodes there.
    #[serde(default)]
    pub data: Vec<String>,
    /// A file beside the manifest with more seeds, one hex address a line (`recomp seeds` writes
    /// it from run traces, so the converter, which has none, finds the same code).
    #[serde(default)]
    pub seeds_file: Option<String>,
    /// The seeds read from `seeds_file` ([`Manifest::add_seeds`]).
    #[serde(skip)]
    pub file_seeds: Vec<String>,
}

impl Discover {
    pub fn seed_list(&self) -> Result<Vec<u32>, Error> {
        self.seeds
            .iter()
            .chain(&self.file_seeds)
            .map(|s| parse_addr(s))
            .collect()
    }

    pub fn data_list(&self) -> Result<Vec<u32>, Error> {
        self.data.iter().map(|s| parse_addr(s)).collect()
    }
}

/// A code address in hex without `0x`; halfword-aligned.
pub fn parse_addr(s: &str) -> Result<u32, Error> {
    let a = u32::from_str_radix(s, 16).map_err(|e| format!("{s:?}: {e}"))?;
    if a & 1 != 0 {
        return Err(format!("{s:?}: code addresses are halfword-aligned"));
    }
    Ok(a)
}

fn is_hex(s: &str, n: usize) -> bool {
    s.len() == n && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

impl Manifest {
    /// Adds the lines of the seeds file (`# comments` and blank lines skipped).
    pub fn add_seeds(&mut self, text: &str) -> Result<(), Error> {
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            if !line.is_empty() {
                parse_addr(line).map_err(|e| format!("seeds file: {e}"))?;
                self.discover.file_seeds.push(line.to_string());
            }
        }
        Ok(())
    }

    pub fn parse(text: &str) -> Result<Manifest, Error> {
        let m: Manifest = toml::from_str(text).map_err(|e| e.to_string())?;
        m.check()?;
        Ok(m)
    }

    /// The manifest's own consistency: hashes in form, sizes possible, packs for known ROMs.
    pub fn check(&self) -> Result<(), Error> {
        if self.schema != 1 {
            return Err(format!("schema {} (expected 1)", self.schema));
        }
        for r in &self.roms {
            if !is_hex(&r.sha256, 64) {
                return Err(format!(
                    "rom {}: sha256 is not 64 lowercase hex digits",
                    r.id
                ));
            }
            if r.sha1.as_deref().is_some_and(|s| !is_hex(s, 40)) {
                return Err(format!("rom {}: sha1 is not 40 lowercase hex digits", r.id));
            }
            if !is_hex(&r.crc32, 8) {
                return Err(format!("rom {}: crc32 is not 8 lowercase hex digits", r.id));
            }
            if !(r.size as usize).is_power_of_two() || r.size as usize > rc_vb::ROM_MAX {
                return Err(format!(
                    "rom {}: size is not a power of two up to 16 MiB",
                    r.id
                ));
            }
        }
        for c in &self.colorpacks {
            if !self.roms.iter().any(|r| r.id == c.rom) {
                return Err(format!("colorpack {}: no rom {:?}", c.id, c.rom));
            }
            if !is_hex(&c.sha256, 64) {
                return Err(format!(
                    "colorpack {}: sha256 is not 64 lowercase hex digits",
                    c.id
                ));
            }
            if !c.url.starts_with("https://") {
                return Err(format!("colorpack {}: the url is not https", c.id));
            }
            if c.file.contains(['/', '\\']) {
                return Err(format!("colorpack {}: file is a path", c.id));
            }
        }
        self.discover.seed_list()?;
        self.discover.data_list()?;
        Ok(())
    }

    /// The colour packs made for a ROM.
    pub fn colorpacks_for<'a>(
        &'a self,
        rom: &'a RomEntry,
    ) -> impl Iterator<Item = &'a ColorPackEntry> {
        self.colorpacks.iter().filter(move |c| c.rom == rom.id)
    }
}

/// Every manifest, and what they pin.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub games: Vec<Manifest>,
}

/// A ROM the catalogue knows.
#[derive(Debug, Clone, Copy)]
pub struct Hit<'a> {
    pub game: &'a Manifest,
    pub rom: &'a RomEntry,
}

/// A colour pack the catalogue knows.
#[derive(Debug, Clone, Copy)]
pub struct PackHit<'a> {
    pub game: &'a Manifest,
    pub pack: &'a ColorPackEntry,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Catalog {
    /// Every `<dir>/*/game.toml`, sorted by game id.
    pub fn load_dir(dir: &Path) -> Result<Catalog, Error> {
        let mut games = Vec::new();
        let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for e in entries {
            let path = e.map_err(|e| e.to_string())?.path().join("game.toml");
            if path.is_file() {
                let text = std::fs::read_to_string(&path)
                    .map_err(|e| format!("{}: {e}", path.display()))?;
                let mut m =
                    Manifest::parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                if let Some(f) = m.discover.seeds_file.clone() {
                    let seeds = path.with_file_name(&f);
                    // A missing seeds file is no error: `recomp seeds` makes it.
                    if let Ok(text) = std::fs::read_to_string(&seeds) {
                        m.add_seeds(&text)
                            .map_err(|e| format!("{}: {e}", seeds.display()))?;
                    }
                }
                games.push(m);
            }
        }
        games.sort_by(|a, b| a.game.id.cmp(&b.game.id));
        Ok(Catalog { games })
    }

    /// Manifests with their seeds files' text (for programs that carry both built in: the
    /// converter outside a checkout, the browser).
    pub fn from_texts_with_seeds(texts: &[(&str, &str)]) -> Result<Catalog, Error> {
        let games = texts
            .iter()
            .map(|(t, seeds)| {
                let mut m = Manifest::parse(t)?;
                m.add_seeds(seeds)?;
                Ok(m)
            })
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(Catalog { games })
    }

    pub fn from_texts(texts: &[&str]) -> Result<Catalog, Error> {
        let games = texts
            .iter()
            .map(|t| Manifest::parse(t))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Catalog { games })
    }

    /// The pinned ROM these bytes are, by size and SHA-256.
    pub fn identify(&self, bytes: &[u8]) -> Option<Hit<'_>> {
        let len = bytes.len() as u64;
        if !self
            .games
            .iter()
            .flat_map(|g| &g.roms)
            .any(|r| r.size == len)
        {
            return None;
        }
        let sha = sha256_hex(bytes);
        self.games.iter().find_map(|game| {
            game.roms
                .iter()
                .find(|r| r.size == len && r.sha256 == sha)
                .map(|rom| Hit { game, rom })
        })
    }

    /// The pinned colour pack these bytes are, by size and SHA-256.
    pub fn identify_colorpack(&self, bytes: &[u8]) -> Option<PackHit<'_>> {
        let len = bytes.len() as u64;
        if !self
            .games
            .iter()
            .flat_map(|g| &g.colorpacks)
            .any(|c| c.size == len)
        {
            return None;
        }
        let sha = sha256_hex(bytes);
        self.games.iter().find_map(|game| {
            game.colorpacks
                .iter()
                .find(|c| c.size == len && c.sha256 == sha)
                .map(|pack| PackHit { game, pack })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: &str = include_str!("../../../../games/vbwarioland/game.toml");

    #[test]
    fn the_repository_manifest_is_consistent() {
        let m = Manifest::parse(GAME).unwrap();
        assert_eq!(m.game.id, "vbwarioland");
        assert_eq!(m.roms.len(), 1);
        let r = &m.roms[0];
        assert_eq!(
            r.title,
            rc_vb::decode_title(&[
                b'V', b'B', b' ', 0xdc, 0xd8, 0xb5, 0xd7, 0xdd, 0xc4, 0xde, b' ', b' ', b' ', b' ',
                b' ', b' ', b' ', b' ', b' ', b' ',
            ])
        );
        assert_eq!(m.colorpacks_for(r).count(), 1);
    }

    #[test]
    fn a_pack_for_an_unknown_rom_is_refused() {
        let bad = GAME.replace("rom = \"ju\"", "rom = \"eu\"");
        assert!(Manifest::parse(&bad).unwrap_err().contains("no rom"));
    }

    #[test]
    fn unknown_bytes_are_not_identified() {
        let c = Catalog::from_texts(&[GAME]).unwrap();
        assert!(c.identify(&[0u8; 0x1000]).is_none());
        assert!(c.identify_colorpack(&[0u8; 0x1000]).is_none());
    }

    /// The player's files in `orig/`, when they are there.
    #[test]
    #[ignore]
    fn the_dump_and_the_pack_are_identified() {
        let c = Catalog::from_texts(&[GAME]).unwrap();
        let orig = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../orig");
        let rom = std::fs::read(orig.join("Virtual Boy Wario Land (JU) [!].vb")).unwrap();
        let hit = c.identify(&rom).unwrap();
        let h = rc_vb::Rom::new(&rom).unwrap().header();
        assert_eq!(h.title, hit.rom.title);
        assert_eq!(h.maker, hit.rom.maker);
        assert_eq!(h.game_code, hit.rom.game_code);
        assert_eq!(format!("{:08x}", rc_vb::crc32(&rom)), hit.rom.crc32);
        let pack = std::fs::read(orig.join(&hit.game.colorpacks[0].file)).unwrap();
        assert_eq!(c.identify_colorpack(&pack).unwrap().pack.rom, hit.rom.id);
    }
}
