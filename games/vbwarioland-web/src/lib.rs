// SPDX-License-Identifier: MIT
//! The browser player (docs/PLAN.md, M8): the runtime, the hardware and the renderer in one
//! WebAssembly module, built with wasm-bindgen (wgpu needs it on the web). `web/player.js` drives
//! it: it gives the cartridge image, the colour pack and the save, calls [`Player::frame`] at the
//! Virtual Boy's 50 Hz and [`Player::render`] at the display's rate with the tilt, and plays the
//! sound [`Player::audio`] hands back.
//!
//! No JSPI is needed: the runtime returns from a frame with nothing of the guest on the host's
//! stack (lifted code never nests guest calls), so a frame is a plain call. The game's code comes
//! as a WebAssembly module made here from the dump ([`code_module`], `rc-emit-wasm`), which the
//! page puts into this module's function table ([`Player::attach_code`]); without it the
//! interpreter runs.
#![cfg(target_family = "wasm")]

use rc_hw::scene::Scene;
use rc_render::{Camera, Renderer, Target, View};
use rc_runtime::Machine;
use wasm_bindgen::prelude::*;

const MANIFEST: &str = include_str!("../../vbwarioland/game.toml");

/// What rumbles, the window's own (games/vbwarioland).
#[path = "../../vbwarioland/src/rumble.rs"]
mod rumble;

/// The level beside the screen for a wider view, the window's own (games/vbwarioland).
#[path = "../../vbwarioland/src/wide.rs"]
mod wide;

#[path = "../../vbwarioland/src/quirks.rs"]
mod quirks;

fn err(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(message: &str);
}

/// A panic's message (wgpu's validation errors among them) in the browser's console, rather than
/// only "unreachable executed".
#[wasm_bindgen(start)]
fn start() {
    std::panic::set_hook(Box::new(|info| console_error(&info.to_string())));
}

/// The pinned dump these bytes are (its name), or `undefined`.
#[wasm_bindgen]
pub fn identify(bytes: &[u8]) -> Option<String> {
    let c = rc_manifest::Catalog::from_texts(&[MANIFEST]).ok()?;
    c.identify(bytes).map(|h| h.rom.name.clone())
}

/// The colour pack the manifest pins, as JSON: `url`, `sha256`, `size`, `file`, `name`,
/// `license`, `source` (the page fetches it; its host allows CORS).
#[wasm_bindgen]
pub fn colorpack() -> Option<String> {
    let c = rc_manifest::Catalog::from_texts(&[MANIFEST]).ok()?;
    let p = c.games.first()?.colorpacks.first()?;
    let q = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    Some(format!(
        "{{\"url\":\"{}\",\"sha256\":\"{}\",\"size\":{},\"file\":\"{}\",\"name\":\"{}\",\"license\":\"{}\",\"source\":\"{}\"}}",
        q(&p.url),
        p.sha256,
        p.size,
        q(&p.file),
        q(&p.name),
        q(&p.license),
        q(&p.source)
    ))
}

/// Whether bytes are the pinned colour pack.
#[wasm_bindgen]
pub fn is_colorpack(bytes: &[u8]) -> bool {
    rc_manifest::Catalog::from_texts(&[MANIFEST])
        .ok()
        .is_some_and(|c| c.identify_colorpack(bytes).is_some())
}

/// The game's code as a WebAssembly module (`rc-emit-wasm`), found in the dump by the manifest's
/// seeds; `undefined` when the dump is not the pinned one.
#[wasm_bindgen]
pub fn code_module(rom: &[u8]) -> Option<Vec<u8>> {
    let seeds = include_str!("../../vbwarioland/seeds.txt");
    let c = rc_manifest::Catalog::from_texts_with_seeds(&[(MANIFEST, seeds)]).ok()?;
    let hit = c.identify(rom)?;
    let seeds = hit.game.discover.seed_list().ok()?;
    let map = rc_discover::discover(rom, &seeds, &rc_discover::trace::Trace::default());
    Some(rc_emit_wasm::compile(rom, &map))
}

/// The code module's entries (its `rc.entries` section: ROM offset and function index pairs) on
/// the machine, its functions in the table from `table_base` on; the number of block starts.
fn attach(machine: &mut Machine, entries: &[u8], table_base: u32) -> usize {
    let list: Vec<(u32, u32)> = entries
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| {
            (
                u32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                u32::from_le_bytes([c[4], c[5], c[6], c[7]]),
            )
        })
        .collect();
    machine.set_code_module(&list, table_base)
}

