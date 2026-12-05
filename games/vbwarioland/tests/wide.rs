// SPDX-License-Identifier: MIT
//! The wider view (wide.rs) over a scripted session (the title, the start and the first level,
//! as docs/RESEARCH.md records it): the game runs the same (its frame hashes), the screen's part of
//! the view is the plain picture in every frame and either eye, the title's planes and the level
//! are found beside it, and elsewhere the view is black beside the screen.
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

/// The recorded session's input (docs/RESEARCH.md): the title, the file select, the start's
/// scenes skipped, the first level.
const SESSION: &str = "200:s:5,400:s:5,600:s:5,800:s:5,1000:s:5,1200:s:5,1400:s:5,1600:s:5,\
    2050:r:700,2200:a:15,2350:a:15,2500:a:25,2650:a:15,2800:l:150,2960:r:500,3100:a:20,3300:a:20";

/// The buttons `script` holds in `frame`.
fn keys(script: &str, frame: u64) -> u16 {
    use rc_hw::keypad::*;
    let mut k = 0;
    for part in script.split(',') {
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

/// The rows of the worlds that show the BG maps `maps` (the pictures that stay in the view's
/// middle: the status bar).
fn rows_of(m: &rc_runtime::Machine, maps: &[u8]) -> Vec<std::ops::Range<usize>> {
    let v = &m.vip.vram;
    let hw = |a: usize| u16::from_le_bytes([v[a], v[a + 1]]);
    let mut out = Vec::new();
    for w in (0..32usize).rev() {
        let a = 0x3_d800 + w * 32;
        let head = hw(a);
        if head & 0x40 != 0 {
            break;
        }
        if head & 0xc000 != 0 && maps.contains(&((head & 15) as u8)) {
            let gy = hw(a + 6) as i16 as usize;
            out.push(gy..gy + hw(a + 16) as i16 as usize + 1);
        }
    }
    out
}

/// How the screen's part of a view's picture differs from the plain picture: pixels that
/// differ outside the rows of pictures that stay in the view's middle, and in them (where those
/// pictures are found `shift` pixels from the screen's place; objects crossing their edge are
/// not moved).
fn differences(
    view: &[u32],
    rect: ViewRect,
    plain: &[u32],
    fixed: &[std::ops::Range<usize>],
    shift: i32,
) -> (usize, usize) {
    let (w, x0) = (usize::from(rect.w), -i32::from(rect.x));
    let (mut outside, mut inside) = (0, 0);
    for y in 0..EYE_H {
        let moved = fixed.iter().any(|r| r.contains(&y));
        let x = (x0 + if moved { shift } else { 0 }) as usize;
        let n = view[y * w + x..y * w + x + EYE_W]
            .iter()
            .zip(&plain[y * EYE_W..(y + 1) * EYE_W])
            .filter(|(a, b)| a != b)
            .count();
        if moved {
            inside += n;
        } else {
            outside += n;
        }
    }
    (outside, inside)
}

/// What a session showed in the wider view.
#[derive(Debug, Default)]
struct Shown {
    /// Frames with the level beside the screen, the screen off the view's middle, the status
    /// bar in it.
    level: usize,
    off_middle: usize,
    with_bar: usize,
    /// Sides of the view beside the screen while the picture shows something, and those that
    /// show something too (a side may be empty level: at its start, a cave's dark).
    sides: usize,
    sides_drawn: usize,
    /// The same for the title (its hills and clouds from their BG maps).
    title: usize,
    title_sides: usize,
    title_drawn: usize,
}

/// Runs `script` for `frames` frames plain and in a view 21:9 wide, frame by frame: the game the
/// same, the screen's part of the view the plain picture in either eye, no world beside the
/// screen but in a level and the title; what the view showed.
fn session(rom: Vec<u8>, script: &str, frames: u64) -> Shown {
    let mut plain = rc_runtime::Machine::new(rom.clone());
    let mut wide = rc_runtime::Machine::new(rom);
    let mut surroundings = vbwarioland::wide::Surroundings::new(&wide);
    let width = ViewRect::width_for(21.0 / 9.0);
    let (mut a, mut b) = (
        rc_hw::scene::Scene::default(),
        rc_hw::scene::Scene::default(),
    );
    let mut n = Shown::default();
    let mut previous = rc_hw::vip::Wide::default();
    for frame in 0..frames {
        plain.set_keys(keys(script, frame));
        wide.set_keys(keys(script, frame));
        plain.run_frame();
        wide.vip.wide = surroundings.wide(&wide, width);
        let shown = wide.vip.wide.clone();
        let before = std::mem::replace(&mut previous, shown.clone());
        wide.run_frame();
        assert_eq!(
            plain.frame_hash(),
            wide.frame_hash(),
            "frame {frame}: the game"
        );
        plain.scene(&mut a);
        wide.scene(&mut b);
        // The frame shown was drawn a frame before, for the view set then.
        assert!(b.view == shown.view || b.view == before.view);
        assert_eq!(usize::from(b.view.w), 522);
        let drawn_for = if b.view == shown.view {
            &shown
        } else {
            &before
        };
        // The status bar (BG map 9) stays in the view's middle in a level.
        let fixed = if drawn_for.level {
            rows_of(&wide, &[9])
        } else {
            Vec::new()
        };
        for eye in [Eye::Left, Eye::Right] {
            let (outside, inside) = differences(
                &compose_view(&b, eye),
                b.view,
                &compose(&a, eye),
                &fixed,
                drawn_for.fixed_shift(),
            );
            assert_eq!(outside, 0, "frame {frame} {eye:?}: the screen's part");
            let rows: usize = fixed.iter().map(|r| r.len()).sum();
            assert!(
                inside * 100 <= rows * EYE_W,
                "frame {frame} {eye:?}: the status bar, {inside} pixels"
            );
        }
        let px = compose_view(&b, Eye::Left);
        let w = usize::from(b.view.w);
        let x0 = (-i32::from(b.view.x)) as usize;
        let drawn = |cols: std::ops::Range<usize>| {
            (0..EYE_H).any(|y| cols.clone().any(|x| px[y * w + x] != b.background))
        };
        if !drawn_for.whole.is_empty() {
            // The title: its planes are their BG maps as they wrap (drawn by the VIP across the
            // view), the screen in the middle, the hills and clouds on either side.
            n.title += 1;
            assert!(!drawn_for.level, "frame {frame}: the title is no level");
            assert_eq!(
                x0,
                (w - EYE_W) / 2,
                "frame {frame}: the title in the middle"
            );
            if drawn(x0..x0 + EYE_W) {
                for side in [0..x0, x0 + EYE_W..w] {
                    n.title_sides += 1;
                    n.title_drawn += usize::from(drawn(side));
                }
            }
        } else if !drawn_for.level {
            // Elsewhere (menus, the start's scenes) no world beside the screen, either eye.
            // (Objects across the screen's edge are drawn whole, a few pixels beyond it.)
            let v = &wide.vip.vram;
            let objects = |q: &rc_hw::scene::Quad| {
                let a = 0x3_d800 + usize::from(q.world) * 32;
                (u16::from_le_bytes([v[a], v[a + 1]]) >> 12) & 3 == 3
            };
            let mut worlds = b.clone();
            worlds.quads.retain(|q| !objects(q));
            for eye in [Eye::Left, Eye::Right] {
                let px = compose_view(&worlds, eye);
                let beside = (0..EYE_H)
                    .flat_map(|y| (0..x0).chain(x0 + EYE_W..w).map(move |x| y * w + x))
                    .filter(|&i| px[i] != b.background)
                    .count();
                assert_eq!(beside, 0, "frame {frame} {eye:?}: beside the screen");
            }
        }
        if shown.level {
            n.level += 1;
            n.with_bar += usize::from(!fixed.is_empty());
            // The screen moves within the view only as the camera does (no jumps).
            assert!(
                (i32::from(shown.view.x) - i32::from(before.view.x)).abs() <= 16 || !before.level,
                "frame {frame}: the view jumped"
            );
            // Something of the level beside the screen, on either side unless at its sides.
            // (Not while the picture is dark: a fade.)
            if drawn(x0..x0 + EYE_W) {
                for side in [0..x0, x0 + EYE_W..w] {
                    if !side.is_empty() {
                        n.sides += 1;
                        n.sides_drawn += usize::from(drawn(side));
                    }
                }
            }
            if x0 != (w - EYE_W) / 2 {
                n.off_middle += 1;
            }
        }
    }
    n
}

#[test]
fn the_view_keeps_the_picture_and_shows_the_title_and_the_level() {
    let Some(rom) = rom() else {
        eprintln!("no dump in orig/: skipped");
        return;
    };
    let n = session(rom, SESSION, 3500);
    // The level from the start of the walk; at its start the view stops at its left side.
    eprintln!(
        "{} frames with the level beside the screen, {} off the middle",
        n.level, n.off_middle
    );
    assert!(n.level > 1000, "{} frames with the level", n.level);
    assert!(n.off_middle > 0, "the view stops at the level's side");
    eprintln!(
        "{} of them with the status bar, in the view's middle",
        n.with_bar
    );
    assert!(
        n.with_bar > 1000,
        "{} frames with the status bar",
        n.with_bar
    );
    title(&n);
    eprintln!(
        "{} of {} sides beside the screen show something",
        n.sides_drawn, n.sides
    );
    assert!(
        n.sides_drawn * 20 >= n.sides * 19,
        "{} of {} sides",
        n.sides_drawn,
        n.sides
    );
}

/// The title's planes beside the screen.
fn title(n: &Shown) {
    eprintln!(
        "{} frames of the title, {} of {} sides show its planes",
        n.title, n.title_drawn, n.title_sides
    );
    assert!(n.title > 300, "{} frames of the title", n.title);
    // (Not as it begins: its first frame shows the screen before it, the planes still dark.)
    assert!(
        n.title_drawn * 100 >= n.title_sides * 99,
        "{} of {} sides of the title",
        n.title_drawn,
        n.title_sides
    );
}

/// The start's scenes in full, not skipped (the forest by the waterfall, the cave, the treasure
/// room, Wario's fall), to the first level: the screen's part as plain, no world beside the
/// forest's or the fall's picture (their maps hold nothing beside the screen), the cave's scenes
/// (built as levels) beside it.
#[test]
fn the_start_in_full_keeps_the_picture() {
    let Some(rom) = rom() else {
        eprintln!("no dump in orig/: skipped");
        return;
    };
    let n = session(
        rom,
        "200:s:5,400:s:5,600:s:5,800:s:5,1000:s:5,1200:s:5",
        5600,
    );
    title(&n);
    eprintln!(
        "{} frames with a level beside the screen (the cave's scenes), {} of {} sides drawn",
        n.level, n.sides_drawn, n.sides
    );
    assert!(n.level > 1500, "{} frames of the cave's scenes", n.level);
    assert!(
        n.sides_drawn * 20 >= n.sides * 19,
        "{} of {} sides",
        n.sides_drawn,
        n.sides
    );
}

/// Objects in WRAM (92 bytes from 0x0500_87C0, a kind in the first word, x in the second):
/// the places relative to the camera where they are made this frame.
fn made(m: &rc_runtime::Machine, before: &mut [u32; 24]) -> Vec<i32> {
    let w = &m.wram;
    let word = |o: usize| u32::from_le_bytes([w[o], w[o + 1], w[o + 2], w[o + 3]]);
    let camera = i32::from(i16::from_le_bytes([w[0x2e4a], w[0x2e4b]]));
    let mut out = Vec::new();
    for (s, kind) in before.iter_mut().enumerate() {
        let o = 0x87c0 + s * 0x5c;
        let now = word(o);
        if *kind == 0 && now != 0 {
            out.push(word(o + 4) as i32 - camera);
        }
        *kind = now;
    }
    out
}

/// Objects the game puts beyond the screen into the VIP's object memory, as it draws them.
fn beside(m: &rc_runtime::Machine) -> usize {
    let v = &m.vip.vram;
    let hw = |a: usize| u16::from_le_bytes([v[a], v[a + 1]]);
    (0..1024)
        .filter(|i| {
            let a = 0x3_e000 + i * 8;
            let x = i32::from(((hw(a) << 6) as i16) >> 6);
            hw(a + 2) & 0xc000 != 0 && !(-48..432).contains(&x)
        })
        .count()
}

#[test]
fn objects_are_made_kept_and_drawn_as_far_as_the_view_reaches() {
    let Some(rom) = rom() else {
        eprintln!("no dump in orig/: skipped");
        return;
    };
    let width = ViewRect::width_for(21.0 / 9.0);
    let mut farthest = [0; 2];
    let mut drawn = [0; 2];
    for (k, wide) in [false, true].into_iter().enumerate() {
        let mut m = rc_runtime::Machine::new(rom.clone());
        let mut objects = vbwarioland::wide::Objects::new(&mut m);
        let mut kinds = [0; 24];
        for frame in 0..3500 {
            m.set_keys(keys(SESSION, frame));
            objects.set(&mut m, width.filter(|_| wide));
            m.run_frame();
            assert!(!m.fatal, "frame {frame}");
            if frame >= 2050 {
                for x in made(&m, &mut kinds) {
                    farthest[k] = farthest[k].max(x);
                }
                drawn[k] += beside(&m);
            } else {
                made(&m, &mut kinds);
            }
        }
    }
    eprintln!(
        "made up to {farthest:?} pixels right of the camera, drawn beyond the screen {drawn:?}"
    );
    // The original makes them 80 pixels beyond the screen; the view reaches 69 further.
    assert!((460..=470).contains(&farthest[0]));
    assert!(farthest[1] >= farthest[0] + 69);
    assert!(drawn[1] > drawn[0] * 2, "{drawn:?}");
}
