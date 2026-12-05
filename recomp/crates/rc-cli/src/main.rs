// SPDX-License-Identifier: MIT
//! `recomp`: the command line tool (docs/DEVELOPMENT.md).
//!
//! So far: `identify` and `info` for cartridge images, and `colorpack fetch` and `colorpack info`
//! for the colour packs the manifests pin. `discover`, `lift`, `convert` and `template` follow
//! with their milestones (docs/PLAN.md).

use rc_manifest::{Catalog, ColorPackEntry};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

mod licenses;

/// The manifests built in, for a converter run outside a checkout.
const BUILT_IN: &[(&str, &str)] = &[(
    include_str!("../../../../games/vbwarioland/game.toml"),
    include_str!("../../../../games/vbwarioland/seeds.txt"),
)];

const USAGE: &str = "\
recomp - Virtual Boy static recompiler

USAGE:
    recomp identify FILE...            which pinned ROM or colour pack each file is
    recomp info ROM                    header, vectors and the manifest's match
    recomp colorpack fetch [--dest DIR] [GAME]
                                       download the colour pack the manifest pins (curl), checked
                                       by SHA-256 (default destination: orig/)
    recomp colorpack info PACK         what a .vbcp holds
    recomp discover [--trace FILE]... ROM
                                       the code map: what the descent and the run traces find, the
                                       coverage per 64 KiB region (code, run by the traces, fill,
                                       other) and generated/<game>/codemap.json
    recomp lift [--trace FILE]... ROM  the code map as Rust into generated/<game>/ (never commit it);
                                       the next build of the shell includes it
    recomp seeds --trace FILE... ROM   the roots the traces add (games/<game>/seeds.txt): with them
                                       the discovery finds the same code without traces
    recomp native [--trace FILE]... [--target T] [-o FILE] ROM
                                       the code as native machine code (Cranelift) for T
                                       (x86_64-sysv, x86_64-windows, arm64-apple, arm64-linux,
                                       arm64-windows; default this machine): code-T.bin
    recomp template --system S --shell FILE [--appimage-runtime FILE --icon SVG] -o FILE
                                       a shell built for S (CI) as a template, with LICENSES.txt
                                       (run in the repository); with the AppImage runtime and the
                                       icon a Linux template makes AppImages
    recomp licenses [PACKAGE...] [-o FILE]
                                       the licences of what the packages (default: vbwarioland)
                                       are made of, from cargo metadata
    recomp convert ROM (--system S [--templates DIR] | --template FILE)
                   [--colorpack FILE | --no-colorpack] [--no-code] [-o DIR]
                                       a package for S (linux, linux-arm64, windows, windows-arm64,
                                       macos, android, ios) from its template with your dump and
                                       the colour pack (default: found beside the dump, in orig/):
                                       a zip, an AppImage, one .exe, a signed APK or an IPA, with the
                                       game's native code (Cranelift) for S's machines (not iOS
                                       yet; --no-code: the interpreter only)
    recomp disasm ROM ADDR [COUNT]     the code at a CPU address (hex), for looking only: never
                                       commit, paste or upload it (CONTRIBUTING.md)";