/// The game without a picture, for tests: frame hashes to compare with the native runtime's.
#[wasm_bindgen]
pub struct Emu {
    machine: Machine,
}

#[wasm_bindgen]
impl Emu {
    #[wasm_bindgen(constructor)]
    pub fn new(rom: Vec<u8>) -> Result<Emu, JsValue> {
        if identify(&rom).is_none() {
            return Err(err("not the pinned dump"));
        }
        Ok(Emu {
            machine: Machine::new(rom),
        })
    }

    /// The CPU's state in one line (tests).
    pub fn state(&self) -> String {
        let m = &self.machine;
        format!(
            "pc={:08x} psw={:08x} fatal={} halted={} instructions={} cycles={} {}",
            m.cpu.pc,
            m.cpu.psw,
            m.fatal,
            m.halted,
            m.instructions,
            m.cpu.cycles,
            m.vip.status()
        )
    }

    /// Runs the code module (see [`attach`]); the number of block starts.
    pub fn attach_code(&mut self, entries: &[u8], table_base: u32) -> usize {
        attach(&mut self.machine, entries, table_base)
    }

    /// One display frame with these buttons; the hash of both eyes' frame buffers (hex).
    pub fn frame(&mut self, keys: u16) -> String {
        self.machine.set_keys(keys);
        self.machine.run_frame();
        format!("{:016x}", self.machine.frame_hash())
    }
}

#[wasm_bindgen]
pub struct Player {
    machine: Machine,
    scene: Scene,
    audio: Vec<i16>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    view: View,
    depth: f32,
    /// The scene changed since it was last given to the renderer.
    fresh: bool,
    /// The JSON save's `extra` (kept as found, with when, how often and how long), the frames run
    /// here, and the time played before this page.
    extra: vbwlsave::json::Extra,
    frames: u64,
    play_before: u64,
    /// `music = instruments`: the synthesizer playing the wave channels' notes.
    instruments: Option<rc_platform::music::Instruments>,
    /// The rumble's effects, and the rumble since the page last took it ([`Player::rumble`]).
    rumbler: rumble::Rumbler,
    rumble: Option<rc_platform::Rumble>,
    /// `rewind`: the states of the frames before; while going back, the cartridge RAM as it
    /// began.
    history: Option<rc_runtime::rewind::History>,
    rewinding: Option<Vec<u8>>,
    /// The view's shape (`aspect`), and what the wider view knows of the level.
    aspect: rc_platform::Aspect,
    surroundings: wide::Surroundings,
    objects: wide::Objects,
}

/// A player on `canvas` for the cartridge `rom` (checked against the manifest), with the colour
/// pack and the save when the page has them (the JSON save, or the raw cartridge RAM an older page
/// kept). A JSON save that cannot be read is an error: the page then stops rather than save over
/// it.
#[wasm_bindgen]
pub async fn create(
    canvas: web_sys::HtmlCanvasElement,
    rom: Vec<u8>,
    colorpack: Option<Vec<u8>>,
    save: Option<Vec<u8>>,
) -> Result<Player, JsValue> {
    if identify(&rom).is_none() {
        return Err(err("not the pinned dump of Virtual Boy Wario Land"));
    }
    let instance = wgpu::util::new_instance_with_webgpu_detection(
        wgpu::InstanceDescriptor::new_without_display_handle(),
    )
    .await;
    let (w, h) = (canvas.width().max(1), canvas.height().max(1));
    let surface = instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas))
        .map_err(err)?;
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            force_fallback_adapter: false,
            compatible_surface: Some(&surface),
            ..Default::default()
        })
        .await
        .map_err(err)?;
    let (device, queue) = adapter
        .request_device(&wgpu::DeviceDescriptor {
            label: Some("vb"),
            required_limits: wgpu::Limits::downlevel_webgl2_defaults()
                .using_resolution(adapter.limits()),
            ..Default::default()
        })
        .await
        .map_err(err)?;
    let caps = surface.get_capabilities(&adapter);
    let format = caps
        .formats
        .iter()
        .copied()
        .find(|f| !f.is_srgb())
        .or(caps.formats.first().copied())
        .ok_or_else(|| err("the canvas offers no format"))?;
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: w,
        height: h,
        present_mode: wgpu::PresentMode::Fifo,
        desired_maximum_frame_latency: 2,
        alpha_mode: caps.alpha_modes[0],
        view_formats: vec![],
    };
    // What the browser's graphics refuse (a shader WebGL2 cannot compile, a binding it cannot
    // take) is an error the page shows, not a panic that leaves the page waiting on a black canvas.
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    surface.configure(&device, &config);
    let renderer = Renderer::new(&device, format);
    if let Some(e) = scope.pop().await {
        return Err(err(format!("the renderer: {e}")));
    }

    let mut machine = Machine::new(rom);
    machine.irq_peek = Some(rumble::peek());
    machine.vip.stray_stores = quirks::STRAY_STORES.to_vec();
    if let Some(bytes) = &colorpack {
        let pack = rc_colorpack::Pack::parse(bytes).map_err(err)?;
        machine.vip.colors = rc_hw::colors::Colors::from_pack(&pack);
    }
    let mut extra = vbwlsave::json::Extra::default();
    if let Some(b) = save {
        let raw = if vbwlsave::json::is_json(&b) {
            let text = String::from_utf8(b).map_err(err)?;
            let (s, e) = vbwlsave::json::from_json(&text)
                .map_err(|e| err(format!("the save (VBWarioLand.json): {e}")))?;
            extra = e;
            s.bytes
        } else {
            b
        };
        let n = raw.len().min(machine.sram.len());
        machine.sram[..n].copy_from_slice(&raw[..n]);
    }
    let surroundings = wide::Surroundings::new(&machine);
    let objects = wide::Objects::new(&mut machine);
    Ok(Player {
        machine,
        scene: Scene::default(),
        audio: Vec::new(),
        surface,
        config,
        device,
        queue,
        renderer,
        // The original's picture (one eye) until the page chooses another view.
        view: View::Left,
        depth: 1.5,
        fresh: true,
        play_before: extra.play_seconds,
        extra,
        frames: 0,
        instruments: None,
        rumbler: rumble::Rumbler::default(),
        rumble: None,
        history: None,
        rewinding: None,
        aspect: rc_platform::Aspect::Original,
        surroundings,
        objects,
    })
}

