// SPDX-License-Identifier: MIT
//! On-screen buttons for touch screens, laid out as on the browser page (`web/style.css`): the left
//! pad at the bottom left, B and A at the bottom right, L and R at the top corners, Select and Start
//! at the bottom middle, and the settings menu's own button in the top right corner (a phone has no
//! F1). They appear with the first touch; the renderer draws them as circles over the picture
//! ([`rc_render::Circle`]). Start and Select together open the menu too, and while it is open the
//! pad works it. With the setting `rewind`, a button below L, in the top left corner, held, goes
//! back.

use crate::keypad;
use crate::menu::Press;
use rc_render::Circle;
use std::collections::BTreeMap;

/// One button: its centre and radius in window pixels and what it holds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Button {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    pub keys: u16,
}

/// The left pad's directions, up, left, right, down (the order of the page's buttons).
const PAD: [u16; 4] = [
    keypad::LEFT_UP,
    keypad::LEFT_LEFT,
    keypad::LEFT_RIGHT,
    keypad::LEFT_DOWN,
];

/// The buttons for a window of `w` × `h` pixels. The unit is about the page's `em` on a phone:
/// a 25th of the shorter side.
pub fn layout(w: f32, h: f32) -> Vec<Button> {
    let u = w.min(h) / 25.0;
    let r = 1.6 * u;
    let b = |x: f32, y: f32, keys: u16| Button { x, y, r, keys };
    // The pad: a 10-unit box 1.5 units from the bottom left corner.
    let (px, py) = (1.5 * u, h - 11.5 * u);
    // B and A: an 8 × 6 box 1.5 units from the right, 2.5 from the bottom.
    let (ax, ay) = (w - 9.5 * u, h - 8.5 * u);
    vec![
        b(px + 5.0 * u, py + 1.6 * u, PAD[0]),
        b(px + 1.6 * u, py + 5.0 * u, PAD[1]),
        b(px + 8.4 * u, py + 5.0 * u, PAD[2]),
        b(px + 5.0 * u, py + 8.4 * u, PAD[3]),
        b(ax + 1.6 * u, ay + 4.4 * u, keypad::B),
        b(ax + 6.4 * u, ay + 1.6 * u, keypad::A),
        b(3.1 * u, 2.6 * u, keypad::L),
        b(w - 3.1 * u, 2.6 * u, keypad::R),
        Button {
            r: u,
            ..b(w / 2.0 - 2.4 * u, h - 1.8 * u, keypad::SELECT)
        },
        Button {
            r: u,
            ..b(w / 2.0 + 2.4 * u, h - 1.8 * u, keypad::START)
        },
    ]
}

/// The settings menu's button, in the top right corner below R (as TechnoMageRecomp's pause
/// button: a phone has no F1, and iOS no back button). It holds no Virtual Boy button.
pub fn menu_button(w: f32, h: f32) -> Button {
    let u = w.min(h) / 25.0;
    Button {
        x: w - 3.1 * u,
        y: 7.0 * u,
        r: 1.2 * u,
        keys: 0,
    }
}

/// The rewind button, below L in the top left corner (with the setting `rewind`): held, the game
/// goes back. It holds no Virtual Boy button.
pub fn rewind_button(w: f32, h: f32) -> Button {
    let u = w.min(h) / 25.0;
    Button {
        x: 3.1 * u,
        y: 7.0 * u,
        r: 1.2 * u,
        keys: 0,
    }
}

/// Whether a finger at (x, y) is on button `b` (a little larger to the touch than drawn).
pub fn hits(b: &Button, x: f32, y: f32) -> bool {
    (x - b.x).hypot(y - b.y) <= b.r * 1.25
}

