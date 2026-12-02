// SPDX-License-Identifier: MIT
//! `recomp`: the command line tool (docs/DEVELOPMENT.md).
//!
//! So far: `identify` and `info` for cartridge images, and `colorpack fetch` and `colorpack info`
//! for the colour packs the manifests pin. `discover`, `lift`, `convert` and `template` follow
//! with their milestones (docs/PLAN.md).

use rc_manifest::{Catalog, ColorPackEntry};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// The manifests built in, for a converter run outside a checkout.
const BUILT_IN: &[&str] = &[include_str!("../../../../games/vbwarioland/game.toml")];

const USAGE: &str = "\
recomp - Virtual Boy static recompiler

USAGE:
    recomp identify FILE...            which pinned ROM or colour pack each file is
    recomp info ROM                    header, vectors and the manifest's match
    recomp colorpack fetch [--dest DIR] [GAME]
                                       download the colour pack the manifest pins (curl), checked
                                       by SHA-256 (default destination: orig/)
    recomp colorpack info PACK         what a .vbcp holds
    recomp disasm ROM ADDR [COUNT]     the code at a CPU address (hex), for looking only: never
                                       commit, paste or upload it (CONTRIBUTING.md)";

fn catalog() -> Result<Catalog, String> {
    match Catalog::load_dir(Path::new("games")) {
        Ok(c) if !c.games.is_empty() => Ok(c),
        _ => Catalog::from_texts(BUILT_IN),
    }
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn identify(files: &[String]) -> Result<(), String> {
    let c = catalog()?;
    for f in files {
        let b = read(Path::new(f))?;
        if let Some(hit) = c.identify(&b) {
            println!(
                "{f}: {} — {} (rom {})",
                hit.game.game.title, hit.rom.name, hit.rom.id
            );
        } else if let Some(hit) = c.identify_colorpack(&b) {
            println!(
                "{f}: {} — {} for rom {}",
                hit.game.game.title, hit.pack.name, hit.pack.rom
            );
        } else {
            println!(
                "{f}: unknown (no manifest pins its SHA-256 {})",
                rc_manifest::sha256_hex(&b)
            );
        }
    }
    Ok(())
}

fn info(path: &str) -> Result<(), String> {
    let b = read(Path::new(path))?;
    let rom = rc_vb::Rom::new(&b)?;
    let h = rom.header();
    println!("size       {} bytes ({} KiB)", rom.len(), rom.len() / 1024);
    println!("crc32      {:08x}", rc_vb::crc32(&b));
    println!("sha256     {}", rc_manifest::sha256_hex(&b));
    println!("title      {:?}", h.title);
    println!("maker      {}", h.maker);
    println!("game code  {}", h.game_code);
    println!("version    {}", h.version);
    println!(
        "reset at   image offset {:#x}",
        rom.offset(rc_vb::vector::RESET)
    );
    match catalog()?.identify(&b) {
        Some(hit) => {
            let r = hit.rom;
            let same = r.title == h.title
                && r.maker == h.maker
                && r.game_code == h.game_code
                && r.version == h.version;
            println!(
                "manifest   {} ({}), header {}",
                hit.game.game.title,
                r.name,
                if same { "as recorded" } else { "DIFFERS" }
            );
        }
        None => println!("manifest   not a pinned dump"),
    }
    Ok(())
}

/// Downloads a pinned pack with curl (as TechnoMageRecomp's `recomp download`), checks it and
/// keeps it under its file name; a file already there with the right hash is kept.
fn fetch(pack: &ColorPackEntry, dest: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    let path = dest.join(&pack.file);
    if let Ok(b) = std::fs::read(&path) {
        if rc_manifest::sha256_hex(&b) == pack.sha256 {
            println!("{}: already there", path.display());
            return Ok(path);
        }
    }
    println!(
        "{} ({}, {})\n  from {}",
        pack.name, pack.license, pack.source, pack.url
    );
    let part = path.with_extension("part");
    let status = Command::new("curl")
        .args(["-fL", "--retry", "3", "--proto", "=https", "-o"])
        .arg(&part)
        .arg(&pack.url)
        .status()
        .map_err(|e| format!("curl: {e} (curl is needed for downloads)"))?;
    if !status.success() {
        let _ = std::fs::remove_file(&part);
        return Err(format!("curl failed ({status})"));
    }
    let b = read(&part)?;
    let sha = rc_manifest::sha256_hex(&b);
    if b.len() as u64 != pack.size || sha != pack.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err(format!(
            "the download is not the pinned pack ({} bytes, SHA-256 {sha})",
            b.len()
        ));
    }
    std::fs::rename(&part, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{}: ok", path.display());
    Ok(path)
}

fn colorpack(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("fetch") => {
            let mut dest = PathBuf::from("orig");
            let mut game = None;
            let mut it = args[1..].iter();
            while let Some(a) = it.next() {
                match a.as_str() {
                    "--dest" => dest = it.next().ok_or("--dest needs a folder")?.into(),
                    g => game = Some(g.to_string()),
                }
            }
            let c = catalog()?;
            let mut any = false;
            for m in c
                .games
                .iter()
                .filter(|m| game.as_ref().is_none_or(|g| *g == m.game.id))
            {
                for p in &m.colorpacks {
                    fetch(p, &dest)?;
                    any = true;
                }
            }
            if !any {
                return Err("no manifest pins a colour pack for that".into());
            }
            Ok(())
        }
        Some("info") => {
            let path = args.get(1).ok_or(USAGE)?;
            let b = read(Path::new(path))?;
            let p = rc_colorpack::Pack::parse(&b)?;
            println!("tiles      {}", p.len());
            println!(
                "painted    {} pixels",
                p.tiles().map(|t| t.painted.count_ones()).sum::<u32>()
            );
            println!(
                "further    {} bytes (palette and map cell colours, contexts: not read yet)",
                p.rest.len()
            );
            match p.rom {
                Some(r) => println!("made for   ROM crc32 {:08x}, {} bytes", r.crc32, r.size),
                None => println!("made for   (no ROM record)"),
            }
            if let Some(hit) = catalog()?.identify_colorpack(&b) {
                println!(
                    "manifest   {} ({}) for rom {}",
                    hit.pack.name, hit.game.game.title, hit.pack.rom
                );
            }
            Ok(())
        }
        _ => Err(USAGE.into()),
    }
}

