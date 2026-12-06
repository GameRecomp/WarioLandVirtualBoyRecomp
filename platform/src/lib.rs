// SPDX-License-Identifier: MIT
//! The host, behind a small API that names no SDL type (docs/ARCHITECTURE.md, "Platform").
//!
//! SDL3 does input and output only: the window, events, keyboard, gamepads (and their gyros),
//! touch, the device's sensors, sound and the user directory. The picture is drawn by
//! `rc-render` with wgpu, on a surface made from SDL's window (docs/PLAN.md, decision log).
//!
//! The runtime calls [`Host::frame`] once per emulated frame, from inside the guest's frame: it
//! hands over the layers, gets the buttons back and is paced there. Backends: `sdl` (the window,
//! natively on every system) and [`null`] (no window: scripted runs, tests, benchmarks). In the
//! browser there is no SDL: `web/player.js` is the host there.

#[cfg(all(
    feature = "sdl",
    not(any(target_family = "wasm", target_os = "horizon"))
))]
mod handles;
#[cfg(target_os = "horizon")]
pub mod horizon;
#[cfg(all(feature = "sdl", not(target_family = "wasm")))]
mod screen;
#[cfg(all(feature = "sdl", not(target_family = "wasm")))]
pub mod sdl;

#[cfg(all(
    feature = "sdl",
    not(any(target_family = "wasm", target_os = "horizon"))
))]
pub mod offscreen;

pub mod bundle;
pub mod icon;
pub mod menu;
#[cfg(feature = "music")]
pub mod music;
pub mod null;
pub mod png;
pub mod settings;
pub mod tilt;
pub mod touch;

pub use rc_hw::keypad;
pub use rc_hw::scene::Scene;
pub use rc_render::View;

/// What the host reports after a frame.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Input {
    /// Held buttons ([`keypad`] bits).
    pub keys: u16,
    /// The player closed the window (or the scripted run is over).
    pub quit: bool,
    /// Held: run as fast as possible.
    pub fast_forward: bool,
    /// Held: the game goes back, a frame each frame (with the setting `rewind`).
    pub rewind: bool,
    /// The developer menu asked to change the running game (the game module does it).
    pub edit: Option<DevEdit>,
    /// The shape (width over height) of the view the window wants ([`Aspect`]); none: the
    /// screen's.
    pub aspect: Option<f32>,
    /// The game's simple text drawn from the outline font (`font`).
    pub font: bool,
    /// Motion drawn between the game's frames (`interpolate`): the game module asks the VIP for
    /// it.
    pub interpolate: bool,
    /// The eyes the view shows (`rc_hw::scene::eyes`; 0: both): the VIP draws only those.
    pub eyes: u8,
}

/// A change to the running game from the developer menu, made at once and kept in the save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DevEdit {
    /// The coin total (0–99 999).
    Coins(u32),
    /// The lives (0–99).
    Lives(u16),
    /// Into a room the game offers ([`Options::teleports`]): the game module starts the console
    /// again there.
    Teleport(u32),
}

/// How the window starts.
#[derive(Debug, Clone)]
pub struct Options {
    pub title: String,
    /// The window's size as a multiple of 384 × 224.
    pub scale: u32,
    pub fullscreen: bool,
    pub integer_scale: bool,
    pub view: View,
    /// Screen pixels a layer moves per pixel of parallax at full tilt ([`View::Layers`]).
    pub depth: f32,
    /// Sound volume, 0 to 100.
    pub volume: u32,
    /// The keyboard: a key's name (as SDL names keys: `Up`, `X`, `Return`, `Left Shift`) and what
    /// it does.
    pub keys: Vec<(String, Button)>,
    /// What tilts the layers.
    pub tilt: TiltSource,
    /// Present in step with the display (no tearing); off: one picture per game frame, at once.
    pub vsync: bool,
    /// On-screen buttons, shown with the first touch.
    pub touch: bool,
    /// Fast forward while its key or the right trigger is held.
    pub fast_forward: bool,
    /// The settings menu (F1, Back and Start).
    pub menu: bool,
    /// The game's frames a second and the display's rate in the top left corner.
    pub show_fps: bool,
    /// The places the developer menu's TELEPORT TO offers (the game's: a number and a name).
    pub teleports: Vec<(u32, String)>,
    /// The pixels enlarged by OmniScale rather than as squares.
    pub smooth: bool,
    /// The game's simple text from the outline font (`font`).
    pub font: bool,
    /// Motion drawn between the game's frames (`interpolate`).
    pub interpolate: bool,
    /// The colours ([`Palette`]); gray is the renderer's, colour the pack's.
    pub palette: Palette,
    /// The music played by a SoundFont's instruments (`music = instruments`).
    pub instruments: bool,
    /// Pictures shown every other frame drawn half transparent (`flicker = blend`).
    pub blend_flicker: bool,
    /// Rumble when something in the game hits hard (`rumble`).
    pub rumble: bool,
    /// The view's shape (`aspect`).
    pub aspect: Aspect,
    /// The game goes back while the rewind key, the left trigger or the on-screen button is held
    /// (`rewind`).
    pub rewind: bool,
    /// The settings as read, for the menu to change and save (none: the menu changes nothing on
    /// disk).
    pub settings: Option<settings::Settings>,
}

