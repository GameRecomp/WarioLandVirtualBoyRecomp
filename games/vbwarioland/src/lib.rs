// SPDX-License-Identifier: MIT
//! The Virtual Boy Wario Land shell: finds the player's cartridge image and colour pack, checks
//! them against the manifest and runs the game. A library, so Android can load it as `libmain.so`
//! (SDL's `SDLActivity` calls `SDL_main`) and the Switch link it as a static library (libnx's
//! start calls `main`); `main.rs` is the program elsewhere.
//!
//! The game runs on the interpreter (docs/PLAN.md, M1) until the lifted code exists; each display
//! frame its layers go to the window (V switches the view; the right mouse button or a gyro
//! tilts). `--demo` shows the renderer's test scene instead.

pub mod quirks;
pub mod rumble;
pub mod wide;

use rc_manifest::{Catalog, Hit};
use rc_platform::{Options, View};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const MANIFEST: &str = include_str!("../game.toml");

// The shards define the lifted functions the table names; linking them in is all they need.
use vbwarioland_shard_00 as _;
use vbwarioland_shard_01 as _;
use vbwarioland_shard_02 as _;
use vbwarioland_shard_03 as _;
use vbwarioland_shard_04 as _;
use vbwarioland_shard_05 as _;
use vbwarioland_shard_06 as _;
use vbwarioland_shard_07 as _;

/// The lifted code's table, when `recomp lift` made it (generated/, never committed).
#[cfg(rc_lifted)]
mod lifted {
    #![allow(clippy::all)]
    include!(concat!(env!("RC_GENERATED"), "/table.rs"));
}

/// iOS runs only code the program was signed with: the converter writes the game's code into this
/// section of the program (`rc_convert::macho`), and a sideloading tool signs it. Zeros in the
/// shell: 24 MiB, page aligned (the game's ARM64 code is well below that).
#[cfg(target_os = "ios")]
#[repr(C, align(16384))]
struct CodeSection([u8; 24 << 20]);

#[cfg(target_os = "ios")]
#[used]
#[allow(unsafe_code)] // a section of its own, which the converter fills
#[unsafe(link_section = "__TEXT,__rcode,regular,pure_instructions")]
static CODE_SECTION: CodeSection = CodeSection([0; 24 << 20]);

/// The Switch gives homebrew no memory it may make executable (no JIT): the converter writes the
/// game's code into this section of the program's text segment (`rc_convert::nro`), which the
/// homebrew loader maps executable with the rest of it. 16 MiB, page aligned; the first bytes
/// mark it for the converter (`RCSPACE\0` and the size, `rc_convert::nro::SPACE_MAGIC`), zeros
/// else. As WarioLand3Recomp's.
#[cfg(target_os = "horizon")]
const SWITCH_CODE: usize = 16 << 20;

#[cfg(target_os = "horizon")]
#[repr(C, align(4096))]
struct SwitchCode {
    mark: [u8; 16],
    rest: [u8; SWITCH_CODE - 16],
}

#[cfg(target_os = "horizon")]
#[used]
#[allow(unsafe_code)] // a section of its own, which the converter fills
#[unsafe(link_section = ".text.rcode")]
static CODE_SECTION: SwitchCode = SwitchCode {
    mark: switch_mark(),
    rest: [0; SWITCH_CODE - 16],
};

#[cfg(target_os = "horizon")]
const fn switch_mark() -> [u8; 16] {
    let mut m = [0u8; 16];
    let magic = *b"RCSPACE\0";
    let size = (SWITCH_CODE as u32).to_le_bytes();
    let mut i = 0;
    while i < 8 {
        m[i] = magic[i];
        i += 1;
    }
    while i < 12 {
        m[i] = size[i - 8];
        i += 1;
    }
    m
}

/// The native code a package carries (`data/code-<target>.bin`, or `RC_NATIVE=file`), else the
/// lifted Rust built in, unless `RC_MODE=interp` asks for the interpreter (`RC_MODE=rust`: no
/// native code).
fn use_lifted(machine: &mut rc_runtime::Machine) {
    let mode = std::env::var("RC_MODE").unwrap_or_default();
    if mode == "interp" {
        return;
    }
    #[cfg(target_os = "ios")]
    if mode != "rust" {
        // Read through a volatile pointer: the compiler sees zeros in the static, the program file
        // holds what the converter wrote.
        let section: &'static [u8] = {
            let p = std::ptr::addr_of!(CODE_SECTION.0);
            #[allow(unsafe_code)]
            // SAFETY: the static lives for the program; it is only read.
            unsafe {
                &*std::ptr::read_volatile(&p)
            }
        };
        match machine.set_native_in_place(section) {
            Ok(n) => {
                eprintln!("native code in the program ({n} blocks)");
                return;
            }
            Err(e) => eprintln!("native code in the program: {e}"),
        }
    }
    #[cfg(target_os = "horizon")]
    if mode != "rust" {
        // As on iOS: the program file holds the converter's code where the compiler sees zeros.
        let section: &'static [u8] = {
            let p = std::ptr::addr_of!(CODE_SECTION).cast::<u8>();
            #[allow(unsafe_code)]
            // SAFETY: the static lives for the program and is SWITCH_CODE bytes; only read.
            unsafe {
                std::slice::from_raw_parts(std::ptr::read_volatile(&p), SWITCH_CODE)
            }
        };
        match machine.set_native_in_place(section) {
            Ok(n) => {
                eprintln!("native code in the program ({n} blocks)");
                return;
            }
            Err(e) => eprintln!("native code in the program: {e}"),
        }
    }
    #[cfg(not(target_family = "wasm"))]
    if mode != "rust" {
        let blob = std::env::var_os("RC_NATIVE")
            .map(PathBuf::from)
            .or_else(|| {
                let name = format!("code-{}.bin", rc_runtime::native::target_name()?);
                search_dirs()
                    .into_iter()
                    .map(|d| d.join(&name))
                    .find(|p| rc_platform::read_file(p).is_ok())
            });
        if let Some(p) = blob {
            match rc_platform::read_file(&p)
                .map_err(|e| e.to_string())
                .and_then(|b| machine.set_native(&b))
            {
                Ok(n) => {
                    eprintln!("native code: {} ({n} blocks)", p.display());
                    return;
                }
                Err(e) => eprintln!("native code: {}: {e} (not used)", p.display()),
            }
        }
    }
    #[cfg(rc_lifted)]
    {
        machine.set_lifted(lifted::ENTRIES);
        eprintln!("lifted code: {} blocks", lifted::ENTRIES.len());
    }
    let _ = machine;
}