fn disasm(rom: &str, addr: &str, count: Option<&String>) -> Result<(), String> {
    let b = read(Path::new(rom))?;
    let rom = rc_vb::Rom::new(&b)?;
    let mut pc = u32::from_str_radix(addr.trim_start_matches("0x"), 16)
        .map_err(|e| format!("{addr}: {e}"))?;
    let n: usize = count
        .map_or(Ok(20), |c| c.parse())
        .map_err(|e| format!("count: {e}"))?;
    for _ in 0..n {
        let h0 = rom.read_u16(pc);
        let h1 = rom.read_u16(pc.wrapping_add(2));
        let i = rc_v810::decode(h0, h1);
        let raw = if i.len == 4 {
            format!("{h0:04x} {h1:04x}")
        } else {
            format!("{h0:04x}     ")
        };
        println!("{pc:08x}  {raw}  {}", i.disasm(pc));
        pc = pc.wrapping_add(i.len);
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("identify") if args.len() > 1 => identify(&args[1..]),
        Some("info") if args.len() == 2 => info(&args[1]),
        Some("colorpack") => colorpack(&args[1..]),
        Some("disasm") if (3..=4).contains(&args.len()) => disasm(&args[1], &args[2], args.get(3)),
        _ => {
            println!("{USAGE}");
            return ExitCode::from(if args.is_empty() { 0 } else { 2 });
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("recomp: {e}");
            ExitCode::FAILURE
        }
    }
}