/// What a key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Holds these [`keypad`] bits.
    Pad(u16),
    /// Held: run as fast as possible.
    FastForward,
    /// Held: the game goes back (with the setting `rewind`).
    Rewind,
}

/// The picture's colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Palette {
    /// The colour pack's colours (red where there is no pack).
    #[default]
    Color,
    /// The Virtual Boy's red: the original.
    Red,
    /// Black and white: the red's shades as grey.
    Gray,
}

impl Palette {
    pub const ALL: [Palette; 3] = [Palette::Color, Palette::Red, Palette::Gray];

    pub fn name(self) -> &'static str {
        match self {
            Palette::Color => "color",
            Palette::Red => "red",
            Palette::Gray => "gray",
        }
    }

    pub fn from_name(s: &str) -> Option<Palette> {
        Palette::ALL
            .into_iter()
            .find(|p| p.name() == s || (s == "grey" && *p == Palette::Gray))
    }

    /// Whether the colour pack is loaded for it (the VIP's colours: the next start).
    pub fn wants_pack(self) -> bool {
        self == Palette::Color
    }
}

/// The view's shape (`aspect`): the screen's, or wider with the level around the picture
/// (docs/RENDERING.md, "Wider views"; not the original).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Aspect {
    /// 384 × 224, as the hardware shows it.
    #[default]
    Original,
    Wide16x9,
    Wide21x9,
    /// The window's shape, as it is resized.
    Window,
}

impl Aspect {
    pub const ALL: [Aspect; 4] = [
        Aspect::Original,
        Aspect::Wide16x9,
        Aspect::Wide21x9,
        Aspect::Window,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Aspect::Original => "original",
            Aspect::Wide16x9 => "16:9",
            Aspect::Wide21x9 => "21:9",
            Aspect::Window => "window",
        }
    }

    pub fn from_name(s: &str) -> Option<Aspect> {
        Aspect::ALL.into_iter().find(|a| a.name() == s)
    }

    /// The view's width over its height, for a window (or page) of `size` pixels; none for the
    /// screen's own shape.
    pub fn ratio(self, size: Option<(u32, u32)>) -> Option<f32> {
        match self {
            Aspect::Original => None,
            Aspect::Wide16x9 => Some(16.0 / 9.0),
            Aspect::Wide21x9 => Some(21.0 / 9.0),
            Aspect::Window => size
                .filter(|&(w, h)| w > 0 && h > 0)
                .map(|(w, h)| w as f32 / h as f32),
        }
    }
}

/// What tilts the layers in [`View::Layers`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TiltSource {
    /// The device's gyros, the gamepads' gyros and the mouse (right button held).
    Auto,
    /// The device's and the gamepads' gyros only.
    Gyro,
    /// The mouse only.
    Mouse,
    /// Nothing: the layers stay in place.
    Off,
}

impl TiltSource {
    pub const ALL: [TiltSource; 4] = [
        TiltSource::Auto,
        TiltSource::Gyro,
        TiltSource::Mouse,
        TiltSource::Off,
    ];

    pub fn name(self) -> &'static str {
        match self {
            TiltSource::Auto => "auto",
            TiltSource::Gyro => "gyro",
            TiltSource::Mouse => "mouse",
            TiltSource::Off => "off",
        }
    }

    pub fn from_name(name: &str) -> Option<TiltSource> {
        Some(match name {
            "auto" => TiltSource::Auto,
            "gyro" => TiltSource::Gyro,
            "mouse" => TiltSource::Mouse,
            "off" => TiltSource::Off,
            _ => return None,
        })
    }

    pub fn gyro(self) -> bool {
        matches!(self, TiltSource::Auto | TiltSource::Gyro)
    }

    pub fn mouse(self) -> bool {
        matches!(self, TiltSource::Auto | TiltSource::Mouse)
    }
}