#[wasm_bindgen]
impl Player {
    /// Runs the code module the page put into the table (see [`attach`]); the number of blocks.
    pub fn attach_code(&mut self, entries: &[u8], table_base: u32) -> usize {
        attach(&mut self.machine, entries, table_base)
    }

    /// One display frame of the game (20 ms) with these buttons held (`rc_hw::keypad` bits), or,
    /// with `back` and [`Player::set_rewind`] on, a frame back (silent: the frame before the one
    /// shown run again, as the window's).
    pub fn frame(&mut self, keys: u16, back: bool) {
        match &mut self.history {
            Some(h) if back => {
                if self.rewinding.is_none() {
                    self.rewinding = Some(self.machine.sram.clone());
                    if let Some(i) = &mut self.instruments {
                        let off: Vec<_> = (0..rc_hw::music::CHANNELS as u8)
                            .map(|ch| (0, rc_hw::music::Event::Off { ch }))
                            .collect();
                        i.notes(&off);
                    }
                }
                h.back(&mut self.machine);
            }
            _ => {
                // Back before a save: the game's progress is what it was then, saved again.
                if self
                    .rewinding
                    .take()
                    .is_some_and(|before| before != self.machine.sram)
                {
                    self.machine.sram_dirty = true;
                }
                self.machine.set_keys(keys | rc_hw::keypad::SIGNATURE);
                if let Some(h) = &mut self.history {
                    h.push(&self.machine);
                }
                // The view's shape: the setting's, or the canvas's (each picture's, side by side).
                let columns = if self.view == View::SideBySide { 2 } else { 1 };
                let ratio = self
                    .aspect
                    .ratio(Some((self.config.width / columns, self.config.height)));
                let width = ratio.and_then(rc_hw::scene::ViewRect::width_for);
                self.objects.set(&mut self.machine, width);
                self.machine.vip.wide = self.surroundings.wide(&self.machine, width);
                self.machine.run_frame();
            }
        }
        self.machine.scene(&mut self.scene);
        let from = self.audio.len();
        self.machine.take_audio(&mut self.audio);
        let seen = self
            .machine
            .irq_peek
            .as_mut()
            .map(|p| std::mem::take(&mut p.seen))
            .unwrap_or_default();
        if self.rewinding.is_some() {
            self.audio.truncate(from);
            self.machine.vsu.take_music();
        } else if let Some(r) = self.rumbler.frame(&seen) {
            self.rumble = Some(self.rumble.map_or(r, |o| o.max(r)));
        }
        if let Some(i) = &mut self.instruments {
            i.notes(&self.machine.vsu.take_music());
            i.mix(&mut self.audio[from..]);
        }
        self.fresh = true;
        self.frames += 1;
    }