fn catalog() -> Result<Catalog, String> {
    match Catalog::load_dir(Path::new("games")) {
        Ok(c) if !c.games.is_empty() => Ok(c),
        _ => Catalog::from_texts_with_seeds(BUILT_IN),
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
            let c = &p.contexts;
            println!(
                "contexts   {} layer, {} palette, {} map cell colours; reference brightness {}",
                c.layers.len(),
                c.palettes.len(),
                c.cells.len(),
                c.reference_brightness
                    .map_or("none".to_string(), |b| b.to_string())
            );
            println!(
                "further    {} bytes after the tiles (per-character contexts: not read yet)",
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

/// What the discovery works from.
struct CodeInput {
    rom: Vec<u8>,
    seeds: Vec<u32>,
    trace: rc_discover::trace::Trace,
    /// The manifest's bytes (for `lift-inputs.txt`).
    toml: Vec<u8>,
    /// The game's id (`generated/<game>/`).
    game: String,
}

impl CodeInput {
    /// The ROM offsets the traces ran.
    fn executed(&self) -> std::collections::BTreeSet<u32> {
        let mask = (self.rom.len() - 1) as u32;
        self.trace
            .executed
            .iter()
            .filter_map(|&a| rc_discover::rom_offset(a, mask))
            .collect()
    }

    /// `generated/<game>/codemap.json` (addresses and counts only, but derived: never commit).
    fn write_codemap(&self, map: &rc_discover::CodeMap) -> Result<PathBuf, String> {
        let dir = Path::new("generated").join(&self.game);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = dir.join("codemap.json");
        let json = rc_discover::coverage::json(map, &self.rom, &self.executed());
        std::fs::write(&path, json).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }
}

/// The pinned dump named in `args`, its manifest's seeds, and the traces given.
fn load_code(args: &[String]) -> Result<CodeInput, String> {
    let mut trace = rc_discover::trace::Trace::default();
    let mut rom = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--trace" {
            let f = it.next().ok_or("--trace needs a file")?;
            trace
                .parse(&std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?)
                .map_err(|e| format!("{f}: {e}"))?;
        } else {
            rom = Some(a.clone());
        }
    }
    let rom = rom.ok_or(USAGE)?;
    let b = read(Path::new(&rom))?;
    let c = catalog()?;
    let hit = c
        .identify(&b)
        .ok_or_else(|| format!("{rom}: not a pinned dump"))?;
    let seeds = hit.game.discover.seed_list()?;
    let toml = std::fs::read(Path::new("games").join(&hit.game.game.id).join("game.toml"))
        .unwrap_or_default();
    Ok(CodeInput {
        rom: b,
        seeds,
        trace,
        toml,
        game: hit.game.game.id.clone(),
    })
}

fn discover(args: &[String]) -> Result<(), String> {
    let c = load_code(args)?;
    let map = rc_discover::discover(&c.rom, &c.seeds, &c.trace);
    print!("{}", map.report());
    let executed = c.executed();
    let regions = rc_discover::coverage::regions(&map, &c.rom, &executed);
    print!(
        "{}",
        rc_discover::coverage::table(&regions, !executed.is_empty())
    );
    println!("code map: {}", c.write_codemap(&map)?.display());
    Ok(())
}

fn lift(args: &[String]) -> Result<(), String> {
    let input = load_code(args)?;
    let map = rc_discover::discover(&input.rom, &input.seeds, &input.trace);
    print!("{}", map.report());
    input.write_codemap(&map)?;
    let CodeInput { toml, game, .. } = input;
    let out = rc_emit_rust::emit(&map, &format!("{game}_shard"));
    let dir = Path::new("generated").join(&game);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (name, text) in &out.files {
        let path = dir.join(name);
        // Unchanged files keep their time, so cargo rebuilds only the shards that changed.
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    let inputs = format!("game.toml sha256 {}\n", rc_manifest::sha256_hex(&toml));
    std::fs::write(dir.join("lift-inputs.txt"), inputs).map_err(|e| e.to_string())?;
    println!(
        "{} functions in {} shards: {}",
        out.functions,
        rc_emit_rust::SHARDS,
        dir.display()
    );
    Ok(())
}

/// The fewest roots with which a discovery without traces finds the code the traces found.
fn seeds(args: &[String]) -> Result<(), String> {
    let c = load_code(args)?;
    let mask = (c.rom.len() - 1) as u32;
    let with = rc_discover::discover(&c.rom, &c.seeds, &c.trace);
    let none = rc_discover::trace::Trace::default();
    // Roots: the traced jump-table targets and interrupt entries, then whatever is still missing.
    let mut roots: std::collections::BTreeSet<u32> = c.trace.entries.iter().copied().collect();
    roots.extend(c.trace.jumps.iter().map(|j| j.1));
    loop {
        let list: Vec<u32> = c
            .seeds
            .iter()
            .copied()
            .chain(roots.iter().copied())
            .collect();
        let map = rc_discover::discover(&c.rom, &list, &none);
        let missing = with
            .insns
            .keys()
            .find(|o| !map.insns.contains_key(o))
            .copied();
        match missing {
            Some(o) => {
                // In the mirror at the top of the address space, where the game runs.
                roots.insert(!mask | (o & mask));
            }
            None => {
                println!(
                    "{} roots from the traces: {} instructions found without traces ({} with them)",
                    roots.len(),
                    map.insns.len(),
                    with.insns.len()
                );
                break;
            }
        }
    }
    let cat = catalog()?;
    let game = cat
        .identify(&c.rom)
        .ok_or("not a pinned dump")?
        .game
        .game
        .id
        .clone();
    // The seeds already there stay (their traces may be gone); one address per ROM offset.
    let mut by_offset = std::collections::BTreeMap::new();
    for &r in c.seeds.iter().chain(&roots) {
        by_offset.entry(r & mask).or_insert(r);
    }
    let added = by_offset.len() - c.seeds.len();
    println!("{added} seeds added to {}", c.seeds.len());
    let mut text = String::from(
        "# Block starts the run traces saw that the descent cannot reach alone (recomp seeds).\n",
    );
    for r in by_offset.values() {
        text.push_str(&format!("{r:08x}\n"));
    }
    let path = Path::new("games").join(&game).join("seeds.txt");
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{}", path.display());
    Ok(())
}

/// `recomp native`: the code as native code for a target (this machine's by default).
fn native(args: &[String]) -> Result<(), String> {
    let (mut target, mut out, mut rest) = (None, None, Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--target" => target = Some(it.next().ok_or("--target needs a name")?.clone()),
            "-o" | "--out" => out = Some(PathBuf::from(it.next().ok_or("-o needs a file")?)),
            _ => rest.push(a.clone()),
        }
    }
    let target = match target {
        Some(t) => rc_emit_native::Target::from_name(&t).ok_or(format!("unknown target {t:?}"))?,
        None => rc_emit_native::Target::host().ok_or("this machine is no target")?,
    };
    let c = load_code(&rest)?;
    let map = rc_discover::discover(&c.rom, &c.seeds, &c.trace);
    let blob = rc_emit_native::compile(&c.rom, &map, target)?;
    let out = out.unwrap_or_else(|| PathBuf::from(format!("code-{}.bin", target.name())));
    std::fs::write(&out, &blob).map_err(|e| format!("{}: {e}", out.display()))?;
    println!(
        "{} ({} bytes, {})",
        out.display(),
        blob.len(),
        target.name()
    );
    Ok(())
}

/// `recomp licenses`: the licences of what the given packages are made of.
fn licenses_cmd(args: &[String]) -> Result<(), String> {
    let (mut packages, mut out) = (Vec::new(), None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--out" => out = Some(it.next().cloned().ok_or("-o needs a file")?),
            s if s.starts_with('-') => return Err(format!("licenses: {s}?\n{USAGE}")),
            p => packages.push(p.to_string()),
        }
    }
    if packages.is_empty() {
        packages.push("vbwarioland".into());
    }
    let roots: Vec<&str> = packages.iter().map(String::as_str).collect();
    let text = licenses::text(&roots)?;
    match out {
        Some(o) => {
            std::fs::write(&o, &text).map_err(|e| format!("{o}: {e}"))?;
            println!(
                "{o}: the licences of {}, {} KiB",
                roots.join(", "),
                text.len() / 1024
            );
        }
        None => print!("{text}"),
    }
    Ok(())
}

