// SPDX-License-Identifier: MIT
//! The settings file (`WarioLandVirtualBoyRecomp.cfg` in the user directory): `key = value` lines,
//! written with the defaults and explanations on the first start. Unknown keys are kept as they
//! are; the command line wins over the file.

use crate::{keypad, Aspect, Button, Options, Palette, TiltSource, View};

/// The file's name in the user directory.
pub const FILE: &str = "WarioLandVirtualBoyRecomp.cfg";

/// The file's text, `{name}` standing for each value ([`Settings::to_text`]).
const TEMPLATE: &str = "\
# Virtual Boy Wario Land, recompiled: settings. Lines are `key = value`; # starts a comment.
# Out of the box the game is improved: in the colour pack's colours, its pixels smoothed, its motion
# smooth, its digits round, its music played by instruments; one eye's picture, as the hardware
# draws it. Everything that is not the original is a choice made here or in the menu (F1, or Back
# and Start on a gamepad); switched off, it is the original.

# How the two eyes' pictures are shown: 2d (one eye, as the hardware draws it), right (the other
# eye), anaglyph (red/cyan glasses), cardboard (both side by side, for a phone in a Cardboard
# viewer), cross-eyed (both, for free viewing), or 3d (one picture whose layers move apart when you
# tilt the device, a gamepad with a gyro, or move the mouse with the right button held: not the
# original). V switches while playing.
view = {view}

# The view's shape: original (384 x 224, as the hardware shows it), 16:9, 21:9 or window (the
# window's shape as it is resized). Wider than the original, the level goes on beside the picture
# (not the original; screens without a level stay as they are, black beside them).
aspect = {aspect}

# How far the layers move at full tilt, in screen pixels per pixel of the game's parallax (layers).
depth = {depth}

# The window: its size as a multiple of 384 x 224, full screen, whole multiples only.
scale = {scale}
fullscreen = {fullscreen}
integer_scale = {integer_scale}

# Sound volume, 0 to 100.
volume = {volume}

# The colours: color (the colour pack's; where it paints nothing, colours by depth and palette),
# red (the original) or gray
# (black and white). Between color and the others: at the next start.
palette = {palette}

# What tilts the layers: auto (gyros and the mouse), gyro, mouse, or off.
tilt = {tilt}

# Show pictures in step with the display (no tearing). false: one picture per game frame, at once.
vsync = {vsync}

# On-screen buttons for touch screens, shown with the first touch: true, or false for none.
touch = {touch}

# Fast forward while the fast-forward key (Tab) or the right trigger is held (not the original).
fast_forward = {fast_forward}

# Rewind: while the rewind key (R), a gamepad's left trigger or the on-screen button in the top left
# corner is held, the game goes back a frame each frame (some two minutes at most, 32 MiB of memory;
# not the original).
rewind = {rewind}

# Rumble when Wario is hurt or bumps into something hard, or a block breaks: a gamepad's motors,
# else the phone's vibration (not the original).
rumble = {rumble}

# The settings menu over the game (F1, or Back and Start on a gamepad).
menu = {menu}

# The game's frames a second and the display's rate in the top left corner (and where the frames'
# time goes, into the log).
show_fps = {show_fps}

# Threads that draw the layers and their colours: 0 as many as the machine has cores (three at most),
# 1 one (at the next start).
threads = {threads}

# The pixels enlarged smoothly (OmniScale: edges and curves drawn through them); false: as squares,
# the original.
smooth = {smooth}

# Motion drawn between the game's frames (50 a second): scrolling and figures move smoothly at any
# display rate, a frame behind; false: each frame as it is, the original.
interpolate = {interpolate}

# The digits of the status bar and of a save point's totals drawn again from an outline font
# (M PLUS Rounded 1c), as smooth as the window is large; false: the game's own, the original.
font = {font}

# The music: instruments (a SoundFont's instruments play the wave channels' notes: the first .sf2 in
# music/ here, else the one built in) or chip (the original, the VSU's waves).
music = {music}

