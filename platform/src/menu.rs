// SPDX-License-Identifier: MIT
//! The settings menu drawn over the game (F1, or Back and Start on a gamepad): the settings of
//! `WarioLandVirtualBoyRecomp.cfg` with their values, changed with the arrows or the d-pad and
//! saved to the file. The game waits while it is open. No SDL here: the window feeds it presses
//! and draws the picture it makes over the game's place (`rc_render::Renderer::draw_image`).
//! Taken over from WarioLand3Recomp (MIT, the same toolchain), with this game's settings.
//!
//! The letters are a 5 × 7 pixel font of our own, capitals, digits and a few signs.

use crate::settings::Settings;
use crate::{Palette, TiltSource, View};

/// The menu's picture: the Virtual Boy picture's proportions, small enough for the font to read.
pub const W: usize = 224;
pub const H: usize = 131;

/// Lines in sight at once, from row `FIRST_Y` on, 9 rows each: the menu scrolls past them.
pub const SHOWN: usize = 13;
const FIRST_Y: usize = 13;
const LINE: usize = 9;

/// What a change asks of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Nothing beyond the new value (the window takes it at once).
    Live,
    /// The window's size or full screen: the window applies it.
    Window,
    /// Takes effect at the next start (the colour pack).
    Restart,
}

/// A line of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Scale,
    Fullscreen,
    IntegerScale,
    Smooth,
    Font,
    Interpolate,
    Vsync,
    View,
    Aspect,
    Depth,
    Tilt,
    Color,
    Volume,
    Music,
    Flicker,
    Touch,
    Rumble,
    FastForward,
    Rewind,
    ShowFps,
    Developer,
    /// The developer lines (shown with `developer`): a value chosen, set by confirming.
    DevCoins,
    DevLives,
    DevTeleport,
    Save,
    Close,
}

pub const ITEMS: [Item; 26] = [
    Item::Scale,
    Item::Fullscreen,
    Item::IntegerScale,
    Item::Smooth,
    Item::Font,
    Item::Interpolate,
    Item::Vsync,
    Item::View,
    Item::Aspect,
    Item::Depth,
    Item::Tilt,
    Item::Color,
    Item::Volume,
    Item::Music,
    Item::Flicker,
    Item::Touch,
    Item::Rumble,
    Item::FastForward,
    Item::Rewind,
    Item::ShowFps,
    Item::Developer,
    Item::DevCoins,
    Item::DevLives,
    Item::DevTeleport,
    Item::Save,
    Item::Close,
];

/// A press the menu reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
}

/// What the window does after a press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Changed(Effect),
    /// Close, after saving the settings when asked.
    Close {
        save: bool,
    },
    /// A developer change to the running game; the menu stays open.
    Edit(crate::DevEdit),
}

/// The menu's state: the line chosen, the settings as changed so far.
#[derive(Debug, Clone)]
pub struct Menu {
    pub at: usize,
    /// The developer lines' values, set by confirming them.
    pub coins: u32,
    pub lives: u16,
    /// TELEPORT TO's places (the game's) and the one chosen.
    pub targets: Vec<(u32, String)>,
    pub target: usize,
    /// The first line shown: the menu scrolls when it has more lines than fit.
    pub top: usize,
    pub settings: Settings,
    /// A change waits for the next start.
    pub restart: bool,
}