/// `RC_POKE=N:ADDR=VALUE[/W],...`: writes VALUE (W bytes: 1, 2 or 4, default 1) at the CPU address
/// ADDR before frame N (hexadecimal address and value, for research).
fn pokes_from_env() -> Result<Vec<(u64, u32, u32, u8)>, String> {
    let Ok(v) = std::env::var("RC_POKE") else {
        return Ok(Vec::new());
    };
    let hex = |t: &str| u32::from_str_radix(t.trim_start_matches("0x"), 16);
    v.split(',')
        .filter(|i| !i.is_empty())
        .map(|item| {
            let bad = || format!("RC_POKE: {item:?} is not N:ADDR=VALUE[/W]");
            let (n, rest) = item.split_once(':').ok_or_else(bad)?;
            let (addr, rest) = rest.split_once('=').ok_or_else(bad)?;
            let (value, width) = rest.split_once('/').unwrap_or((rest, "1"));
            Ok((
                n.parse().map_err(|_| bad())?,
                hex(addr).map_err(|_| bad())?,
                hex(value).map_err(|_| bad())?,
                width
                    .parse()
                    .ok()
                    .filter(|w| [1, 2, 4].contains(w))
                    .ok_or_else(bad)?,
            ))
        })
        .collect()
}

/// How the frames of an `RC_CHECK_LAYERS` run were shown.
#[derive(Default)]
struct LayerStats {
    layers: u64,
    fallback: u64,
    blank: u64,
}

/// Each eye composed from the layers must equal the VIP's frame buffer on display, pixel for
/// pixel (in the original red: the run has no colour pack).
fn check_layers_against_frame_buffers(
    vip: &rc_hw::vip::Vip,
    scene: &rc_hw::scene::Scene,
    frame: u64,
    stats: &mut LayerStats,
) -> Result<(), String> {
    use rc_hw::scene::{compose, Eye, EYE_W};
    if !vip.showing() {
        // The display is off: nothing is shown, whatever the frame buffers hold.
        stats.blank += 1;
        return Ok(());
    }
    if scene.quads.len() == 2 && scene.quads.iter().all(|q| q.w as usize == EYE_W) {
        stats.fallback += 1;
    } else {
        stats.layers += 1;
    }
    for (eye, right) in [(Eye::Left, false), (Eye::Right, true)] {
        let got = compose(scene, eye);
        let want = vip.frame_buffer(right);
        if let Some(i) = (0..got.len()).find(|&i| got[i] != vip.red(want[i])) {
            let differ = (0..got.len())
                .filter(|&i| got[i] != vip.red(want[i]))
                .count();
            return Err(format!(
                "frame {frame}, {eye:?} eye: {differ} pixels differ from the frame buffer, the \
                 first at x {} y {} ({:08x}, the frame buffer {:08x}); {} quads",
                i % EYE_W,
                i / EYE_W,
                got[i],
                vip.red(want[i]),
                scene.quads.len()
            ));
        }
    }
    Ok(())
}

const USAGE: &str = "\
vbwarioland - Virtual Boy Wario Land, recompiled

USAGE:
    vbwarioland [OPTIONS] [ROM]

ROM is your cartridge image (.vb); without it the program looks at $RC_ROM, then in orig/ and
data/ beside the program (a Windows package carries it inside the program). The colour pack (recomp colorpack fetch) is looked for beside the ROM,
in orig/, data/ and the user directory, or given with --colorpack or $RC_COLORPACK.
Settings: WarioLandVirtualBoyRecomp.cfg in the user directory, written with the defaults and
explanations on the first start; the options below win over it.

