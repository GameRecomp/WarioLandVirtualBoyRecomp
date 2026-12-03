// SPDX-License-Identifier: MIT
//! The converter for the browser page (docs/PLAN.md, M7/M8): `rc-convert` and `rc-emit-native`
//! built for `wasm32-unknown-unknown`, called by `web/worker.js` through plain exports (no
//! wasm-bindgen). The worker copies the dump, a template and the colour pack in (`rcw_alloc`),
//! calls a function, and reads the result or the error message.
//!
//! - `rcw_identify(rom)`: 1 when the dump is the one the converter knows (its name the result).
//! - `rcw_convert(template, rom, pack)`: a package for the template's system, with the game's
//!   native code for that system's machines (Cranelift) and the colour pack if given (length 0:
//!   none). The result is the package; its file name is at `rcw_name()`.
//!
//! The result is at `rcw_result()` (`rcw_result_len()` bytes); on failure the functions return 0
//! and the message is the result. Nothing of the game is part of the module: the player's
//! browser makes the package from the player's own dump.

use std::cell::RefCell;

const MANIFEST: &str = include_str!("../../../../games/vbwarioland/game.toml");
const SEEDS: &str = include_str!("../../../../games/vbwarioland/seeds.txt");

thread_local! {
    static RESULT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static NAME: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// `len` bytes for the worker to fill (never freed: a page converts a few times at most).
#[unsafe(no_mangle)]
#[allow(unsafe_code)]
pub extern "C" fn rcw_alloc(len: usize) -> *mut u8 {
    let mut v = vec![0u8; len.max(1)];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

fn bytes<'a>(p: *const u8, len: usize) -> &'a [u8] {
    if len == 0 || p.is_null() {
        return &[];
    }
    // SAFETY: the worker passes memory it got from `rcw_alloc` and filled, `len` bytes of it.
    #[allow(unsafe_code)]
    unsafe {
        std::slice::from_raw_parts(p, len)
    }
}

fn finish(r: Result<Vec<u8>, String>) -> u32 {
    let (ok, data) = match r {
        Ok(v) => (1, v),
        Err(e) => (0, e.into_bytes()),
    };
    RESULT.with(|c| *c.borrow_mut() = data);
    ok
}

#[unsafe(no_mangle)]
#[allow(unsafe_code)]
pub extern "C" fn rcw_result() -> *const u8 {
    RESULT.with(|c| c.borrow().as_ptr())
}

#[unsafe(no_mangle)]
#[allow(unsafe_code)]
pub extern "C" fn rcw_result_len() -> usize {
    RESULT.with(|c| c.borrow().len())
}

#[unsafe(no_mangle)]
#[allow(unsafe_code)]
pub extern "C" fn rcw_name() -> *const u8 {
    NAME.with(|c| c.borrow().as_ptr())
}

#[unsafe(no_mangle)]
#[allow(unsafe_code)]
pub extern "C" fn rcw_name_len() -> usize {
    NAME.with(|c| c.borrow().len())
}

fn catalog() -> Result<rc_manifest::Catalog, String> {
    rc_manifest::Catalog::from_texts_with_seeds(&[(MANIFEST, SEEDS)])
}

#[unsafe(no_mangle)]
#[allow(unsafe_code)]
pub extern "C" fn rcw_identify(rom: *const u8, rom_len: usize) -> u32 {
    let rom = bytes(rom, rom_len);
    finish(catalog().and_then(|c| {
        c.identify(rom)
            .map(|h| h.rom.name.clone().into_bytes())
            .ok_or_else(|| "not the supported dump (docs/TARGETS.md)".to_string())
    }))
}

/// The package for a template's system: see the module's description.
pub fn convert(template: &[u8], rom: &[u8], pack: &[u8]) -> Result<(String, Vec<u8>), String> {
    let cat = catalog()?;
    let hit = cat
        .identify(rom)
        .ok_or("not the supported dump (docs/TARGETS.md)")?;
    let tpl = rc_convert::template(template)?;
    let map = rc_discover::discover(
        rom,
        &hit.game.discover.seed_list()?,
        &rc_discover::trace::Trace::default(),
    );
    let mut blobs = Vec::new();
    for &t in rc_emit_native::Target::for_system(&tpl.system) {
        blobs.push((t.name(), rc_emit_native::compile(rom, &map, t)?));
    }
    let code: Vec<(&str, &[u8])> = blobs.iter().map(|(n, b)| (*n, &b[..])).collect();
    let pack_name = hit
        .game
        .colorpacks_for(hit.rom)
        .next()
        .map_or("colorpack.vbcp".to_string(), |e| e.file.clone());
    let pack = (!pack.is_empty()).then_some((pack_name.as_str(), pack));
    let pkg = rc_convert::package(&tpl, rom, pack, &code)?;
    Ok((rc_convert::package_name(&tpl), pkg))
}

#[unsafe(no_mangle)]
#[allow(unsafe_code)]
pub extern "C" fn rcw_convert(
    template: *const u8,
    template_len: usize,
    rom: *const u8,
    rom_len: usize,
    pack: *const u8,
    pack_len: usize,
) -> u32 {
    let r = convert(
        bytes(template, template_len),
        bytes(rom, rom_len),
        bytes(pack, pack_len),
    )
    .map(|(name, pkg)| {
        NAME.with(|c| *c.borrow_mut() = name.into_bytes());
        pkg
    });
    finish(r)
}