impl Default for Options {
    fn default() -> Options {
        Options {
            title: "Virtual Boy Wario Land".into(),
            scale: 2,
            fullscreen: false,
            integer_scale: false,
            view: View::Left,
            depth: 1.5,
            volume: 100,
            keys: settings::Settings::default().keys,
            tilt: TiltSource::Auto,
            vsync: true,
            touch: true,
            fast_forward: true,
            menu: true,
            show_fps: false,
            teleports: Vec::new(),
            smooth: false,
            font: false,
            interpolate: false,
            palette: Palette::Red,
            instruments: false,
            blend_flicker: false,
            rumble: false,
            rewind: false,
            aspect: Aspect::Original,
            settings: None,
        }
    }
}

/// A host the runtime drives.
pub trait Host {
    /// A finished frame as layers: show it, pace to the Virtual Boy's frame rate and return the
    /// input as it is now.
    fn frame(&mut self, scene: &Scene) -> Input;

    /// Stereo samples (interleaved, at [`AUDIO_RATE`]) the VSU produced since the last call.
    fn audio(&mut self, _samples: &[i16]) {}

    /// Something in the game hit hard (the game module says what): rumble, when the setting is
    /// on and there is something to rumble with.
    fn rumble(&mut self, _rumble: Rumble) {}
}

/// A rumble: the strength of the low (heavy) and the high (light) motor, 0 to 1, for `ms`
/// milliseconds. A phone's single vibrator takes the stronger of the two.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rumble {
    pub low: f32,
    pub high: f32,
    pub ms: u32,
}

impl Rumble {
    /// The strongest of both: two rumbles in one frame become one.
    pub fn max(self, o: Rumble) -> Rumble {
        Rumble {
            low: self.low.max(o.low),
            high: self.high.max(o.high),
            ms: self.ms.max(o.ms),
        }
    }
}

/// The window when it can be opened, else the null backend.
pub fn open(options: &Options, headless: bool) -> Result<Box<dyn Host>, String> {
    #[cfg(all(feature = "sdl", not(target_family = "wasm")))]
    if !headless {
        return Ok(Box::new(sdl::Window::open(options)?));
    }
    let _ = (options, headless);
    Ok(Box::new(null::Null::default()))
}

/// The sample rate of [`Host::audio`]: the VSU's own (SDL converts to the device's).
pub const AUDIO_RATE: u32 = rc_hw::vsu::RATE;

/// Time between two frames: the display runs at about 50 Hz **(open: the exact rate,
/// docs/RESEARCH.md)**.
pub const FRAME_NANOS: u64 = 20_000_000;

/// A file's bytes. On Android a relative path is read from the APK's assets (through SDL, which
/// knows them). A file beside the program (`data/code-….bin`, the dump, …) is first looked for
/// inside it, where a Windows package carries everything ([`bundle`]). Everywhere else this is
/// `std::fs::read`.
pub fn read_file(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    #[cfg(all(feature = "sdl", target_os = "android"))]
    if path.is_relative() {
        return sdl::load_asset(path);
    }
    if let Some(b) = bundled(path) {
        return Ok(b);
    }
    std::fs::read(path)
}

/// `path` among the files appended to the running program (its name below the program's
/// folder, as `data/VBWarioLand.vb`).
fn bundled(path: &std::path::Path) -> Option<Vec<u8>> {
    let exe = std::env::current_exe().ok()?;
    let rel = path.strip_prefix(exe.parent()?).ok()?;
    let name: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    bundle::file_in(&exe, &name.join("/"))
}

/// Where the program keeps saves and settings: `$RC_USER_DIR`, else the system's per-user
/// directory for applications (SDL's preference path; on the Switch
/// `sdmc:/switch/WarioLandVirtualBoyRecomp`), else `user/` here.
pub fn user_dir() -> std::path::PathBuf {
    if let Some(d) = std::env::var_os("RC_USER_DIR") {
        return d.into();
    }
    #[cfg(target_os = "horizon")]
    {
        horizon::user_dir()
    }
    #[cfg(not(target_os = "horizon"))]
    {
        #[cfg(all(feature = "sdl", not(target_family = "wasm")))]
        if let Some(d) = sdl::user_dir() {
            return d;
        }
        std::path::PathBuf::from("user")
    }
}