/// `recomp template`: a shell built for a system as a template zip (CI's release workflow).
fn template_cmd(args: &[String]) -> Result<(), String> {
    let (mut system, mut shell, mut runtime, mut icon, mut out) = (None, None, None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--system" => system = Some(val()?),
            "--shell" => shell = Some(PathBuf::from(val()?)),
            "--appimage-runtime" => runtime = Some(PathBuf::from(val()?)),
            "--icon" => icon = Some(PathBuf::from(val()?)),
            "-o" | "--out" => out = Some(PathBuf::from(val()?)),
            _ => return Err(format!("template: {a}?\n{USAGE}")),
        }
    }
    let system = system.ok_or("template needs --system")?;
    let shell_path = shell.ok_or("template needs --shell")?;
    let out = out.ok_or("template needs -o FILE")?;
    let shell = read(&shell_path)?;
    let name = shell_path
        .file_name()
        .map_or("vbwarioland".into(), |n| n.to_string_lossy().into_owned());
    let runtime = runtime.map(|p| read(&p)).transpose()?;
    let icon = icon.map(|p| read(&p)).transpose()?;
    let parts = match (&runtime, &icon) {
        (Some(r), Some(i)) => Some(rc_convert::AppImageParts {
            runtime: r,
            icon_svg: i,
        }),
        (None, None) => None,
        _ => return Err("an AppImage template needs --appimage-runtime and --icon".into()),
    };
    let icons: Vec<(String, Vec<u8>)> = match system.as_str() {
        "macos" => vec![("vbwarioland.icns".into(), rc_platform::icon::icns())],
        "ios" => rc_convert::IOS_ICON_SIZES
            .iter()
            .map(|&(n, size)| (n.to_string(), rc_platform::icon::png(size)))
            .collect(),
        _ => Vec::new(),
    };
    // The licences of what the shell is made of go with it (run in the repository); the Switch's
    // program also holds its system libraries.
    let mut licenses = licenses::text(&["vbwarioland"])?;
    if system == "switch" {
        licenses.push_str(&licenses::switch());
    }
    let zip =
        rc_convert::make_template(&system, &name, &shell, parts, &icons, licenses.as_bytes())?;
    std::fs::write(&out, zip).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("{}", out.display());
    Ok(())
}