fn cycle<T: PartialEq + Copy>(list: &[T], now: T, step: i32) -> T {
    let i = list.iter().position(|&x| x == now).unwrap_or(0) as i32;
    list[(i + step).rem_euclid(list.len() as i32) as usize]
}

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Item::Scale => "WINDOW SIZE",
            Item::Fullscreen => "FULL SCREEN",
            Item::IntegerScale => "WHOLE PIXELS",
            Item::Smooth => "SMOOTH PIXELS",
            Item::Font => "ROUND FONT",
            Item::Interpolate => "SMOOTH MOTION",
            Item::Vsync => "VSYNC",
            Item::View => "VIEW",
            Item::Aspect => "ASPECT",
            Item::Depth => "DEPTH (LAYERS)",
            Item::Tilt => "TILT BY",
            Item::Color => "COLOURS *",
            Item::Volume => "VOLUME",
            Item::Music => "MUSIC *",
            Item::Flicker => "FLICKER *",
            Item::Touch => "TOUCH BUTTONS",
            Item::Rumble => "RUMBLE",
            Item::FastForward => "FAST FORWARD",
            Item::Rewind => "REWIND",
            Item::ShowFps => "SHOW FPS",
            Item::Developer => "DEVELOPER",
            Item::DevCoins => "  SET COINS (A)",
            Item::DevLives => "  SET LIVES (A)",
            Item::DevTeleport => "  TELEPORT TO (A)",
            Item::Save => "SAVE AND CLOSE",
            Item::Close => "CLOSE",
        }
    }

    /// The value as shown.
    pub fn value(self, s: &Settings) -> String {
        let b = |v: bool| if v { "ON" } else { "OFF" }.to_string();
        match self {
            Item::Scale => format!("{}X", s.scale),
            Item::Fullscreen => b(s.fullscreen),
            Item::IntegerScale => b(s.integer_scale),
            Item::Smooth => b(s.smooth),
            Item::Font => b(s.font),
            Item::Interpolate => b(s.interpolate),
            Item::Vsync => b(s.vsync),
            Item::View => s.view.name().to_uppercase(),
            Item::Aspect => s.aspect.name().to_uppercase(),
            Item::Depth => format!("{:.1}", s.depth),
            Item::Tilt => s.tilt.name().to_uppercase(),
            Item::Color => s.palette.name().to_uppercase(),
            Item::Volume => format!("{}%", s.volume),
            Item::Music => if s.instruments { "INSTRUMENTS" } else { "CHIP" }.to_string(),
            Item::Flicker => if s.blend_flicker { "BLEND" } else { "ORIGINAL" }.to_string(),
            Item::Touch => b(s.touch),
            Item::Rumble => b(s.rumble),
            Item::FastForward => b(s.fast_forward),
            Item::Rewind => b(s.rewind),
            Item::ShowFps => b(s.show_fps),
            Item::Developer => b(s.developer),
            // The menu's own values (Menu::value).
            Item::DevCoins | Item::DevLives | Item::DevTeleport => String::new(),
            Item::Save | Item::Close => String::new(),
        }
    }

    /// Changes the value one step (`step` ±1); what it asks of the window.
    pub fn change(self, s: &mut Settings, step: i32) -> Option<Effect> {
        Some(match self {
            Item::Scale => {
                s.scale = (s.scale as i32 + step).clamp(1, 8) as u32;
                Effect::Window
            }
            Item::Fullscreen => {
                s.fullscreen = !s.fullscreen;
                Effect::Window
            }
            Item::IntegerScale => {
                s.integer_scale = !s.integer_scale;
                Effect::Live
            }
            Item::Smooth => {
                s.smooth = !s.smooth;
                Effect::Live
            }
            Item::Font => {
                s.font = !s.font;
                Effect::Live
            }
            Item::Interpolate => {
                s.interpolate = !s.interpolate;
                Effect::Live
            }
            Item::Vsync => {
                s.vsync = !s.vsync;
                Effect::Live
            }
            Item::View => {
                s.view = cycle(&View::ALL, s.view, step);
                Effect::Live
            }
            Item::Aspect => {
                s.aspect = cycle(&crate::Aspect::ALL, s.aspect, step);
                // A window not on the whole screen takes the view's shape.
                Effect::Window
            }
            Item::Depth => {
                s.depth = (s.depth + 0.5 * step as f32).clamp(0.0, 5.0);
                Effect::Live
            }
            Item::Tilt => {
                s.tilt = cycle(&TiltSource::ALL, s.tilt, step);
                Effect::Live
            }
            Item::Color => {
                let before = s.palette;
                s.palette = cycle(&Palette::ALL, s.palette, step);
                // The pack is loaded at the start; red and gray switch at once.
                if before.wants_pack() != s.palette.wants_pack() {
                    Effect::Restart
                } else {
                    Effect::Live
                }
            }
            Item::Music => {
                s.instruments = !s.instruments;
                Effect::Restart
            }
            Item::Flicker => {
                s.blend_flicker = !s.blend_flicker;
                Effect::Restart
            }
            Item::Volume => {
                s.volume = (s.volume as i32 + 10 * step).clamp(0, 100) as u32;
                Effect::Live
            }
            Item::Touch => {
                s.touch = !s.touch;
                Effect::Live
            }
            Item::Rumble => {
                s.rumble = !s.rumble;
                Effect::Live
            }
            Item::FastForward => {
                s.fast_forward = !s.fast_forward;
                Effect::Live
            }
            Item::Rewind => {
                s.rewind = !s.rewind;
                Effect::Live
            }
            Item::ShowFps => {
                s.show_fps = !s.show_fps;
                Effect::Live
            }
            Item::Developer => {
                s.developer = !s.developer;
                Effect::Live
            }
            Item::DevCoins | Item::DevLives | Item::DevTeleport => return None,
            Item::Save | Item::Close => return None,
        })
    }
}

