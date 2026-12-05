// SPDX-License-Identifier: MIT
//! The wider view (wide.rs) over a scripted session (the title, the start and the first level,
//! as docs/RESEARCH.md records it): the game runs the same (its frame hashes), the screen's part of
//! the view is the plain picture in every frame and either eye, and the level is found beside it.
//! Needs the player's dump in `orig/` (git-ignored); without it the test says so and passes.

use rc_hw::scene::{compose, compose_view, Eye, ViewRect, EYE_H, EYE_W};

fn rom() -> Option<Vec<u8>> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../orig");
    let path = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vb")))?;
    std::fs::read(path).ok()
}

/// The recorded session's input (docs/RESEARCH.md): the buttons held in `frame`.
fn keys(frame: u64) -> u16 {
    use rc_hw::keypad::*;
    const SCRIPT: &str = "200:s:5,400:s:5,600:s:5,800:s:5,1000:s:5,1200:s:5,1400:s:5,1600:s:5,\
        2050:r:700,2200:a:15,2350:a:15,2500:a:25,2650:a:15,2800:l:150,2960:r:500,3100:a:20,3300:a:20";
    let mut k = 0;
    for part in SCRIPT.split(',') {
        let mut f = part.split(':');
        let (at, b, n): (u64, &str, u64) = (
            f.next().unwrap().parse().unwrap(),
            f.next().unwrap(),
            f.next().unwrap().parse().unwrap(),
        );
        if (at..at + n).contains(&frame) {
            k |= match b {
                "s" => START,
                "r" => LEFT_RIGHT,
                "l" => LEFT_LEFT,
                "a" => A,
                _ => 0,
            };
        }
    }
    k
}

/// The screen's part of a view's picture.
fn screen_of(view: &[u32], rect: ViewRect) -> Vec<u32> {
    let (w, x0) = (usize::from(rect.w), (-i32::from(rect.x)) as usize);
    (0..EYE_H)
        .flat_map(|y| view[y * w + x0..y * w + x0 + EYE_W].iter().copied())
        .collect()
}

#[test]
fn the_view_keeps_the_picture_and_shows_the_level() {
    let Some(rom) = rom() else {
        eprintln!("no dump in orig/: skipped");
        return;
    };
    let mut plain = rc_runtime::Machine::new(rom.clone());
    let mut wide = rc_runtime::Machine::new(rom);
    let mut surroundings = vbwarioland::wide::Surroundings::new(&wide);
    let width = ViewRect::width_for(21.0 / 9.0);
    let (mut a, mut b) = (
        rc_hw::scene::Scene::default(),
        rc_hw::scene::Scene::default(),
    );
    let (mut level, mut off_middle) = (0, 0);
    // Sides of the view beside the screen while the picture shows something, and those that show
    // something too (a side may be empty level: at its start, a cave's dark).
    let (mut sides, mut sides_drawn) = (0, 0);
    for frame in 0..3500 {
        plain.set_keys(keys(frame));
        wide.set_keys(keys(frame));
        plain.run_frame();
        wide.vip.wide = surroundings.wide(&wide, width);
        let shown = wide.vip.wide.clone();
        wide.run_frame();
        assert_eq!(
            plain.frame_hash(),
            wide.frame_hash(),
            "frame {frame}: the game"
        );
        plain.scene(&mut a);
        wide.scene(&mut b);
        assert_eq!(b.view, shown.view);
        assert_eq!(usize::from(b.view.w), 522);
        for eye in [Eye::Left, Eye::Right] {
            let got = screen_of(&compose_view(&b, eye), b.view);
            assert!(
                got == compose(&a, eye),
                "frame {frame} {eye:?}: the screen's part"
            );
        }
        if shown.level {
            level += 1;
            // Something of the level beside the screen, on either side unless at its sides.
            let px = compose_view(&b, Eye::Left);
            let w = usize::from(b.view.w);
            let x0 = (-i32::from(b.view.x)) as usize;
            let drawn = |cols: std::ops::Range<usize>| {
                (0..EYE_H).any(|y| cols.clone().any(|x| px[y * w + x] != b.background))
            };
            // (Not while the picture is dark: a fade.)
            if drawn(x0..x0 + EYE_W) {
                for side in [0..x0, x0 + EYE_W..w] {
                    if !side.is_empty() {
                        sides += 1;
                        sides_drawn += usize::from(drawn(side));
                    }
                }
            }
            if x0 != (w - EYE_W) / 2 {
                off_middle += 1;
            }
        }
    }
    // The level from the start of the walk; at its start the view stops at its left side.
    eprintln!("{level} frames with the level beside the screen, {off_middle} off the middle");
    assert!(level > 1000, "{level} frames with the level");
    assert!(off_middle > 0, "the view stops at the level's side");
    eprintln!("{sides_drawn} of {sides} sides beside the screen show something");
    assert!(
        sides_drawn * 20 >= sides * 19,
        "{sides_drawn} of {sides} sides"
    );
}