OPTIONS:
    --headless        no window (scripted runs)
    --frames N        stop after N frames
    --scale N         window size as a multiple of 384x224 (default 2)
    --fullscreen      start in full screen (Alt+Enter or F11 switch)
    --integer-scale   whole multiples only
    --smooth          the pixels enlarged smoothly (OmniScale), not as squares
    --interpolate     motion drawn between the game's frames (setting `interpolate`; the window
                      draws it, screenshots keep the frames)
    --font            the status bar's and the save points' digits from the outline font
                      (setting `font`; the window draws them, screenshots keep the game's)
    --instruments     the music played by a SoundFont's instruments (setting `music`)
    --blend-flicker   pictures shown every other frame half transparent (setting `flicker`)
    --rumble          rumble when Wario is hurt or something breaks (setting `rumble`)
    --rewind          go back while R, the left trigger or the touch button is held (setting
                      `rewind`)
    --aspect A        the view's shape: original (384 x 224, the default), 16:9, 21:9 (the level
                      goes on beside the picture), window (the window's shape); setting `aspect`
    --view V          the render mode: 2d (default: one eye, as the hardware draws it),
                      anaglyph (red/cyan glasses), cardboard (both eyes side by side for a
                      Cardboard viewer), 3d (the layers move apart as the phone tilts: gyro
                      parallax) (V switches)
    --depth X         layer movement per pixel of parallax at full tilt (default 1.5)
    --tilt T          what tilts the layers: auto (default), gyro, mouse, off
    --no-vsync        one picture per game frame, not in step with the display
    --palette P       the colours: color (the colour pack's, the default; red without one),
                      red (the original), gray (black and white); setting `palette`
    --color           as --palette color
    --colorpack FILE  the colour pack (.vbcp), in colour
    --no-colorpack    the original red
    --check           identify the ROM and the colour pack and stop
    --demo            the renderer's test scene instead of the game
    --licenses        the licences of what the program is made of (a package's LICENSES.txt;
                      inside the program on Windows)

Scripted runs (headless): RC_INPUT=N:keys:frames,... holds keys from frame N (u d l r: left pad,
U D L R: right pad, a b, q w: L and R, s: start, e: select); RC_SCREENSHOT=file.png@N,... saves
the left eye at frame N; RC_REWIND=N:frames,... holds rewind from frame N (rewind on).";

struct Args {
    rom: Option<PathBuf>,
    colorpack: Option<PathBuf>,
    no_colorpack: bool,
    headless: bool,
    frames: u64,
    check: bool,
    demo: bool,
    options: Options,
}

fn parse_args() -> Result<Args, String> {
    // The settings file first; the command line over it. Headless runs use the original unless
    // RC_USER_DIR says where their settings (and saves) are.
    let headless =
        std::env::args().any(|a| a == "--headless") || std::env::var_os("RC_HEADLESS").is_some();
    let settings = if headless && std::env::var_os("RC_USER_DIR").is_none() {
        rc_platform::settings::Settings::original()
    } else {
        rc_platform::settings::Settings::load(&rc_platform::user_dir())
    };
    let mut options = Options::default();
    settings.apply(&mut options);
    if settings.threads != 0 {
        rc_hw::parallel::set_threads(settings.threads as usize);
    }
    options.teleports = vbwlsave::ROOMS
        .iter()
        .map(|&(room, name, _)| (room, name.to_string()))
        .collect();
    let mut a = Args {
        rom: std::env::var_os("RC_ROM").map(PathBuf::from),
        colorpack: std::env::var_os("RC_COLORPACK").map(PathBuf::from),
        no_colorpack: !settings.palette.wants_pack(),
        headless: std::env::var_os("RC_HEADLESS").is_some(),
        frames: std::env::var("RC_FRAMES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        check: false,
        demo: false,
        options,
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
            "--licenses" => {
                let beside = std::env::current_exe()
                    .ok()
                    .and_then(|e| Some(e.parent()?.join("LICENSES.txt")));
                match beside.and_then(|p| rc_platform::read_file(&p).ok()) {
                    Some(text) => println!("{}", String::from_utf8_lossy(&text)),
                    None => println!("no LICENSES.txt with this program (see `recomp licenses`)"),
                }
                std::process::exit(0);
            }
            "--headless" => a.headless = true,
            "--frames" => a.frames = num(it.next(), "--frames")? as u64,
            "--scale" => a.options.scale = num(it.next(), "--scale")? as u32,
            "--fullscreen" => a.options.fullscreen = true,
            "--integer-scale" => a.options.integer_scale = true,
            "--smooth" => a.options.smooth = true,
            "--font" => a.options.font = true,
            "--interpolate" => a.options.interpolate = true,
            "--instruments" => a.options.instruments = true,
            "--blend-flicker" => a.options.blend_flicker = true,
            "--rumble" => a.options.rumble = true,
            "--rewind" => a.options.rewind = true,
            "--depth" => a.options.depth = num(it.next(), "--depth")? as f32,
            "--no-vsync" => a.options.vsync = false,
            "--tilt" => {
                let v = it.next().unwrap_or_default();
                a.options.tilt = rc_platform::TiltSource::from_name(&v)
                    .ok_or(format!("--tilt {v:?}: auto, gyro, mouse or off"))?;
            }
            "--aspect" => {
                let v = it.next().unwrap_or_default();
                a.options.aspect = rc_platform::Aspect::from_name(&v)
                    .ok_or(format!("--aspect {v:?}: original, 16:9, 21:9 or window"))?;
            }
            "--view" => {
                let v = it.next().unwrap_or_default();
                a.options.view = View::from_name(&v).ok_or(format!("--view {v:?}: unknown"))?;
            }
            "--colorpack" => {
                a.colorpack = Some(it.next().ok_or("--colorpack needs a file")?.into());
                a.no_colorpack = false;
                a.options.palette = rc_platform::Palette::Color;
            }
            "--color" => {
                a.no_colorpack = false;
                a.options.palette = rc_platform::Palette::Color;
            }
            "--palette" => {
                let v = it.next().ok_or("--palette needs color, red or gray")?;
                let p = rc_platform::Palette::from_name(&v)
                    .ok_or(format!("--palette {v:?}: color, red or gray"))?;
                a.options.palette = p;
                a.no_colorpack = !p.wants_pack();
            }
            "--no-colorpack" => {
                a.no_colorpack = true;
                a.options.palette = rc_platform::Palette::Red;
            }
            "--check" => a.check = true,
            "--demo" => a.demo = true,
            s if s.starts_with('-') => return Err(format!("unknown option {s}\n\n{USAGE}")),
            s => a.rom = Some(s.into()),
        }
    }
    Ok(a)
}

/// Folders searched for the player's files: orig/ here, data/ beside the program.
fn search_dirs() -> Vec<PathBuf> {
    // Android: the converter put the files into the APK's assets, where relative paths go; the
    // Switch: into the program's RomFS (rc_platform::horizon::start mounts it).
    if cfg!(target_os = "android") {
        return vec![PathBuf::from("data")];
    }
    if cfg!(target_os = "horizon") {
        return vec![PathBuf::from("romfs:/")];
    }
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
        let b = rc_platform::read_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        return Ok((p, b));
    }
    // The name the converter gives the dump (the only way to find it in Android's assets, which
    // cannot be listed).
    for dir in search_dirs() {
        let p = dir.join("VBWarioLand.vb");
        if let Ok(b) = rc_platform::read_file(&p) {
            if catalog.identify(&b).is_some() {
                return Ok((p, b));
            }
        }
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
        let Ok(b) = rc_platform::read_file(&p) else {
            continue;
        };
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
    // RC_CHECK_LAYERS compares the layers with the frame buffers' red: no colours then.
    let check_layers = std::env::var_os("RC_CHECK_LAYERS").is_some();
    let colorpack = if args.no_colorpack || check_layers {
        None
    } else {
        find_colorpack(&hit, &rom_path, &rom, args.colorpack)?
    };
    if colorpack.is_none() && !args.no_colorpack && !check_layers {
        eprintln!("colour pack: none (`recomp colorpack fetch` downloads it): the original red");
    }
    if args.check {
        return Ok(());
    }

    let mut host = rc_platform::open(&args.options, args.headless)?;
    if args.demo {
        let mut demo = rc_render::demo::Demo::new();
        let mut frame = 0u64;
        while !host.frame(&demo.scene(frame)).quit && (args.frames == 0 || frame + 1 < args.frames)
        {
            frame += 1;
        }
        return Ok(());
    }

    let mut machine = rc_runtime::Machine::new(rom);
    use_lifted(&mut machine);
    machine.skip_idle = std::env::var_os("RC_NO_IDLE_SKIP").is_none();
    machine.vip.blend_flicker = args.options.blend_flicker;
    machine.vip.stray_stores = quirks::STRAY_STORES.to_vec();
    // RC_EYES=left|right: draw that eye's layers only, as the window does for a view of one eye
    // (measuring; headless runs draw both, the frame hashes' reference).
    match std::env::var("RC_EYES").as_deref() {
        Ok("left") => machine.vip.eyes_shown = rc_hw::scene::eyes::LEFT,
        Ok("right") => machine.vip.eyes_shown = rc_hw::scene::eyes::RIGHT,
        _ => {}
    }
    if let Some(bytes) = &colorpack {
        let pack = rc_colorpack::Pack::parse(bytes)?;
        machine.vip.colors = rc_hw::colors::Colors::from_pack(&pack);
    }
    let saving = !args.headless || std::env::var_os("RC_USER_DIR").is_some();
    // Headless runs neither read nor write the player's save unless RC_USER_DIR says where.
    let mut save = if saving {
        let (file, loaded) = SaveFile::open(&rc_platform::user_dir(), &hit.game.game.stem)?;
        if let Some(b) = loaded {
            let n = b.len().min(machine.sram.len());
            machine.sram[..n].copy_from_slice(&b[..n]);
        }
        Some(file)
    } else {
        None
    };
    // Music by instruments: the VSU reads the notes, the synthesizer plays them.
    let mut instruments = if args.options.instruments {
        match rc_platform::music::Instruments::load(&rc_platform::user_dir()) {
            Ok(i) => {
                machine.vsu.music = Some(Default::default());
                Some(i)
            }
            Err(e) => {
                eprintln!("music: {e} (the chip plays)");
                None
            }
        }
    } else {
        None
    };
    let music_log = std::env::var_os("RC_MUSIC_LOG").is_some();
    // RC_WRAM=file@N: WRAM (64 KiB from 0x0500_0000) at frame N, for research.
    let wram_dump: Option<(String, u64)> = std::env::var("RC_WRAM").ok().and_then(|v| {
        let (path, n) = v.rsplit_once('@')?;
        Some((path.to_string(), n.parse().ok()?))
    });
    let script = Script::from_env()?;
    let mut offscreen = None;
    let trace = |t: &str| std::env::var("RC_TRACE").is_ok_and(|v| v.split(',').any(|x| x == t));
    let trace_state = trace("state");
    if trace("pc") {
        machine.pc_counts = Some(Default::default());
    }
    if trace("code") {
        // The trace sees what the interpreter runs: run it alone.
        machine.lifted = None;
        machine.trace = Some(Default::default());
    }
    // RC_WATCH=ADDR[-END] (hexadecimal CPU addresses in WRAM): every load and store there.
    if let Ok(v) = std::env::var("RC_WATCH") {
        let hex = |t: &str| usize::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok();
        let (a, b) = v.split_once('-').unwrap_or((&v, &v));
        let (a, b) = (
            hex(a).ok_or("RC_WATCH: ADDR[-END] in hex")? & 0xffff,
            hex(b).ok_or("RC_WATCH: ADDR[-END] in hex")? & 0xffff,
        );
        machine.wram_watch = Some((a..b + 1, Vec::new()));
    }
    if trace("sram") {
        machine.sram_log = Some(Vec::new());
    }
    if trace("misses") {
        if let Some(l) = &mut machine.lifted {
            l.misses = Some(Default::default());
        }
    }
    let hashes = std::env::var("RC_FRAMEHASH").ok();
    let mut hash_log = String::new();
    let record = std::env::var("RC_RECORD").ok();
    let mut record_log = String::new();
    let mut scene = rc_hw::scene::Scene::default();
    // A wider view (wide.rs): the level beside the screen. The window says the shape it wants
    // (its setting, its size); headless, `--aspect`.
    let mut surroundings = wide::Surroundings::new(&machine);
    let mut objects = wide::Objects::new(&mut machine);
    let mut aspect = args.options.aspect.ratio(None);
    // The simple text from the outline font: its setting, changed in the menu.
    let glyphs = std::sync::Arc::new(glyph_table());
    let mut font = args.options.font;
    let mut interpolate = args.options.interpolate;
    let mut audio = Vec::new();
    let wav_path = std::env::var("RC_WAV").ok();
    let mut wav = wav_path.as_ref().map(|_| Vec::<i16>::new());
    let started = std::time::Instant::now();
    // RC_PROFILE: where a frame's time goes (the game and its drawing, the layers' colours, the
    // host).
    let mut profile = [std::time::Duration::ZERO; 3];
    let mut profile_since = [std::time::Duration::ZERO; 4];
    let mut frame = 0u64;
    let mut held = 0u16;
    let mut written_at = None;
    let mut layer_stats = LayerStats::default();
    let pokes = pokes_from_env()?;
    // RC_TELEPORT=ROOM@N: the developer menu's TELEPORT TO at frame N, headless.
    let teleport_at: Option<(u32, u64)> = std::env::var("RC_TELEPORT").ok().and_then(|v| {
        let (room, n) = v.split_once('@')?;
        Some((room.parse().ok()?, n.parse().ok()?))
    });
    // Rumble: the sound effects the game asks for (rumble.rs); the host rumbles when its setting
    // is on (RC_RUMBLE_LOG logs them headless).
    machine.irq_peek = Some(rumble::peek());
    let mut rumbler = rumble::Rumbler::default();
    // Rewind: the states of the frames before (rc_runtime::rewind); `rewinding` holds the
    // cartridge RAM as going back began.
    let mut history = (args.options.rewind || !script.rewinds.is_empty())
        .then(rc_runtime::rewind::History::default);
    let mut rewind_held = false;
    let mut rewinding: Option<Vec<u8>> = None;
    loop {
        if let Some((room, _)) = teleport_at.filter(|t| t.1 == frame) {
            dev_edit(&mut machine, rc_platform::DevEdit::Teleport(room));
            // Another console: nothing to go back to.
            history = history.map(|_| Default::default());
        }
        for &(_, addr, value, width) in pokes.iter().filter(|p| p.0 == frame) {
            match width {
                1 => machine.write8(addr, value as u8),
                2 => machine.write16(addr, value as u16),
                _ => machine.write32(addr, value),
            }
        }
        let keys = held | script.keys(frame);
        machine.set_keys(keys);
        if record.is_some() {
            record_log.push_str(&format!("{keys:04x}\n"));
        }
        let t0 = std::time::Instant::now();
        match &mut history {
            // Going back: the frame before the one shown runs again (silent, no rumble, no saving).
            Some(h) if rewind_held || script.rewind(frame) => {
                if rewinding.is_none() {
                    rewinding = Some(machine.sram.clone());
                    if let Some(i) = &mut instruments {
                        let off: Vec<_> = (0..rc_hw::music::CHANNELS as u8)
                            .map(|ch| (0, rc_hw::music::Event::Off { ch }))
                            .collect();
                        i.notes(&off);
                    }
                }
                h.back(&mut machine);
            }
            _ => {
                // Back before a save: the game's progress is what it was then, saved again.
                if rewinding
                    .take()
                    .is_some_and(|before| before != machine.sram)
                {
                    machine.sram_dirty = true;
                }
                if let Some(h) = &mut history {
                    h.push(&machine);
                }
                let width = aspect.and_then(rc_hw::scene::ViewRect::width_for);
                objects.set(&mut machine, width);
                machine.vip.wide = surroundings.wide(&machine, width);
                machine.vip.text = font.then(|| glyphs.clone());
                machine.vip.motion = interpolate;
                machine.run_frame();
            }
        }
        let t1 = std::time::Instant::now();
        if machine.fatal {
            return Err(format!(
                "the CPU stopped (fatal exception) at frame {frame}"
            ));
        }
        machine.scene(&mut scene);
        let t2 = std::time::Instant::now();
        profile[0] += t1 - t0;
        profile[1] += t2 - t1;
        if check_layers {
            check_layers_against_frame_buffers(&machine.vip, &scene, frame, &mut layer_stats)?;
        }
        if hashes.is_some() {
            hash_log.push_str(&format!("{:016x}\n", machine.frame_hash()));
        }
        if trace_state && frame.is_multiple_of(50) {
            let c = &machine.cpu;
            eprintln!(
                "frame {frame}: pc={:08x} psw={:08x} halted={} {}",
                c.pc,
                c.psw,
                machine.halted,
                machine.vip.status()
            );
        }
        if let Some((path, _)) = wram_dump.as_ref().filter(|(_, n)| *n == frame) {
            std::fs::write(path, &machine.wram).map_err(|e| format!("{path}: {e}"))?;
        }
        if let Some(path) = script.render_shot(frame) {
            render_shot(&mut offscreen, &scene, &args.options, path)?;
        }
        if let Some(path) = script.shot(frame) {
            let px = rc_hw::scene::compose_view(&scene, rc_hw::scene::Eye::Left);
            let w = usize::from(scene.view.w);
            let png = rc_platform::png::encode_rgba(w, rc_hw::scene::EYE_H, &px);
            std::fs::write(path, png).map_err(|e| format!("{path}: {e}"))?;
        }
        audio.clear();
        machine.take_audio(&mut audio);
        let seen = machine
            .irq_peek
            .as_mut()
            .map(|p| std::mem::take(&mut p.seen))
            .unwrap_or_default();
        if rewinding.is_some() {
            audio.clear();
            machine.vsu.take_music();
        } else if let Some(r) = rumbler.frame(&seen) {
            host.rumble(r);
        }
        if let Some(i) = &mut instruments {
            let notes = machine.vsu.take_music();
            if music_log {
                for (at, e) in &notes {
                    // The wave's id in hexadecimal, as music/instruments.toml names it.
                    let id = match e {
                        rc_hw::music::Event::On { wave, .. } => format!(" (wave {wave:08x})"),
                        _ => String::new(),
                    };
                    eprintln!("music frame {frame} sample {at}: {e:?}{id}");
                }
            }
            i.notes(&notes);
            i.mix(&mut audio);
        }
        host.audio(&audio);
        if let Some(w) = &mut wav {
            w.extend_from_slice(&audio);
        }
        let t3 = std::time::Instant::now();
        let input = host.frame(&scene);
        profile[2] += t3.elapsed();
        // `show_fps`: where the frames' time went, every 250 frames into the output (the log on
        // the Switch), the music's synthesis among the game's part.
        if args.options.show_fps && !args.headless && frame % 250 == 249 {
            let since = &mut profile_since;
            let per = |now: std::time::Duration, was: std::time::Duration| {
                (now - was).as_secs_f64() * 1e3 / 250.0
            };
            eprintln!(
                "frames: game {:.2} ms (drawing {:.2} ms), colours {:.2} ms, the window {:.2} ms a frame",
                per(profile[0], since[0]),
                per(machine.vip.draw_time, since[3]),
                per(profile[1], since[1]),
                per(profile[2], since[2]),
            );
            *since = [profile[0], profile[1], profile[2], machine.vip.draw_time];
        }
        held = input.keys;
        rewind_held = input.rewind;
        if !args.headless {
            aspect = input.aspect;
            font = input.font;
            interpolate = input.interpolate;
            if input.eyes != 0 {
                machine.vip.eyes_shown = input.eyes;
            }
        }
        if let Some(e) = input.edit {
            dev_edit(&mut machine, e);
            if matches!(e, rc_platform::DevEdit::Teleport(_)) {
                history = history.map(|_| Default::default());
            }
        }
        frame += 1;
        // Cartridge RAM: saved a second after the game last wrote it, and at the end (not while
        // going back).
        if machine.sram_dirty && rewinding.is_none() {
            machine.sram_dirty = false;
            written_at = Some(frame);
        }
        if written_at.is_some_and(|f| frame >= f + 50) {
            written_at = None;
            if let Some(s) = &mut save {
                s.write(&machine.sram);
            }
        }
        if input.quit || (args.frames != 0 && frame >= args.frames) {
            break;
        }
    }
    if let (Some(s), Some(_)) = (&mut save, written_at) {
        s.write(&machine.sram);
    }
    if check_layers {
        eprintln!(
            "layers: {frame} frames, both eyes equal to the frame buffers ({} from the layers, {} \
             from the frame buffers, {} with nothing shown)",
            layer_stats.layers, layer_stats.fallback, layer_stats.blank
        );
    }
    for (path, text) in [(&hashes, &hash_log), (&record, &record_log)] {
        if let Some(path) = path {
            std::fs::write(path, text).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    if let Some(t) = &machine.trace {
        let path = std::env::var("RC_TRACE_OUT")
            .unwrap_or_else(|_| format!("traces/run-{}.txt", std::process::id()));
        if let Some(dir) = Path::new(&path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(&path, t.text()).map_err(|e| format!("{path}: {e}"))?;
        eprintln!("trace: {path} ({} addresses)", t.executed.len());
    }
    if let (Some(path), Some(samples)) = (&wav_path, &wav) {
        std::fs::write(path, wav_file(samples)).map_err(|e| format!("{path}: {e}"))?;
    }
    if let Some(l) = &machine.lifted {
        eprintln!("interpreted instructions (misses): {}", l.miss_count);
        if let Some(m) = &l.misses {
            for pc in m.iter().take(40) {
                eprintln!("  miss {pc:08x}");
            }
        }
    }
    // The instrument each wave got, as a map file would name it.
    if let (true, Some(i)) = (music_log, &instruments) {
        for (wave, program) in i.chosen() {
            eprintln!("music: {wave:08x} = {{ program = {program} }}");
        }
    }
    if let Some((_, log)) = &machine.wram_watch {
        let frame_cycles = 20_000_000 / 50;
        for &(c, pc, o, v, w) in log {
            eprintln!(
                "watch frame {} pc {pc:08x} {} {:08x} = {v:02x}",
                c / frame_cycles,
                if w { "write" } else { "read" },
                0x0500_0000 + o
            );
        }
    }
    if let Some(log) = &machine.sram_log {
        // Runs of writes by the same code, one line each: frame, pc, first offset, count, values.
        let frame_cycles = 20_000_000 / 50;
        let mut i = 0;
        while i < log.len() {
            let (c, pc, o, _, w) = log[i];
            let mut j = i + 1;
            while j < log.len() && log[j].1 == pc && log[j].2 == log[j - 1].2 + 1 {
                j += 1;
            }
            let vals: Vec<String> = log[i..j.min(i + 24)]
                .iter()
                .map(|w| format!("{:02x}", w.3))
                .collect();
            eprintln!(
                "sram frame {} pc {pc:08x} {} {o:04x} x{}: {}",
                c / frame_cycles,
                if w { "write" } else { "read" },
                j - i,
                vals.join(" ")
            );
            i = j;
        }
    }
    if let Some(counts) = &machine.pc_counts {
        let mut v: Vec<_> = counts.iter().collect();
        v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (pc, n) in v.iter().take(24) {
            eprintln!("  {pc:08x} {n}");
        }
    }
    if std::env::var_os("RC_PROFILE").is_some() {
        let per = |d: std::time::Duration| d.as_secs_f64() * 1e6 / frame.max(1) as f64;
        eprintln!(
            "per frame: game {:.0} µs (of which drawing {:.0} µs), colours {:.0} µs, host {:.0} µs",
            per(profile[0]),
            per(machine.vip.draw_time),
            per(profile[1]),
            per(profile[2])
        );
        eprintln!(
            "waiting loops skipped: {:.1} % of the cycles",
            100.0 * machine.spin.skipped as f64 / machine.cpu.cycles.max(1) as f64
        );
    }
    let secs = started.elapsed().as_secs_f64();
    eprintln!(
        "{frame} frames in {secs:.2} s ({:.0} frames/s), {} instructions",
        frame as f64 / secs,
        machine.instructions
    );
    Ok(())
}

/// Interleaved stereo samples at the VSU's rate as a WAV file (`RC_WAV`).
fn wav_file(samples: &[i16]) -> Vec<u8> {
    let rate = rc_platform::AUDIO_RATE;
    let data = samples.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + data as usize);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 4).to_le_bytes());
    w.extend_from_slice(&4u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        w.extend_from_slice(&s.to_le_bytes());
    }
    w
}

/// The renderer's picture of `scene` in the chosen view, at 2× (side by side twice as wide), tilted
/// by `RC_TILT=x,y` (-1..1).
#[cfg(all(feature = "window", not(target_os = "horizon")))]
fn render_shot(
    offscreen: &mut Option<rc_platform::offscreen::Offscreen>,
    scene: &rc_hw::scene::Scene,
    options: &Options,
    path: &str,
) -> Result<(), String> {
    if offscreen.is_none() {
        *offscreen = Some(rc_platform::offscreen::Offscreen::new()?);
    }
    let o = offscreen.as_mut().unwrap();
    let tilt = std::env::var("RC_TILT").ok().and_then(|v| {
        let (x, y) = v.split_once(',')?;
        Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
    });
    let camera = rc_render::Camera {
        tilt: tilt.unwrap_or([0.0, 0.0]),
        depth: options.depth,
    };
    let wide = matches!(options.view, View::SideBySide | View::CrossEyed);
    // Twice the view's size (the screen's, or a wider view's).
    let one = u32::from(scene.view.w) * 2;
    let (w, h) = (if wide { one * 2 } else { one }, 448);
    // RC_TOUCH=x,y: the touch buttons over the picture, with a finger at x, y (0..1).
    let circles = match std::env::var("RC_TOUCH").ok().and_then(|v| {
        let (x, y) = v.split_once(',')?;
        Some([x.trim().parse().ok()?, y.trim().parse().ok()?])
    }) {
        Some(at) => {
            let mut t = rc_platform::touch::Touch::default();
            t.put(0, at);
            t.circles(w as f32, h as f32, options.menu, false, options.rewind)
        }
        None => Vec::new(),
    };
    o.set_smooth(options.smooth);
    o.set_gray(options.palette == rc_platform::Palette::Gray);
    let px = o.render(scene, options.view, camera, &circles, w, h);
    let png = rc_platform::png::encode_rgba(w as usize, h as usize, &px);
    std::fs::write(path, png).map_err(|e| format!("{path}: {e}"))
}

#[cfg(any(not(feature = "window"), target_os = "horizon"))]
fn render_shot(
    _: &mut Option<()>,
    _: &rc_hw::scene::Scene,
    _: &Options,
    path: &str,
) -> Result<(), String> {
    Err(format!("{path}: RC_RENDER_SHOT needs the window feature"))
}

/// The developer menu's change to the running game (`vbwlsave::live_edit`): in WRAM and in the
/// file played, saved as when the game writes it.
fn dev_edit(machine: &mut rc_runtime::Machine, e: rc_platform::DevEdit) {
    let edit = match e {
        rc_platform::DevEdit::Coins(c) => vbwlsave::LiveEdit::Coins(c),
        rc_platform::DevEdit::Lives(l) => vbwlsave::LiveEdit::Lives(l),
        rc_platform::DevEdit::Teleport(room) => {
            match teleport(machine, room) {
                Ok(()) => eprintln!("developer: teleported to room {room}"),
                Err(err) => eprintln!("developer: room {room}: {err}"),
            }
            return;
        }
    };
    match vbwlsave::live_edit(&mut machine.wram, &mut machine.sram, edit) {
        Ok(()) => {
            machine.sram_dirty = true;
            eprintln!("developer: {e:?}");
        }
        Err(err) => eprintln!("developer: {e:?}: {err}"),
    }
}

/// Which characters make the game's simple text (`assets/glyphs.txt`: the status bar's and a save
/// point's digits), for the outline font (`rc_hw::text`).
pub const GLYPHS: &str = include_str!("../assets/glyphs.txt");

/// [`GLYPHS`] read.
pub fn glyph_table() -> rc_hw::text::Table {
    rc_hw::text::Table::parse(GLYPHS).expect("the built-in glyph table")
}

/// Frames from the reset to the room: the game's start through the title and the file select
/// (Start every 200 frames), and the room shown.
pub const TELEPORT_FRAMES: u32 = 1400;

/// The developer menu's TELEPORT TO: the file played resumes in `room` (`vbwlsave::teleport`), the
/// console starts again and Start is pressed through the precaution screen, the title and the
/// file select, unpaced, until the room shows. As WarioLand3Recomp's.
pub fn teleport(machine: &mut rc_runtime::Machine, room: u32) -> Result<(), String> {
    vbwlsave::teleport(&mut machine.sram, room).map_err(|e| e.to_string())?;
    machine.sram_dirty = true;
    machine.reset();
    let mut discard = Vec::new();
    for f in 0..TELEPORT_FRAMES {
        let start = (200..=1200).step_by(200).any(|s| (s..s + 5).contains(&f));
        let keys = rc_hw::keypad::SIGNATURE | if start { rc_hw::keypad::START } else { 0 };
        machine.set_keys(keys);
        machine.run_frame();
        discard.clear();
        machine.take_audio(&mut discard);
        machine.vsu.take_music();
    }
    Ok(())
}

/// The cartridge RAM kept as `<user dir>/<stem>.json` (`vbwlsave::json`, docs/SAVES.md): every
/// value the game keeps by name, and what the original cannot keep (when, how often, how long).
/// Without it the raw 64 KiB of `<stem>.sav` are read, as older shells and other programs write
/// them; that file is never written again.
struct SaveFile {
    json: PathBuf,
    extra: vbwlsave::json::Extra,
    /// The time played before this run, and when it started.
    play_before: u64,
    started: std::time::Instant,
}

impl SaveFile {
    /// The save file in `dir` and the cartridge RAM it holds (none: the game starts empty). A JSON
    /// save that cannot be read stops the game here, before a save could replace it.
    fn open(dir: &Path, stem: &str) -> Result<(SaveFile, Option<Vec<u8>>), String> {
        let json = dir.join(format!("{stem}.json"));
        let mut extra = vbwlsave::json::Extra::default();
        // A save renamed only half way (`replace`) is still whole beside it.
        let read = std::fs::read_to_string(&json).or_else(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                std::fs::read_to_string(json.with_extension("json.tmp")).map_err(|_| e)
            } else {
                Err(e)
            }
        });
        let loaded = match read {
            Ok(text) => {
                let (save, e) = vbwlsave::json::from_json(&text).map_err(|e| {
                    format!(
                        "{}: {e} (mend it, or move it away to start again)",
                        json.display()
                    )
                })?;
                eprintln!("save: {}", json.display());
                extra = e;
                Some(save.bytes)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let sav = dir.join(format!("{stem}.sav"));
                let bytes = std::fs::read(&sav).ok();
                if bytes.is_some() {
                    eprintln!(
                        "save: {} read; the game saves into {}",
                        sav.display(),
                        json.display()
                    );
                }
                bytes
            }
            Err(e) => return Err(format!("{}: {e}", json.display())),
        };
        Ok((
            SaveFile {
                json,
                play_before: extra.play_seconds,
                extra,
                started: std::time::Instant::now(),
            },
            loaded,
        ))
    }

    fn write(&mut self, sram: &[u8]) {
        let Ok(save) = vbwlsave::Save::parse(sram) else {
            eprintln!("save: {} bytes of cartridge RAM: not saved", sram.len());
            return;
        };
        let e = &mut self.extra;
        e.play_seconds = self.play_before + self.started.elapsed().as_secs();
        e.writes += 1;
        e.written = Some(vbwlsave::json::now_utc());
        e.program = Some(concat!("vbwarioland ", env!("CARGO_PKG_VERSION")).into());
        let text = vbwlsave::json::to_json(&save, e);
        if let Some(dir) = self.json.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        // Written beside and renamed, so a crash never leaves half a save.
        let tmp = self.json.with_extension("json.tmp");
        let ok = std::fs::write(&tmp, text).and_then(|()| replace(&tmp, &self.json));
        if let Err(e) = ok {
            eprintln!("save: {}: {e}", self.json.display());
        }
    }
}

