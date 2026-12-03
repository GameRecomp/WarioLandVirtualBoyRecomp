// SPDX-License-Identifier: MIT
//! On-screen buttons for touch screens, laid out as on the browser page (`web/style.css`): the left
//! pad at the bottom left, B and A at the bottom right, L and R at the top corners, Select and Start
//! at the bottom middle. They appear with the first touch; the renderer draws them as circles over
//! the picture ([`rc_render::Circle`]).

use crate::keypad;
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

    /// The circles to draw (none until the first touch); a held button is brighter.
    pub fn circles(&self, w: f32, h: f32) -> Vec<Circle> {
        if !self.shown {
            return Vec::new();
        }
        let buttons = layout(w, h);
        let held = keys(&buttons, self.positions(w, h));
        buttons
            .iter()
            .map(|b| Circle {
                x: b.x,
                y: b.y,
                r: b.r,
                color: if held & b.keys != 0 {
                    [1.0, 1.0, 1.0, 0.33]
                } else {
                    [1.0, 1.0, 1.0, 0.13]
                },
            })
            .collect()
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
    fn hidden_until_the_first_touch() {
        let mut t = Touch::default();
        assert!(t.circles(800.0, 400.0).is_empty());
        t.put(1, [0.5, 0.5]);
        assert_eq!(t.circles(800.0, 400.0).len(), 10);
        assert_eq!(t.keys(800.0, 400.0), 0);
        t.lift(1);
        assert!(t.shown);
    }
}