impl Menu {
    pub fn new(settings: Settings) -> Menu {
        Menu {
            at: 0,
            coins: 99_999,
            lives: 99,
            targets: Vec::new(),
            target: 0,
            top: 0,
            settings,
            restart: false,
        }
    }

    /// The lines shown: the developer ones only with `developer`.
    pub fn items(&self) -> Vec<Item> {
        ITEMS
            .into_iter()
            .filter(|i| match i {
                Item::DevCoins | Item::DevLives => self.settings.developer,
                Item::DevTeleport => self.settings.developer && !self.targets.is_empty(),
                _ => true,
            })
            .collect()
    }

    /// A line's value as shown.
    pub fn value(&self, item: Item) -> String {
        match item {
            Item::DevCoins => self.coins.to_string(),
            Item::DevLives => self.lives.to_string(),
            Item::DevTeleport => self
                .targets
                .get(self.target)
                .map_or(String::new(), |t| t.1.clone()),
            _ => item.value(&self.settings),
        }
    }

    pub fn press(&mut self, p: Press) -> Outcome {
        let items = self.items();
        let n = items.len();
        self.at = self.at.min(n - 1);
        let item = items[self.at];
        // The developer lines: left and right choose the value, confirming sets it.
        match (item, p) {
            (Item::DevCoins, Press::Left | Press::Right) => {
                let step: i64 = if p == Press::Left { -1000 } else { 1000 };
                self.coins = (i64::from(self.coins) + step).clamp(0, 99_999) as u32;
                return Outcome::Stay;
            }
            (Item::DevLives, Press::Left | Press::Right) => {
                let step: i32 = if p == Press::Left { -1 } else { 1 };
                self.lives = (i32::from(self.lives) + step).clamp(0, 99) as u16;
                return Outcome::Stay;
            }
            (Item::DevTeleport, Press::Left | Press::Right) => {
                let n = self.targets.len().max(1);
                self.target = if p == Press::Left {
                    (self.target + n - 1) % n
                } else {
                    (self.target + 1) % n
                };
                return Outcome::Stay;
            }
            (Item::DevTeleport, Press::Confirm) => {
                return match self.targets.get(self.target) {
                    Some(t) => Outcome::Edit(crate::DevEdit::Teleport(t.0)),
                    None => Outcome::Stay,
                };
            }
            (Item::DevCoins, Press::Confirm) => {
                return Outcome::Edit(crate::DevEdit::Coins(self.coins))
            }
            (Item::DevLives, Press::Confirm) => {
                return Outcome::Edit(crate::DevEdit::Lives(self.lives))
            }
            _ => {}
        }
        let changed = |m: &mut Menu, step: i32| match item.change(&mut m.settings, step) {
            Some(e) => {
                m.restart |= e == Effect::Restart;
                Outcome::Changed(e)
            }
            None => Outcome::Stay,
        };
        match p {
            Press::Up => {
                self.at = (self.at + n - 1) % n;
                self.top = self.first_line();
                Outcome::Stay
            }
            Press::Down => {
                self.at = (self.at + 1) % n;
                self.top = self.first_line();
                Outcome::Stay
            }
            Press::Left => changed(self, -1),
            Press::Right => changed(self, 1),
            Press::Confirm => match item {
                Item::Save => Outcome::Close { save: true },
                Item::Close => Outcome::Close { save: false },
                _ => changed(self, 1),
            },
            Press::Back => Outcome::Close { save: false },
        }
    }

    /// The first line to show: `top`, moved as little as keeps the chosen line in sight.
    pub fn first_line(&self) -> usize {
        let most = self.items().len().saturating_sub(SHOWN);
        self.top
            .min(self.at)
            .max((self.at + 1).saturating_sub(SHOWN))
            .min(most)
    }