/// `recomp convert`: the player's dump (and colour pack) into a template: the package.
fn convert(args: &[String]) -> Result<(), String> {
    let (mut rom_path, mut system, mut tpl_file, mut templates, mut pack, mut out) =
        (None, None, None, None, None, PathBuf::from("."));
    let (mut no_pack, mut no_code) = (false, false);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{a} needs a value"));
        match a.as_str() {
            "--no-code" => no_code = true,
            "--system" => system = Some(val()?),
            "--template" => tpl_file = Some(PathBuf::from(val()?)),
            "--templates" => templates = Some(PathBuf::from(val()?)),
            "--colorpack" => pack = Some(PathBuf::from(val()?)),
            "--no-colorpack" => no_pack = true,
            "-o" | "--out" => out = PathBuf::from(val()?),
            _ => rom_path = Some(PathBuf::from(a)),
        }
    }
    let rom_path = rom_path.ok_or(USAGE)?;
    let rom = read(&rom_path)?;
    let cat = catalog()?;
    let hit = cat
        .identify(&rom)
        .ok_or_else(|| format!("{}: not a pinned dump", rom_path.display()))?;
    // The template: given, or templates/template-<system>.zip beside the converter or here.
    let tpl_path = match (tpl_file, system) {
        (Some(p), _) => p,
        (None, Some(sys)) => {
            let name = format!("template-{sys}.zip");
            let mut dirs: Vec<PathBuf> = templates.into_iter().collect();
            if let Some(d) = std::env::current_exe()
                .ok()
                .and_then(|e| e.parent().map(Path::to_path_buf))
            {
                dirs.push(d.join("templates"));
            }
            dirs.push(PathBuf::from("templates"));
            dirs.iter()
                .map(|d| d.join(&name))
                .find(|p| p.exists())
                .ok_or_else(|| format!("no {name} (give --template FILE or --templates DIR)"))?
        }
        (None, None) => return Err("convert needs --system or --template".into()),
    };
    let tpl_bytes = read(&tpl_path)?;
    let tpl = rc_convert::template(&tpl_bytes)?;
    let entry = hit.game.colorpacks_for(hit.rom).next();
    let mut pack_bytes = None;
    if !no_pack {
        let candidates: Vec<PathBuf> = match (&pack, entry) {
            (Some(p), _) => vec![p.clone()],
            (None, Some(e)) => vec![
                rom_path.with_file_name(&e.file),
                Path::new("orig").join(&e.file),
            ],
            (None, None) => vec![],
        };
        pack_bytes = candidates.iter().find_map(|p| std::fs::read(p).ok());
        if pack_bytes.is_none() {
            println!("no colour pack (recomp colorpack fetch): the package plays in red");
        }
    }
    let pack_name = entry.map_or("colorpack.vbcp".to_string(), |e| e.file.clone());
    // The game's native code for each machine the system runs on (found by the seeds, no traces).
    let mut blobs: Vec<(&str, Vec<u8>)> = Vec::new();
    if !no_code {
        let seeds = hit.game.discover.seed_list()?;
        let map = rc_discover::discover(&rom, &seeds, &rc_discover::trace::Trace::default());
        for &t in rc_emit_native::Target::for_system(&tpl.system) {
            blobs.push((t.name(), rc_emit_native::compile(&rom, &map, t)?));
        }
    }
    let code: Vec<(&str, &[u8])> = blobs.iter().map(|(n, b)| (*n, &b[..])).collect();
    let pkg = rc_convert::package(
        &tpl,
        &rom,
        pack_bytes.as_deref().map(|b| (pack_name.as_str(), b)),
        &code,
    )?;
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let path = out.join(rc_convert::package_name(&tpl));
    std::fs::write(&path, pkg).map_err(|e| format!("{}: {e}", path.display()))?;
    #[cfg(unix)]
    if tpl.appimage {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
    }
    println!("{}", path.display());
    Ok(())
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
        Some("discover") => discover(&args[1..]),
        Some("lift") => lift(&args[1..]),
        Some("seeds") => seeds(&args[1..]),
        Some("convert") => convert(&args[1..]),
        Some("template") => template_cmd(&args[1..]),
        Some("licenses") => licenses_cmd(&args[1..]),
        Some("native") => native(&args[1..]),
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