/// What the on-screen buttons do for the settings menu, from what they held before and now:
/// whether the menu opens or closes (Start and Select together, one of them just pressed), and
/// the presses that work it while it is open (A confirms, B goes back).
pub fn menu_presses(last: u16, now: u16, open: bool) -> (bool, Vec<Press>) {
    let new = now & !last;
    let both = keypad::START | keypad::SELECT;
    if now & both == both && new & both != 0 {
        return (true, Vec::new());
    }
    if !open {
        return (false, Vec::new());
    }
    let presses = [
        (keypad::LEFT_UP, Press::Up),
        (keypad::LEFT_DOWN, Press::Down),
        (keypad::LEFT_LEFT, Press::Left),
        (keypad::LEFT_RIGHT, Press::Right),
        (keypad::A, Press::Confirm),
        (keypad::B, Press::Back),
    ]
    .into_iter()
    .filter(|(bit, _)| new & bit != 0)
    .map(|(_, p)| p)
    .collect();
    (false, presses)
}

/// What the fingers at these window positions hold. A finger on the pad (within its box) holds
/// the direction it points to from the pad's centre, or two neighbouring ones between them; a
/// finger elsewhere holds the buttons it touches (with a little room around each).
pub fn keys(buttons: &[Button], fingers: impl Iterator<Item = [f32; 2]>) -> u16 {
    let pad: Vec<&Button> = buttons.iter().filter(|b| PAD.contains(&b.keys)).collect();
    let centre = (pad.len() == 4).then(|| {
        let n = pad.len() as f32;
        let x = pad.iter().map(|b| b.x).sum::<f32>() / n;
        let y = pad.iter().map(|b| b.y).sum::<f32>() / n;
        let reach = pad
            .iter()
            .map(|b| (b.x - x).abs().max((b.y - y).abs()) + b.r)
            .fold(0.0, f32::max);
        (x, y, reach)
    });
    let mut out = 0;
    for [fx, fy] in fingers {
        if let Some((cx, cy, reach)) = centre {
            let (dx, dy) = (fx - cx, fy - cy);
            if dx.abs().max(dy.abs()) <= reach * 1.1 {
                // A dead spot in the middle; otherwise eight sectors of 45°.
                if dx.hypot(dy) > reach * 0.2 {
                    let a = dy.atan2(dx).to_degrees(); // 0 right, 90 down
                    let near = |deg: f32| {
                        let d = (a - deg).rem_euclid(360.0);
                        d.min(360.0 - d) < 67.5
                    };
                    for (deg, bit) in [
                        (-90.0, PAD[0]),
                        (180.0, PAD[1]),
                        (0.0, PAD[2]),
                        (90.0, PAD[3]),
                    ] {
                        if near(deg) {
                            out |= bit;
                        }
                    }
                }
                continue;
            }
        }
        for b in buttons.iter().filter(|b| !PAD.contains(&b.keys)) {
            if (fx - b.x).hypot(fy - b.y) <= b.r * 1.25 {
                out |= b.keys;
            }
        }
    }
    out
}

/// The fingers on the screen and whether the buttons show.
#[derive(Debug, Default)]
pub struct Touch {
    /// By finger id: where it is, 0..1 over the window.
    fingers: BTreeMap<u64, [f32; 2]>,
    /// Set by the first touch.
    pub shown: bool,
    /// What the buttons held at the last look, and whether a finger was on the menu's button.
    last: u16,
    tap_last: bool,
}

impl Touch {
    /// A finger went down or moved (0..1 over the window).
    pub fn put(&mut self, id: u64, at: [f32; 2]) {
        self.shown = true;
        self.fingers.insert(id, at);
    }

    /// A finger went up (or the touch was cancelled).
    pub fn lift(&mut self, id: u64) {
        self.fingers.remove(&id);
    }

