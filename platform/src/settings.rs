// SPDX-License-Identifier: MIT
//! The settings file (`WarioLandVirtualBoyRecomp.cfg` in the user directory): `key = value` lines,
//! written with the defaults and explanations on the first start. Unknown keys are kept as they
//! are; the command line wins over the file.

use crate::{keypad, Button, Options, TiltSource, View};

/// The file's name in the user directory.
pub const FILE: &str = "WarioLandVirtualBoyRecomp.cfg";

const DEFAULTS: &str = "\
# Virtual Boy Wario Land, recompiled: settings. Lines are `key = value`; # starts a comment.

# How the two eyes' pictures are shown: layers (one picture whose layers move apart when you tilt
# the device, a gamepad with a gyro, or move the mouse with the right button held), left, right,
# anaglyph (red/cyan glasses), side-by-side, cross-eyed. V switches while playing.
view = layers

# How far the layers move at full tilt, in screen pixels per pixel of the game's parallax.
depth = 1.5

# The window: its size as a multiple of 384 x 224, full screen, whole multiples only.
scale = 2
fullscreen = false
integer_scale = false

# Sound volume, 0 to 100.
volume = 100

# Colour from the colour pack (when it is there): true, or false for the original red.
color = true

# What tilts the layers: auto (gyros and the mouse), gyro, mouse, or off.
tilt = auto

# Show pictures in step with the display (no tearing). false: one picture per game frame, at once.
vsync = true

# On-screen buttons for touch screens, shown with the first touch: true, or false for none.
touch = true

# The keyboard. Keys by name as SDL names them (Up, X, Return, Left Shift, Keypad 8, ...); several
# keys for one button separated by commas; nothing after `=` leaves a button without a key.
# Gamepads need no setting: the d-pad and the left stick are the left pad, the right stick the
# right pad, A and B where they sit on the Virtual Boy's controller, the right trigger fast forward.
key_left_up = Up
key_left_down = Down
key_left_left = Left
key_left_right = Right
key_right_up = I
key_right_down = K
key_right_left = J
key_right_right = L
key_a = X
key_b = Z
key_l = Q
key_r = W
key_start = Return
key_select = Backspace
key_fast_forward = Tab
";

/// The `key_` settings, what they do and their default key.
const KEYS: [(&str, Button, &str); 15] = [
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
    pub color: bool,
    pub tilt: TiltSource,
    pub vsync: bool,
    pub touch: bool,
    /// Key names and what they do (checked against SDL's names when the window opens).
    pub keys: Vec<(String, Button)>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings::parse(DEFAULTS).0
    }
}

impl Settings {
    /// The settings in `text` and the problems found (a bad line keeps the default).
    pub fn parse(text: &str) -> (Settings, Vec<String>) {
        let mut s = Settings {
            view: View::Layers,
            depth: 1.5,
            scale: 2,
            fullscreen: false,
            integer_scale: false,
            volume: 100,
            color: true,
            tilt: TiltSource::Auto,
            vsync: true,
            touch: true,
            // A file from before the key settings keeps the default keys.
            keys: KEYS
                .iter()
                .map(|&(_, b, key)| (key.to_string(), b))
                .collect(),
        };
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
                "color" => flag(v).map(|b| s.color = b).ok_or("true or false"),
                "tilt" => TiltSource::from_name(v)
                    .map(|t| s.tilt = t)
                    .ok_or("auto, gyro, mouse or off"),
                "vsync" => flag(v).map(|b| s.vsync = b).ok_or("true or false"),
                "touch" => flag(v).map(|b| s.touch = b).ok_or("true or false"),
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
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(&path, DEFAULTS);
                Settings::default()
            }
        }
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
        o.keys = self.keys.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_parse_cleanly() {
        let (s, problems) = Settings::parse(DEFAULTS);
        assert!(problems.is_empty(), "{problems:?}");
        // The file's text says what the table says.
        for (name, _, key) in KEYS {
            assert!(
                DEFAULTS.contains(&format!("\nkey_{name} = {key}\n")),
                "{name}"
            );
        }
        assert_eq!(s.view, View::Layers);
        assert_eq!(s.scale, 2);
        assert_eq!(s.keys.len(), KEYS.len());
        assert!(s
            .keys
            .contains(&("Return".into(), Button::Pad(keypad::START))));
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
