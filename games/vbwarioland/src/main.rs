// SPDX-License-Identifier: MIT
//! `vbwarioland`: finds the player's cartridge image and colour pack, checks them against the
//! manifest and runs the game.
//!
//! Until the runtime exists (docs/PLAN.md, M1) the window shows the renderer's test scene: layers
//! at several depths, in every view (V switches), tilted by the right mouse button or a gyro.

use rc_manifest::{Catalog, Hit};
use rc_platform::{Options, View};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const MANIFEST: &str = include_str!("../game.toml");

const USAGE: &str = "\
vbwarioland - Virtual Boy Wario Land, recompiled

USAGE:
    vbwarioland [OPTIONS] [ROM]

ROM is your cartridge image (.vb); without it the program looks at $RC_ROM, then in orig/ and
data/ beside the program. The colour pack (recomp colorpack fetch) is looked for beside the ROM,
in orig/, data/ and the user directory, or given with --colorpack or $RC_COLORPACK.

OPTIONS:
    --headless        no window (scripted runs)
    --frames N        stop after N frames
    --scale N         window size as a multiple of 384x224 (default 2)
    --fullscreen      start in full screen (Alt+Enter or F11 switch)
    --integer-scale   whole multiples only
    --view V          layers (default), left, right, anaglyph, side-by-side, cross-eyed (V switches)
    --depth X         layer movement per pixel of parallax at full tilt (default 1.5)
    --colorpack FILE  the colour pack (.vbcp)
    --no-colorpack    the original red
    --check           identify the ROM and the colour pack and stop";

struct Args {
    rom: Option<PathBuf>,
    colorpack: Option<PathBuf>,
    no_colorpack: bool,
    headless: bool,
    frames: u64,
    check: bool,
    options: Options,
}

fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        rom: std::env::var_os("RC_ROM").map(PathBuf::from),
        colorpack: std::env::var_os("RC_COLORPACK").map(PathBuf::from),
        no_colorpack: false,
        headless: std::env::var_os("RC_HEADLESS").is_some(),
        frames: std::env::var("RC_FRAMES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        check: false,
        options: Options::default(),
    };
    let mut it = std::env::args().skip(1);
    let num = |v: Option<String>, what: &str| -> Result<f64, String> {
        v.ok_or(format!("{what} needs a value"))?
            .parse()
            .map_err(|e| format!("{what}: {e}"))
    };
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Err(USAGE.into()),
            "--headless" => a.headless = true,
            "--frames" => a.frames = num(it.next(), "--frames")? as u64,
            "--scale" => a.options.scale = num(it.next(), "--scale")? as u32,
            "--fullscreen" => a.options.fullscreen = true,
            "--integer-scale" => a.options.integer_scale = true,
            "--depth" => a.options.depth = num(it.next(), "--depth")? as f32,
            "--view" => {
                let v = it.next().unwrap_or_default();
                a.options.view = View::from_name(&v).ok_or(format!("--view {v:?}: unknown"))?;
            }
            "--colorpack" => {
                a.colorpack = Some(it.next().ok_or("--colorpack needs a file")?.into())
            }
            "--no-colorpack" => a.no_colorpack = true,
            "--check" => a.check = true,
            s if s.starts_with('-') => return Err(format!("unknown option {s}\n\n{USAGE}")),
            s => a.rom = Some(s.into()),
        }
    }
    Ok(a)
}

/// Folders searched for the player's files: orig/ here, data/ beside the program.
fn search_dirs() -> Vec<PathBuf> {
    let mut d = vec![PathBuf::from("orig")];
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        d.push(dir.join("data"));
    }
    d
}

/// The ROM: the given file, else the first pinned one in the search folders.
fn find_rom(catalog: &Catalog, given: Option<PathBuf>) -> Result<(PathBuf, Vec<u8>), String> {
    if let Some(p) = given {
        let b = std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        return Ok((p, b));
    }
    for dir in search_dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for p in paths {
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vb")) {
                if let Ok(b) = std::fs::read(&p) {
                    if catalog.identify(&b).is_some() {
                        return Ok((p, b));
                    }
                }
            }
        }
    }
    Err("no cartridge image found: put your dump into orig/ or give its path (see --help)".into())
}

/// The colour pack for the ROM: the given file, else the manifest's file name in the usual
/// places. Checked by hash and by the ROM it records.
fn find_colorpack(
    hit: &Hit<'_>,
    rom_path: &Path,
    rom: &[u8],
    given: Option<PathBuf>,
) -> Result<Option<Vec<u8>>, String> {
    let mut candidates: Vec<PathBuf> = given.into_iter().collect();
    for pack in hit.game.colorpacks_for(hit.rom) {
        let mut dirs: Vec<PathBuf> = rom_path
            .parent()
            .map(Path::to_path_buf)
            .into_iter()
            .collect();
        dirs.extend(search_dirs());
        dirs.push(rc_platform::user_dir());
        candidates.extend(dirs.into_iter().map(|d| d.join(&pack.file)));
    }
    for p in candidates {
        let Ok(b) = std::fs::read(&p) else { continue };
        let pack = rc_colorpack::Pack::parse(&b).map_err(|e| format!("{}: {e}", p.display()))?;
        if let Some(r) = pack.rom {
            if r.crc32 != rc_vb::crc32(rom) || r.size as usize != rom.len() {
                return Err(format!("{}: made for another ROM", p.display()));
            }
        }
        let pinned = Catalog::from_texts(&[MANIFEST])?
            .identify_colorpack(&b)
            .is_some();
        eprintln!(
            "colour pack: {} ({} tiles{})",
            p.display(),
            pack.len(),
            if pinned { "" } else { ", not the pinned one" }
        );
        return Ok(Some(b));
    }
    Ok(None)
}

fn run() -> Result<(), String> {
    let args = parse_args()?;
    let catalog = Catalog::from_texts(&[MANIFEST])?;
    let (rom_path, rom) = find_rom(&catalog, args.rom)?;
    let hit = catalog.identify(&rom).ok_or_else(|| {
        format!(
            "{}: not the pinned dump (SHA-256 {}); docs/TARGETS.md lists what is supported",
            rom_path.display(),
            rc_manifest::sha256_hex(&rom)
        )
    })?;
    eprintln!("ROM: {} ({})", rom_path.display(), hit.rom.name);
    let colorpack = if args.no_colorpack {
        None
    } else {
        find_colorpack(&hit, &rom_path, &rom, args.colorpack)?
    };
    if colorpack.is_none() && !args.no_colorpack {
        eprintln!("colour pack: none (`recomp colorpack fetch` downloads it): the original red");
    }
    if args.check {
        return Ok(());
    }

    eprintln!(
        "the runtime is not written yet (docs/PLAN.md, M1): showing the renderer's test scene"
    );
    let mut host = rc_platform::open(&args.options, args.headless)?;
    let mut demo = rc_render::demo::Demo::new();
    let mut frame = 0u64;
    loop {
        let input = host.frame(&demo.scene(frame));
        frame += 1;
        if input.quit || (args.frames != 0 && frame >= args.frames) {
            break;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("vbwarioland: {e}");
            ExitCode::FAILURE
        }
    }
}