# Pictures the game shows every other frame (a beam of light, a blinking figure): blend (half
# transparent in every frame, as they look on the Virtual Boy at 50 Hz) or original (every other
# frame, which flickers on a display at another rate).
flicker = {flicker}

# The menu's developer lines (setting the coins and the lives of the game being played).
developer = {developer}

# The keyboard. Keys by name as SDL names them (Up, X, Return, Left Shift, Keypad 8, ...); several
# keys for one button separated by commas; nothing after `=` leaves a button without a key.
# Gamepads need no setting: the d-pad and the left stick are the left pad, the right stick the
# right pad, A and B where they sit on the Virtual Boy's controller, the right trigger fast forward,
# the left trigger rewind.
{keys}";

/// The `key_` settings, what they do and their default key.
const KEYS: [(&str, Button, &str); 16] = [
    ("left_up", Button::Pad(keypad::LEFT_UP), "Up"),
    ("left_down", Button::Pad(keypad::LEFT_DOWN), "Down"),
    ("left_left", Button::Pad(keypad::LEFT_LEFT), "Left"),
    ("left_right", Button::Pad(keypad::LEFT_RIGHT), "Right"),
    ("right_up", Button::Pad(keypad::RIGHT_UP), "I"),
    ("right_down", Button::Pad(keypad::RIGHT_DOWN), "K"),
    ("right_left", Button::Pad(keypad::RIGHT_LEFT), "J"),
    ("right_right", Button::Pad(keypad::RIGHT_RIGHT), "L"),
    ("a", Button::Pad(keypad::A), "X"),
    ("b", Button::Pad(keypad::B), "Z"),
    ("l", Button::Pad(keypad::L), "Q"),
    ("r", Button::Pad(keypad::R), "W"),
    ("start", Button::Pad(keypad::START), "Return"),
    ("select", Button::Pad(keypad::SELECT), "Backspace"),
    ("fast_forward", Button::FastForward, "Tab"),
    ("rewind", Button::Rewind, "R"),
];

/// What the file says, over the defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub view: View,
    pub depth: f32,
    pub scale: u32,
    pub fullscreen: bool,
    pub integer_scale: bool,
    pub volume: u32,
    pub palette: Palette,
    pub tilt: TiltSource,
    pub vsync: bool,
    pub touch: bool,
    pub fast_forward: bool,
    pub menu: bool,
    pub show_fps: bool,
    /// Threads for the layers and their colours (0: one per core).
    pub threads: u32,
    pub smooth: bool,
    /// The game's simple text from the outline font.
    pub font: bool,
    /// Motion drawn between the game's frames.
    pub interpolate: bool,
    pub developer: bool,
    /// `music = instruments`.
    pub instruments: bool,
    /// `flicker = blend`.
    pub blend_flicker: bool,
    /// Rumble on what hits hard (the game module says when).
    pub rumble: bool,
    /// Rewind while its key, the left trigger or the on-screen button is held. Off by default:
    /// keeping the states costs memory and a little time.
    pub rewind: bool,
    /// The view's shape.
    pub aspect: Aspect,
    /// Key names and what they do (checked against SDL's names when the window opens).
    pub keys: Vec<(String, Button)>,
}

impl Settings {
    /// The original throughout: the defaults with smoothing off, the chip's music and the red
    /// (headless runs without a settings file).
    pub fn original() -> Settings {
        Settings {
            smooth: false,
            font: false,
            interpolate: false,
            instruments: false,
            blend_flicker: false,
            rumble: false,
            palette: Palette::Red,
            ..Settings::default()
        }
    }
}