/// `tmp` renamed to `dest`, replacing it. The Switch's SD card refuses to rename onto a file that
/// exists: there the old one goes first (a save cut off between the two is read from `tmp`).
fn replace(tmp: &Path, dest: &Path) -> std::io::Result<()> {
    match std::fs::rename(tmp, dest) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            std::fs::remove_file(dest)?;
            std::fs::rename(tmp, dest)
        }
        r => r,
    }
}

/// Scripted input and screenshots for headless runs (`RC_INPUT`, `RC_SCREENSHOT`).
#[derive(Default)]
struct Script {
    /// (first frame, frames, keys)
    holds: Vec<(u64, u64, u16)>,
    /// A recorded session (`RC_INPUT=@file`): the keys of every frame.
    replay: Vec<u16>,
    shots: Vec<(u64, String)>,
    /// `RC_RENDER_SHOT`: the renderer's picture (the view, the tilt) at a frame.
    render_shots: Vec<(u64, String)>,
    /// `RC_REWIND=N:frames,...`: rewind held from frame N for some frames (rewind on).
    rewinds: Vec<(u64, u64)>,
}

impl Script {
    fn from_env() -> Result<Script, String> {
        use rc_runtime::keypad as k;
        let mut s = Script::default();
        if let Some(file) = std::env::var("RC_INPUT")
            .ok()
            .and_then(|v| v.strip_prefix('@').map(String::from))
        {
            let text = std::fs::read_to_string(&file).map_err(|e| format!("{file}: {e}"))?;
            for line in text.lines().filter(|l| !l.trim().is_empty()) {
                s.replay.push(
                    u16::from_str_radix(line.trim(), 16).map_err(|e| format!("{file}: {e}"))?,
                );
            }
        } else if let Ok(v) = std::env::var("RC_INPUT") {
            for item in v.split(',').filter(|i| !i.is_empty()) {
                let parts: Vec<&str> = item.split(':').collect();
                let [at, keys, n] = parts[..] else {
                    return Err(format!("RC_INPUT: {item:?} is not frame:keys:frames"));
                };
                let mut bits = 0;
                for c in keys.chars() {
                    bits |= match c {
                        'u' => k::LEFT_UP,
                        'd' => k::LEFT_DOWN,
                        'l' => k::LEFT_LEFT,
                        'r' => k::LEFT_RIGHT,
                        'U' => k::RIGHT_UP,
                        'D' => k::RIGHT_DOWN,
                        'L' => k::RIGHT_LEFT,
                        'R' => k::RIGHT_RIGHT,
                        'a' => k::A,
                        'b' => k::B,
                        'q' => k::L,
                        'w' => k::R,
                        's' => k::START,
                        'e' => k::SELECT,
                        _ => return Err(format!("RC_INPUT: unknown key {c:?}")),
                    };
                }
                let num = |x: &str| {
                    x.parse::<u64>()
                        .map_err(|e| format!("RC_INPUT: {x:?}: {e}"))
                };
                s.holds.push((num(at)?, num(n)?, bits));
            }
        }
        if let Ok(v) = std::env::var("RC_RENDER_SHOT") {
            for item in v.split(',').filter(|i| !i.is_empty()) {
                let (path, n) = item
                    .rsplit_once('@')
                    .ok_or("RC_RENDER_SHOT: file.png@frame")?;
                let n = n.parse().map_err(|e| format!("RC_RENDER_SHOT: {e}"))?;
                s.render_shots.push((n, path.into()));
            }
        }
        if let Ok(v) = std::env::var("RC_REWIND") {
            for item in v.split(',').filter(|i| !i.is_empty()) {
                let parse = || {
                    let (at, n) = item.split_once(':')?;
                    Some((at.trim().parse().ok()?, n.trim().parse().ok()?))
                };
                s.rewinds
                    .push(parse().ok_or(format!("RC_REWIND: {item:?} is not frame:frames"))?);
            }
        }
        if let Ok(v) = std::env::var("RC_SCREENSHOT") {
            for item in v.split(',').filter(|i| !i.is_empty()) {
                let (path, n) = item
                    .rsplit_once('@')
                    .ok_or("RC_SCREENSHOT: file.png@frame")?;
                s.shots.push((
                    n.parse().map_err(|e| format!("RC_SCREENSHOT: {e}"))?,
                    path.into(),
                ));
            }
        }
        Ok(s)
    }