    /// The fingers in window pixels.
    fn positions(&self, w: f32, h: f32) -> impl Iterator<Item = [f32; 2]> + '_ {
        self.fingers.values().map(move |&[x, y]| [x * w, y * h])
    }

    /// What the fingers hold in a window of `w` × `h` pixels.
    pub fn keys(&self, w: f32, h: f32) -> u16 {
        if !self.shown {
            return 0;
        }
        keys(&layout(w, h), self.positions(w, h))
    }

    /// Whether a finger is on the rewind button (window `w` × `h`).
    pub fn rewind(&self, w: f32, h: f32) -> bool {
        let r = rewind_button(w, h);
        self.shown && self.positions(w, h).any(|[x, y]| hits(&r, x, y))
    }

    /// The menu after new touches (window `w` × `h`): whether it opens or closes (its button
    /// tapped, or Start and Select together), and the presses that work it while it is `open`.
    pub fn menu(&mut self, w: f32, h: f32, open: bool) -> (bool, Vec<Press>) {
        if !self.shown {
            return (false, Vec::new());
        }
        let now = self.keys(w, h);
        let (toggle, presses) = menu_presses(self.last, now, open);
        self.last = now;
        let m = menu_button(w, h);
        let tap = self.positions(w, h).any(|[x, y]| hits(&m, x, y));
        let tapped = tap && !self.tap_last;
        self.tap_last = tap;
        (toggle || tapped, presses)
    }

    /// The circles to draw (none until the first touch); a held button is brighter. With
    /// `menu`, the menu's button too (three rows of dots), lit while the menu is `open`; with
    /// `rewind`, the rewind button (two arrows of dots pointing left), lit while held.
    pub fn circles(&self, w: f32, h: f32, menu: bool, open: bool, rewind: bool) -> Vec<Circle> {
        if !self.shown {
            return Vec::new();
        }
        let buttons = layout(w, h);
        let held = keys(&buttons, self.positions(w, h));
        let dim = [1.0, 1.0, 1.0, 0.13];
        let lit = [1.0, 1.0, 1.0, 0.33];
        let mut out: Vec<Circle> = buttons
            .iter()
            .map(|b| Circle {
                x: b.x,
                y: b.y,
                r: b.r,
                color: if held & b.keys != 0 { lit } else { dim },
            })
            .collect();
        if menu {
            let m = menu_button(w, h);
            out.push(Circle {
                x: m.x,
                y: m.y,
                r: m.r,
                color: if open { lit } else { dim },
            });
            for row in [-0.3f32, 0.0, 0.3] {
                for k in 0..7 {
                    out.push(Circle {
                        x: m.x + (k as f32 / 6.0 - 0.5) * m.r,
                        y: m.y + row * m.r,
                        r: m.r * 0.08,
                        color: [1.0, 1.0, 1.0, 0.5],
                    });
                }
            }
        }
        if rewind {
            let b = rewind_button(w, h);
            out.push(Circle {
                x: b.x,
                y: b.y,
                r: b.r,
                color: if self.rewind(w, h) { lit } else { dim },
            });
            for tip in [-0.4f32, 0.0] {
                for k in 0..5 {
                    let t = k as f32 / 4.0 * 0.35;
                    for side in [-1.0f32, 1.0] {
                        if k == 0 && side > 0.0 {
                            continue;
                        }
                        out.push(Circle {
                            x: b.x + (tip + t) * b.r,
                            y: b.y + side * t * b.r,
                            r: b.r * 0.08,
                            color: [1.0, 1.0, 1.0, 0.5],
                        });
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_and_the_pad() {
        let (w, h) = (1000.0, 500.0);
        let l = layout(w, h);
        let at = |k: u16| {
            let b = l.iter().find(|b| b.keys == k).unwrap();
            [b.x, b.y]
        };
        assert_eq!(keys(&l, [at(keypad::A)].into_iter()), keypad::A);
        assert_eq!(
            keys(&l, [at(keypad::B), at(keypad::START)].into_iter()),
            keypad::B | keypad::START
        );
        assert_eq!(keys(&l, [at(keypad::LEFT_UP)].into_iter()), keypad::LEFT_UP);
        // Between up and right: both.
        let [ux, uy] = at(keypad::LEFT_UP);
        let [rx, _] = at(keypad::LEFT_RIGHT);
        assert_eq!(
            keys(&l, [[rx, uy]].into_iter()),
            keypad::LEFT_UP | keypad::LEFT_RIGHT
        );
        // The pad's middle and the empty middle of the screen hold nothing.
        let [_, ly] = at(keypad::LEFT_LEFT);
        assert_eq!(keys(&l, [[ux, ly]].into_iter()), 0);
        assert_eq!(keys(&l, [[w / 2.0, h / 2.0]].into_iter()), 0);
        // Every button inside the window.
        assert!(l
            .iter()
            .all(|b| b.x - b.r >= 0.0 && b.x + b.r <= w && b.y - b.r >= 0.0 && b.y + b.r <= h));
    }

    #[test]
    fn the_menu_button_is_apart_from_the_buttons() {
        for (w, h) in [(2400.0, 1080.0), (1000.0, 500.0), (800.0, 800.0)] {
            let m = menu_button(w, h);
            assert!(hits(&m, m.x, m.y) && !hits(&m, w / 2.0, h / 2.0));
            assert!(m.x + m.r <= w && m.y - m.r >= 0.0);
            let l = layout(w, h);
            assert_eq!(keys(&l, [[m.x, m.y]].into_iter()), 0);
            for b in &l {
                let d = (b.x - m.x).hypot(b.y - m.y);
                assert!(d > (b.r + m.r) * 1.25, "{b:?} at {w}x{h}");
            }
        }
    }

    #[test]
    fn the_rewind_button_is_apart_from_the_others() {
        for (w, h) in [(2400.0, 1080.0), (1080.0, 2400.0), (800.0, 800.0)] {
            let r = rewind_button(w, h);
            assert!(r.x < w / 2.0 && r.y < h / 2.0, "top left");
            let l = layout(w, h);
            assert_eq!(keys(&l, [[r.x, r.y]].into_iter()), 0);
            let mut others = l.clone();
            others.push(menu_button(w, h));
            for b in &others {
                let d = (b.x - r.x).hypot(b.y - r.y);
                assert!(d > (b.r + r.r) * 1.25, "{b:?} at {w}x{h}");
            }
            let mut t = Touch::default();
            assert!(!t.rewind(w, h));
            t.put(1, [r.x / w, r.y / h]);
            assert!(t.rewind(w, h));
            assert_eq!(t.keys(w, h), 0);
        }
    }

    #[test]
    fn start_and_select_open_the_menu_and_the_pad_works_it() {
        let (s, t) = (keypad::START, keypad::SELECT);
        assert_eq!(menu_presses(0, s, false), (false, vec![]));
        assert_eq!(menu_presses(s, s | t, false), (true, vec![]));
        assert_eq!(menu_presses(0, s | t, false), (true, vec![]));
        // Held on: nothing more.
        assert_eq!(menu_presses(s | t, s | t, true), (false, vec![]));
        let down = keypad::LEFT_DOWN;
        assert_eq!(menu_presses(0, down, true), (false, vec![Press::Down]));
        assert_eq!(menu_presses(down, down, true), (false, vec![]));
        assert_eq!(
            menu_presses(0, keypad::A, true),
            (false, vec![Press::Confirm])
        );
        assert_eq!(menu_presses(0, keypad::B, true), (false, vec![Press::Back]));
        assert_eq!(menu_presses(0, keypad::A, false), (false, vec![]));
        assert_eq!(menu_presses(s | t, 0, true), (false, vec![]));
    }

    #[test]
    fn a_tap_on_the_menu_button_toggles_once() {
        let (w, h) = (1000.0, 500.0);
        let m = menu_button(w, h);
        let mut t = Touch::default();
        t.put(1, [m.x / w, m.y / h]);
        assert_eq!(t.menu(w, h, false), (true, vec![]));
        assert_eq!(t.menu(w, h, true), (false, vec![]), "held: once");
        t.lift(1);
        assert_eq!(t.menu(w, h, true), (false, vec![]));
        t.put(2, [m.x / w, m.y / h]);
        assert_eq!(t.menu(w, h, true), (true, vec![]));
    }

    #[test]
    fn hidden_until_the_first_touch() {
        let mut t = Touch::default();
        assert!(t.circles(800.0, 400.0, true, false, true).is_empty());
        t.put(1, [0.5, 0.5]);
        assert_eq!(t.circles(800.0, 400.0, false, false, false).len(), 10);
        assert_eq!(
            t.circles(800.0, 400.0, true, false, false).len(),
            10 + 1 + 21
        );
        assert_eq!(
            t.circles(800.0, 400.0, false, false, true).len(),
            10 + 1 + 18
        );
        assert_eq!(t.keys(800.0, 400.0), 0);
        t.lift(1);
        assert!(t.shown);
    }
}