impl Default for Settings {
    /// Improved, as WarioLand3Recomp's: the colour pack's colours, the pixels smoothed, smooth
    /// motion, the round font, pictures every other frame blended, the music by instruments; one
    /// eye's picture as the hardware draws it (the render modes are the player's choice), and the
    /// conveniences that do not change the game on. Every change is a setting
    /// ([`Settings::original`]: none).
    fn default() -> Settings {
        Settings {
            view: View::Left,
            depth: 1.5,
            scale: 2,
            fullscreen: false,
            integer_scale: false,
            volume: 100,
            palette: Palette::Color,
            tilt: TiltSource::Auto,
            vsync: true,
            touch: true,
            fast_forward: true,
            menu: true,
            show_fps: false,
            threads: 0,
            // The Nintendo Switch draws the layers with SDL's renderer: the pixels as they are
            // (smoothing is bilinear there), the game's own digits (no outline font there), no
            // motion between frames (it costs a margin around every picture, drawn, coloured and
            // uploaded: the Switch's cores have no time to spare).
            smooth: !cfg!(target_os = "horizon"),
            font: !cfg!(target_os = "horizon"),
            interpolate: !cfg!(target_os = "horizon"),
            developer: false,
            instruments: true,
            blend_flicker: true,
            rumble: true,
            rewind: false,
            aspect: Aspect::Original,
            keys: KEYS
                .iter()
                .map(|&(_, b, key)| (key.to_string(), b))
                .collect(),
        }
    }
}

