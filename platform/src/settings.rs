// SPDX-License-Identifier: MIT
//! The settings file (`WarioLandVirtualBoyRecomp.cfg` in the user directory): `key = value` lines,
//! written with the defaults and explanations on the first start. Unknown keys are kept as they
//! are; the command line wins over the file.

use crate::{Options, View};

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
";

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
                _ => Ok(()),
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_parse_cleanly() {
        let (s, problems) = Settings::parse(DEFAULTS);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(s.view, View::Layers);
        assert_eq!(s.scale, 2);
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