    /// The rumble since the last call, for the page (a gamepad's `vibrationActuator`, else the
    /// phone's `navigator.vibrate`): the low and the high motor's strength (0–1) and the
    /// milliseconds; empty when there is none.
    pub fn rumble(&mut self) -> Vec<f32> {
        self.rumble
            .take()
            .map_or(Vec::new(), |r| vec![r.low, r.high, r.ms as f32])
    }

    /// Whether the states of the frames before are kept, to go back to (`rewind`).
    pub fn set_rewind(&mut self, on: bool) {
        if on != self.history.is_some() {
            self.history = on.then(Default::default);
            self.rewinding = None;
        }
    }

    /// Draws the latest frame into the canvas (`width × height` pixels) with the tilt (-1..1).
    pub fn render(&mut self, width: u32, height: u32, tilt_x: f32, tilt_y: f32) {
        let (width, height) = (width.max(1), height.max(1));
        if (width, height) != (self.config.width, self.config.height) {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
        }
        if self.fresh {
            self.renderer
                .prepare(&self.device, &self.queue, &self.scene);
            self.fresh = false;
        }
        let texture = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t)
            | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
            _ => {
                self.surface.configure(&self.device, &self.config);
                return;
            }
        };
        let view = texture.texture.create_view(&Default::default());
        let mut enc = self.device.create_command_encoder(&Default::default());
        let target = Target {
            view: &view,
            width,
            height,
        };
        let camera = Camera {
            tilt: [tilt_x, tilt_y],
            depth: self.depth,
        };
        self.renderer.draw(
            &self.device,
            &self.queue,
            &mut enc,
            &target,
            self.view,
            camera,
        );
        self.queue.submit([enc.finish()]);
        self.queue.present(texture);
    }

    /// The sound made since the last call: interleaved stereo at [`Player::audio_rate`].
    pub fn audio(&mut self) -> Vec<i16> {
        std::mem::take(&mut self.audio)
    }

    pub fn audio_rate(&self) -> u32 {
        rc_hw::vsu::RATE
    }

    /// The view by name (`layers`, `left`, `right`, `anaglyph`, `side-by-side`, `cross-eyed`).
    pub fn set_view(&mut self, name: &str) -> bool {
        let Some(v) = View::from_name(name) else {
            return false;
        };
        self.view = v;
        // One eye's view needs one eye's layers (the 3d view the right eye's too).
        self.machine.vip.eyes_shown = match v {
            View::Left => rc_hw::scene::eyes::LEFT,
            View::Right => rc_hw::scene::eyes::RIGHT,
            _ => rc_hw::scene::eyes::BOTH,
        };
        true
    }

    /// The view's shape by name (`original`, `16:9`, `21:9`, `window`: the canvas's).
    pub fn set_aspect(&mut self, name: &str) -> bool {
        rc_platform::Aspect::from_name(name)
            .map(|a| self.aspect = a)
            .is_some()
    }

    pub fn view(&self) -> String {
        self.view.name().into()
    }

    /// The next view (a key cycles through them).
    pub fn next_view(&mut self) -> String {
        self.view = self.view.next();
        self.view()
    }

    /// The developer settings' change to the running game (`coins` or `lives`), in WRAM and the
    /// file played, as the window's menu makes it; an error when no file is begun yet.
    pub fn dev_edit(&mut self, what: &str, value: u32) -> Result<(), JsValue> {
        let e = match what {
            "coins" => vbwlsave::LiveEdit::Coins(value.min(99_999)),
            "lives" => vbwlsave::LiveEdit::Lives(value.min(99) as u16),
            _ => return Err(err(format!("{what}: coins or lives"))),
        };
        vbwlsave::live_edit(&mut self.machine.wram, &mut self.machine.sram, e).map_err(err)?;
        self.machine.sram_dirty = true;
        Ok(())
    }

    /// The developer settings' TELEPORT TO: the file played resumes in `room` (one of
    /// [`teleports`]), the console starts again and Start is pressed through to the room, at once
    /// (as the window's, `vbwarioland::teleport`).
    pub fn teleport(&mut self, room: u32) -> Result<(), JsValue> {
        vbwlsave::teleport(&mut self.machine.sram, room).map_err(err)?;
        self.machine.sram_dirty = true;
        self.machine.reset();
        // Another console: nothing to go back to.
        self.history = self.history.take().map(|_| Default::default());
        self.rewinding = None;
        let mut discard = Vec::new();
        for f in 0..1400u32 {
            let start = (200..=1200).step_by(200).any(|s| (s..s + 5).contains(&f));
            let keys = rc_hw::keypad::SIGNATURE | if start { rc_hw::keypad::START } else { 0 };
            self.machine.set_keys(keys);
            self.machine.run_frame();
            discard.clear();
            self.machine.take_audio(&mut discard);
            self.machine.vsu.take_music();
        }
        self.machine.scene(&mut self.scene);
        self.fresh = true;
        Ok(())
    }

    /// The music by a SoundFont's instruments (the one built in) or by the chip, from the next
    /// notes on.
    pub fn set_instruments(&mut self, on: bool) -> Result<(), JsValue> {
        if on == self.instruments.is_some() {
            return Ok(());
        }
        if on {
            self.instruments = Some(
                rc_platform::music::Instruments::new(rc_platform::music::builtin_soundfont())
                    .map_err(err)?,
            );
            self.machine.vsu.music = Some(Default::default());
        } else {
            self.instruments = None;
            self.machine.vsu.music = None;
        }
        Ok(())
    }

    /// Black and white (`palette = gray`).
    pub fn set_gray(&mut self, on: bool) {
        self.renderer.gray = on;
    }

    /// The pixels enlarged by OmniScale rather than as squares.
    /// Pictures shown every other frame drawn half transparent (`flicker = blend`).
    pub fn set_blend_flicker(&mut self, on: bool) {
        self.machine.vip.blend_flicker = on;
    }

    pub fn set_smooth(&mut self, on: bool) {
        self.renderer.smooth = on;
    }

    /// The status bar's and the save points' digits from the outline font (`font`).
    /// Motion drawn between the game's frames (`interpolate`): the VIP keeps where things were.
    pub fn set_interpolate(&mut self, on: bool) {
        self.machine.vip.motion = on;
    }

    /// How far back towards the frame before the next picture shows the motion (0 to 1; the page
    /// sets it from the time since the last game frame).
    pub fn set_behind(&mut self, behind: f32) {
        self.renderer.behind = behind;
    }

    pub fn set_font(&mut self, on: bool) {
        self.machine.vip.text = on.then(|| {
            std::sync::Arc::new(
                rc_hw::text::Table::parse(include_str!("../../vbwarioland/assets/glyphs.txt"))
                    .expect("the built-in glyph table"),
            )
        });
    }

    pub fn set_depth(&mut self, depth: f32) {
        self.depth = depth;
    }

    /// The save as `VBWarioLand.json` when the game wrote its cartridge RAM since the last call
    /// (the page stores it), written at `now` (seconds since 1970).
    pub fn save(&mut self, now: f64) -> Option<Vec<u8>> {
        // Not while going back: once it ends, when the cartridge RAM differs.
        if self.rewinding.is_some() {
            return None;
        }
        std::mem::take(&mut self.machine.sram_dirty).then(|| self.save_json(now))
    }

    /// The save as it stands, as `VBWarioLand.json` (the page's "Export").
    pub fn save_json(&mut self, now: f64) -> Vec<u8> {
        let Ok(save) = vbwlsave::Save::parse(&self.machine.sram) else {
            return Vec::new();
        };
        let e = &mut self.extra;
        // 50 frames a second.
        e.play_seconds = self.play_before + self.frames / 50;
        e.writes += 1;
        e.written = Some(vbwlsave::json::utc(now as u64));
        e.program = Some(concat!("vbwarioland-web ", env!("CARGO_PKG_VERSION")).into());
        vbwlsave::json::to_json(&save, e).into_bytes()
    }
}

/// The places TELEPORT TO offers, as JSON: `[[room, "name"], ...]`.
#[wasm_bindgen]
pub fn teleports() -> String {
    let items: Vec<String> = vbwlsave::ROOMS
        .iter()
        .map(|(room, name, _)| format!("[{room},\"{name}\"]"))
        .collect();
    format!("[{}]", items.join(","))
}

/// A save file the player gives (the JSON save, or 64 KiB of raw cartridge RAM from another
/// program), checked and made into `VBWarioLand.json`; an error says what is wrong with it.
#[wasm_bindgen]
pub fn import_save(bytes: Vec<u8>, now: f64) -> Result<Vec<u8>, JsValue> {
    let (save, mut extra) = if vbwlsave::json::is_json(&bytes) {
        let text = String::from_utf8(bytes).map_err(err)?;
        vbwlsave::json::from_json(&text).map_err(err)?
    } else {
        let s = vbwlsave::Save::parse(&bytes).map_err(err)?;
        (s, vbwlsave::json::Extra::default())
    };
    extra.written = Some(vbwlsave::json::utc(now as u64));
    Ok(vbwlsave::json::to_json(&save, &extra).into_bytes())
}