impl Settings {
    /// The settings in `text` and the problems found (a bad line keeps the default).
    pub fn parse(text: &str) -> (Settings, Vec<String>) {
        // A file from before a setting keeps its default (the keys too).
        let mut s = Settings::default();
        let mut problems = Vec::new();
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                problems.push(format!("line {}: no `=`", n + 1));
                continue;
            };
            let (k, v) = (k.trim(), v.trim());
            let bad = |what: &str| format!("line {}: {k} = {v:?}: {what}", n + 1);
            let flag = |v: &str| match v {
                "true" | "on" | "yes" => Some(true),
                "false" | "off" | "no" => Some(false),
                _ => None,
            };
            let ok = match k {
                "view" => View::from_name(v).map(|x| s.view = x).ok_or("a view name"),
                "aspect" => Aspect::from_name(v)
                    .map(|a| s.aspect = a)
                    .ok_or("original, 16:9, 21:9 or window"),
                "depth" => v
                    .parse()
                    .ok()
                    .filter(|d: &f32| (0.0..=10.0).contains(d))
                    .map(|d| s.depth = d)
                    .ok_or("0 to 10"),
                "scale" => v
                    .parse()
                    .ok()
                    .filter(|d: &u32| (1..=10).contains(d))
                    .map(|d| s.scale = d)
                    .ok_or("1 to 10"),
                "fullscreen" => flag(v).map(|b| s.fullscreen = b).ok_or("true or false"),
                "integer_scale" => flag(v).map(|b| s.integer_scale = b).ok_or("true or false"),
                "volume" => v
                    .parse()
                    .ok()
                    .filter(|d: &u32| *d <= 100)
                    .map(|d| s.volume = d)
                    .ok_or("0 to 100"),
                "palette" => Palette::from_name(v)
                    .map(|p| s.palette = p)
                    .ok_or("color, red or gray"),
                // Settings files of before: colour on or off.
                "color" => flag(v)
                    .map(|b| s.palette = if b { Palette::Color } else { Palette::Red })
                    .ok_or("true or false"),
                "tilt" => TiltSource::from_name(v)
                    .map(|t| s.tilt = t)
                    .ok_or("auto, gyro, mouse or off"),
                "vsync" => flag(v).map(|b| s.vsync = b).ok_or("true or false"),
                "touch" => flag(v).map(|b| s.touch = b).ok_or("true or false"),
                "fast_forward" => flag(v).map(|b| s.fast_forward = b).ok_or("true or false"),
                "rewind" => flag(v).map(|b| s.rewind = b).ok_or("true or false"),
                "rumble" => flag(v).map(|b| s.rumble = b).ok_or("true or false"),
                "menu" => flag(v).map(|b| s.menu = b).ok_or("true or false"),
                "show_fps" => flag(v).map(|b| s.show_fps = b).ok_or("true or false"),
                "threads" => v
                    .parse()
                    .ok()
                    .filter(|n: &u32| *n <= 16)
                    .map(|n| s.threads = n)
                    .ok_or("0 to 16"),
                "smooth" => flag(v).map(|b| s.smooth = b).ok_or("true or false"),
                "font" => flag(v).map(|b| s.font = b).ok_or("true or false"),
                "interpolate" => flag(v).map(|b| s.interpolate = b).ok_or("true or false"),
                "developer" => flag(v).map(|b| s.developer = b).ok_or("true or false"),
                "music" => match v {
                    "chip" | "instruments" => {
                        s.instruments = v == "instruments";
                        Ok(())
                    }
                    _ => Err("chip or instruments"),
                },
                "flicker" => match v {
                    "blend" | "original" => {
                        s.blend_flicker = v == "blend";
                        Ok(())
                    }
                    _ => Err("blend or original"),
                },
                _ => match k
                    .strip_prefix("key_")
                    .and_then(|name| KEYS.iter().find(|(n, ..)| *n == name))
                {
                    Some(&(_, button, _)) => {
                        // A later line for the same button replaces an earlier one.
                        s.keys.retain(|&(_, b)| b != button);
                        s.keys.extend(
                            v.split(',')
                                .map(str::trim)
                                .filter(|n| !n.is_empty())
                                .map(|n| (n.to_string(), button)),
                        );
                        Ok(())
                    }
                    None => Ok(()),
                },
            };
            if let Err(what) = ok {
                problems.push(bad(what));
            }
        }
        (s, problems)
    }

    /// The settings from the user directory's file, written with the defaults when missing.
    pub fn load(dir: &std::path::Path) -> Settings {
        let path = dir.join(FILE);
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let (s, problems) = Settings::parse(&text);
                for p in problems {
                    eprintln!("{}: {p}", path.display());
                }
                s
            }
            Err(_) => {
                let s = Settings::default();
                let _ = s.save(dir);
                s
            }
        }
    }

    /// The file's text for these settings (explanations included).
    pub fn to_text(&self) -> String {
        let b = |x: bool| if x { "true" } else { "false" };
        let mut keys = String::new();
        for (name, button, _) in KEYS {
            let names: Vec<&str> = self
                .keys
                .iter()
                .filter(|(_, b)| *b == button)
                .map(|(n, _)| n.as_str())
                .collect();
            keys.push_str(&format!("key_{name} = {}\n", names.join(", ")));
        }
        TEMPLATE
            .replace("{view}", self.view.name())
            .replace("{aspect}", self.aspect.name())
            .replace("{depth}", &self.depth.to_string())
            .replace("{scale}", &self.scale.to_string())
            .replace("{fullscreen}", b(self.fullscreen))
            .replace("{integer_scale}", b(self.integer_scale))
            .replace("{volume}", &self.volume.to_string())
            .replace("{palette}", self.palette.name())
            .replace("{tilt}", self.tilt.name())
            .replace("{vsync}", b(self.vsync))
            .replace("{touch}", b(self.touch))
            .replace("{fast_forward}", b(self.fast_forward))
            .replace("{rewind}", b(self.rewind))
            .replace("{rumble}", b(self.rumble))
            .replace("{menu}", b(self.menu))
            .replace("{show_fps}", b(self.show_fps))
            .replace("{threads}", &self.threads.to_string())
            .replace("{smooth}", b(self.smooth))
            .replace("{font}", b(self.font))
            .replace("{interpolate}", b(self.interpolate))
            .replace("{developer}", b(self.developer))
            .replace(
                "{music}",
                if self.instruments {
                    "instruments"
                } else {
                    "chip"
                },
            )
            .replace(
                "{flicker}",
                if self.blend_flicker {
                    "blend"
                } else {
                    "original"
                },
            )
            .replace("{keys}", &keys)
    }

    /// Writes the file into the user directory.
    pub fn save(&self, dir: &std::path::Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(FILE), self.to_text())
    }

    /// The window's options from these settings.
    pub fn apply(&self, o: &mut Options) {
        o.view = self.view;
        o.depth = self.depth;
        o.scale = self.scale;
        o.fullscreen = self.fullscreen;
        o.integer_scale = self.integer_scale;
        o.volume = self.volume;
        o.tilt = self.tilt;
        o.vsync = self.vsync;
        o.touch = self.touch;
        o.fast_forward = self.fast_forward;
        o.menu = self.menu;
        o.show_fps = self.show_fps;
        o.smooth = self.smooth;
        o.font = self.font;
        o.interpolate = self.interpolate;
        o.palette = self.palette;
        o.instruments = self.instruments;
        o.blend_flicker = self.blend_flicker;
        o.rumble = self.rumble;
        o.rewind = self.rewind;
        o.aspect = self.aspect;
        o.keys = self.keys.clone();
        o.settings = Some(self.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_original_and_round_trip() {
        let d = Settings::default();
        let text = d.to_text();
        let (s, problems) = Settings::parse(&text);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(s, d, "the written file reads back the same");
        for (name, _, key) in KEYS {
            assert!(text.contains(&format!("\nkey_{name} = {key}\n")), "{name}");
        }
        assert_eq!(s.view, View::Left);
        assert_eq!(s.palette, Palette::Color);
        assert!(s.fast_forward && s.menu);
        assert!(
            s.smooth && s.font && s.interpolate && s.instruments && s.blend_flicker,
            "improved by default"
        );
        let o = Settings::original();
        assert!(!o.smooth && !o.instruments && o.palette == Palette::Red && o.view == View::Left);
        assert!(!o.blend_flicker && !o.rumble && !o.rewind && !o.font && !o.interpolate);
        assert!(s.rumble && !s.rewind, "rumble on, rewind off by default");
        assert!(Settings::parse("rewind = on\n").0.rewind);
        assert_eq!(
            s.aspect,
            Aspect::Original,
            "the original's shape by default"
        );
        assert_eq!(
            Settings::parse("aspect = 21:9\n").0.aspect,
            Aspect::Wide21x9
        );
        assert_eq!(
            Settings::parse("aspect = window\n").0.aspect,
            Aspect::Window
        );
        assert!(!Settings::parse("rumble = off\n").0.rumble);
        assert!(!Settings::parse("flicker = original\n").0.blend_flicker);
        assert_eq!(
            Settings::parse("color = false\n").0.palette,
            Palette::Red,
            "the old key"
        );
        assert_eq!(
            Settings::parse("view = layers\n").0.view,
            View::Layers,
            "the old name"
        );
        // Changed values round-trip too.
        let mut c = d.clone();
        c.view = View::Layers;
        c.palette = Palette::Gray;
        c.depth = 2.5;
        c.keys.push(("Space".into(), Button::Pad(keypad::A)));
        let mut back = Settings::parse(&c.to_text()).0;
        // The file lists keys by button: the same keys, perhaps in another order.
        let order = |k: &mut Vec<(String, Button)>| k.sort_by(|a, b| a.0.cmp(&b.0));
        order(&mut back.keys);
        order(&mut c.keys);
        assert_eq!(back, c);
    }

    #[test]
    fn keys_tilt_and_vsync() {
        let (s, p) = Settings::parse(
            "tilt = mouse\nvsync = off\nkey_a = Space, Left Shift\nkey_b =\nkey_x = Y\n",
        );
        assert!(p.is_empty(), "{p:?}");
        assert_eq!(s.tilt, TiltSource::Mouse);
        assert!(!s.vsync);
        let a: Vec<_> = s
            .keys
            .iter()
            .filter(|k| k.1 == Button::Pad(keypad::A))
            .collect();
        assert_eq!(a.len(), 2);
        assert_eq!(a[1].0, "Left Shift");
        // `key_b =` with nothing: B has no key; the other buttons are not touched by the file.
        assert!(s.keys.iter().all(|k| k.1 != Button::Pad(keypad::B)));
        assert_eq!(Settings::parse("key_b =\n").0.keys.len(), KEYS.len() - 1);
        // A file without key lines keeps the default keys.
        assert_eq!(Settings::parse("").0.keys, Settings::default().keys);
    }

    #[test]
    fn values_and_problems() {
        let (s, p) =
            Settings::parse("view = anaglyph\ndepth = 3\nvolume = 400\nnonsense\nfuture = 1\n");
        assert_eq!(s.view, View::Anaglyph);
        assert_eq!(s.depth, 3.0);
        assert_eq!(s.volume, 100);
        assert_eq!(p.len(), 2, "{p:?}");
    }
}