    fn keys(&self, frame: u64) -> u16 {
        let recorded = self.replay.get(frame as usize).copied().unwrap_or(0);
        recorded
            | self
                .holds
                .iter()
                .filter(|(at, n, _)| (*at..at + n).contains(&frame))
                .fold(0, |k, h| k | h.2)
    }

    fn rewind(&self, frame: u64) -> bool {
        self.rewinds
            .iter()
            .any(|&(at, n)| (at..at + n).contains(&frame))
    }

    fn render_shot(&self, frame: u64) -> Option<&str> {
        self.render_shots
            .iter()
            .find(|s| s.0 == frame)
            .map(|s| s.1.as_str())
    }

    fn shot(&self, frame: u64) -> Option<&str> {
        self.shots
            .iter()
            .find(|s| s.0 == frame)
            .map(|s| s.1.as_str())
    }
}

/// Runs the program with its command line; the exit code.
pub fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("vbwarioland: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The Switch: libnx's start calls `main` of the program linked from this library
/// (`tools/build-switch`).
#[cfg(target_os = "horizon")]
#[allow(unsafe_code)] // the name libnx calls
#[unsafe(export_name = "main")]
pub extern "C" fn switch_main(
    _argc: std::ffi::c_int,
    _argv: *mut *mut std::ffi::c_char,
) -> std::ffi::c_int {
    rc_platform::horizon::start();
    match run() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("vbwarioland: {e}");
            1
        }
    }
}

/// Android: SDL's `SDLActivity` loads `libmain.so` and calls this on its own thread.
#[cfg(target_os = "android")]
#[allow(unsafe_code)] // the name SDL calls
#[unsafe(no_mangle)]
pub extern "C" fn SDL_main(
    _argc: std::ffi::c_int,
    _argv: *mut *mut std::ffi::c_char,
) -> std::ffi::c_int {
    match run() {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("vbwarioland: {e}");
            1
        }
    }
}