    /// The menu as pixels (`W` × `H`, `0xAABBGGRR`): a dark panel, the lines in sight, the
    /// chosen one marked, and a scroll bar at the right edge when not all fit.
    pub fn draw(&self) -> Vec<u32> {
        let rgba = |r: u32, g: u32, b: u32, a: u32| a << 24 | b << 16 | g << 8 | r;
        let mut px = vec![rgba(16, 8, 8, 216); W * H];
        let white = rgba(240, 240, 240, 255);
        let grey = rgba(170, 150, 150, 255);
        let red = rgba(255, 70, 60, 255);
        text(&mut px, 4, 2, "SETTINGS", red);
        let top = self.first_line();
        let items = self.items();
        for (i, item) in items.iter().enumerate().skip(top).take(SHOWN) {
            let y = FIRST_Y + (i - top) * LINE;
            let chosen = i == self.at;
            if chosen {
                for yy in y.saturating_sub(1)..(y + 8).min(H) {
                    for xx in 1..W - 1 {
                        px[yy * W + xx] = rgba(90, 24, 24, 240);
                    }
                }
                text(&mut px, 2, y, ">", red);
            }
            let colour = if chosen { white } else { grey };
            text(&mut px, 8, y, item.label(), colour);
            let v = self.value(*item);
            let x = W.saturating_sub(4 + 6 * v.len());
            text(&mut px, x, y, &v, colour);
        }
        if items.len() > SHOWN {
            // The bar's track along the lines, its thumb the part in sight.
            let (y0, h) = (FIRST_Y - 1, SHOWN * LINE);
            let thumb = h * SHOWN / items.len();
            let at = y0 + (h - thumb) * top / (items.len() - SHOWN);
            for y in y0..(y0 + h).min(H) {
                let c = if (at..at + thumb).contains(&y) {
                    grey
                } else {
                    rgba(60, 30, 30, 240)
                };
                for x in W - 2..W {
                    px[y * W + x] = c;
                }
            }
        }
        if self.restart {
            text(&mut px, W - 4 - 6 * 13, 2, "*: NEXT START", red);
        }
        px
    }
}

/// Writes `s` at (`x`, `y`): 6 pixels a letter.
pub fn text(px: &mut [u32], x: usize, y: usize, s: &str, colour: u32) {
    text_in(px, W, x, y, s, colour);
}

/// [`text`] into pixels `width` wide.
pub fn text_in(px: &mut [u32], width: usize, x: usize, y: usize, s: &str, colour: u32) {
    let height = px.len() / width;
    for (i, ch) in s.chars().enumerate() {
        let rows = glyph(ch);
        for (r, bits) in rows.iter().enumerate() {
            for c in 0..5 {
                if bits & (0x10 >> c) != 0 {
                    let (xx, yy) = (x + i * 6 + c, y + r);
                    if xx < width && yy < height {
                        px[yy * width + xx] = colour;
                    }
                }
            }
        }
    }
}

/// A letter's seven rows, five bits each (bit 4 the left column). Lower case is drawn as capitals;
/// letters the font lacks are blank.
pub fn glyph(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0e, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'B' => [0x1e, 0x11, 0x11, 0x1e, 0x11, 0x11, 0x1e],
        'C' => [0x0e, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0e],
        'D' => [0x1e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1e],
        'E' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x1f],
        'F' => [0x1f, 0x10, 0x10, 0x1e, 0x10, 0x10, 0x10],
        'G' => [0x0e, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0f],
        'H' => [0x11, 0x11, 0x11, 0x1f, 0x11, 0x11, 0x11],
        'I' => [0x0e, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0e],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0c],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1f],
        'M' => [0x11, 0x1b, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0e, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'P' => [0x1e, 0x11, 0x11, 0x1e, 0x10, 0x10, 0x10],
        'Q' => [0x0e, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0d],
        'R' => [0x1e, 0x11, 0x11, 0x1e, 0x14, 0x12, 0x11],
        'S' => [0x0f, 0x10, 0x10, 0x0e, 0x01, 0x01, 0x1e],
        'T' => [0x1f, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0e],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0a, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0a],
        'X' => [0x11, 0x11, 0x0a, 0x04, 0x0a, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0a, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1f],
        '0' => [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
        '1' => [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
        '2' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
        '3' => [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
        '4' => [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
        '5' => [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
        '6' => [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
        '7' => [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
        '9' => [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
        ':' => [0x00, 0x0c, 0x0c, 0x00, 0x0c, 0x0c, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0c, 0x0c],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x0c, 0x04, 0x08],
        '-' => [0x00, 0x00, 0x00, 0x1f, 0x00, 0x00, 0x00],
        '/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        '%' => [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
        '*' => [0x00, 0x04, 0x15, 0x0e, 0x15, 0x04, 0x00],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '+' => [0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00],
        '?' => [0x0e, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moving_and_changing() {
        let mut m = Menu::new(Settings::default());
        assert_eq!(m.press(Press::Up), Outcome::Stay);
        assert_eq!(m.items()[m.at], Item::Close, "wraps to the last line");
        m.at = m.items().iter().position(|&i| i == Item::Volume).unwrap();
        assert_eq!(m.press(Press::Left), Outcome::Changed(Effect::Live));
        assert_eq!(m.settings.volume, 90);
        m.at = m.items().iter().position(|&i| i == Item::View).unwrap();
        m.press(Press::Left);
        assert_eq!(m.settings.view, View::Layers, "left back to layers");
        assert!(!m.restart);
        m.at = m.items().iter().position(|&i| i == Item::Color).unwrap();
        assert_eq!(m.press(Press::Confirm), Outcome::Changed(Effect::Restart));
        assert!(m.settings.palette == Palette::Red && m.restart);
        assert_eq!(m.press(Press::Confirm), Outcome::Changed(Effect::Live));
        assert_eq!(m.settings.palette, Palette::Gray, "red to gray at once");
        m.at = m.items().iter().position(|&i| i == Item::Save).unwrap();
        assert_eq!(m.press(Press::Confirm), Outcome::Close { save: true });
        assert_eq!(m.press(Press::Back), Outcome::Close { save: false });
    }

    #[test]
    fn the_lines_in_sight_fit_and_scroll() {
        // The last line's seven rows of glyph end inside the panel.
        const { assert!(FIRST_Y + (SHOWN - 1) * LINE + 7 <= H) };
        let mut m = Menu::new(Settings::default());
        for _ in 0..SHOWN - 1 {
            m.press(Press::Down);
        }
        assert_eq!(m.top, 0, "the last line in sight");
        m.press(Press::Down);
        assert_eq!(m.top, 1, "one further: scrolled by one");
        m.press(Press::Up);
        assert_eq!(m.top, 1, "back up inside: stays");
        while m.items()[m.at] != Item::Close {
            m.press(Press::Down);
        }
        assert_eq!(m.top, m.items().len() - SHOWN);
        m.press(Press::Down);
        assert_eq!((m.at, m.top), (0, 0), "round to the first");
        m.press(Press::Up);
        assert_eq!(m.top, m.items().len() - SHOWN, "and to the last");
    }

    #[test]
    fn the_developer_lines_set_values_in_the_game() {
        let mut m = Menu::new(Settings::default());
        assert!(
            !m.items().contains(&Item::DevCoins),
            "hidden unless developer"
        );
        m.at = m
            .items()
            .iter()
            .position(|&i| i == Item::Developer)
            .unwrap();
        assert_eq!(m.press(Press::Confirm), Outcome::Changed(Effect::Live));
        assert!(m.items().contains(&Item::DevCoins));
        m.press(Press::Down);
        assert_eq!(m.items()[m.at], Item::DevCoins);
        m.press(Press::Left);
        m.press(Press::Left);
        assert_eq!(m.value(Item::DevCoins), "97999");
        assert_eq!(
            m.press(Press::Confirm),
            Outcome::Edit(crate::DevEdit::Coins(97_999))
        );
        m.press(Press::Down);
        m.press(Press::Left);
        assert_eq!(
            m.press(Press::Confirm),
            Outcome::Edit(crate::DevEdit::Lives(98))
        );
        // TELEPORT TO: only with places to go.
        assert!(!m.items().contains(&Item::DevTeleport));
        m.targets = vec![(31, "START".into()), (33, "SAVE POINT 1".into())];
        m.at = m
            .items()
            .iter()
            .position(|&i| i == Item::DevTeleport)
            .unwrap();
        m.press(Press::Right);
        assert_eq!(m.value(Item::DevTeleport), "SAVE POINT 1");
        assert_eq!(
            m.press(Press::Confirm),
            Outcome::Edit(crate::DevEdit::Teleport(33))
        );
        // Switched off again: the cursor stays on a line that exists.
        m.at = m
            .items()
            .iter()
            .position(|&i| i == Item::Developer)
            .unwrap();
        m.press(Press::Confirm);
        m.at = 99;
        assert_eq!(m.press(Press::Back), Outcome::Close { save: false });
    }

    #[test]
    fn every_value_round_trips_through_the_file() {
        let mut m = Menu::new(Settings::default());
        for item in ITEMS {
            item.change(&mut m.settings, 1);
        }
        let (back, problems) = Settings::parse(&m.settings.to_text());
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(back, m.settings);
        // Every line fits the picture.
        for item in ITEMS {
            let n = item.label().len() + 2 + item.value(&m.settings).len();
            assert!(8 + 6 * n <= W, "{item:?}");
        }
        assert_eq!(m.draw().len(), W * H);
    }
}
