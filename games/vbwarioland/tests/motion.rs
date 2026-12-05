// SPDX-License-Identifier: MIT
//! Smooth motion (`interpolate`, docs/RENDERING.md "Smooth motion") over the recorded session's
//! walk into the first level: the game runs the same (its frame hashes) with the VIP keeping where
//! things were, and each frame moved a frame back (every quad by its `motion`, its content by its
//! `scroll`, as the renderer does at `behind = 1`) is close to the frame before: what differs then
//! is what really changed (an animation's next picture), not the scrolling or a figure's step.
//! Needs the player's dump in `orig/` (git-ignored); without it the test says so and passes.

use rc_hw::scene::{compose, Eye, Scene};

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
    let mut k = SIGNATURE;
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

/// The scene a frame back: each quad where it was, its content where it was.
fn back(scene: &Scene) -> Scene {
    let mut s = scene.clone();
    for q in &mut s.quads {
        q.x += i16::from(q.motion[0]);
        q.y += i16::from(q.motion[1]);
        q.u = (i32::from(q.u) + i32::from(q.scroll[0])) as u16;
        q.v = (i32::from(q.v) + i32::from(q.scroll[1])) as u16;
    }
    s
}

#[test]
fn a_frame_back_is_close_to_the_frame_before() {
    let Some(rom) = rom() else {
        eprintln!("no dump in orig/: skipped");
        return;
    };
    let mut plain = rc_runtime::Machine::new(rom.clone());
    let mut m = rc_runtime::Machine::new(rom);
    m.vip.motion = true;
    let mut scene = Scene::default();
    let mut before: Option<Vec<u32>> = None;
    let (mut raw, mut smooth, mut moved) = (0usize, 0usize, 0usize);
    for frame in 0..3500 {
        plain.set_keys(keys(frame));
        m.set_keys(keys(frame));
        plain.run_frame();
        m.run_frame();
        assert_eq!(
            plain.frame_hash(),
            m.frame_hash(),
            "frame {frame}: the game"
        );
        if frame < 2050 {
            continue;
        }
        m.scene(&mut scene);
        // The scene as it is: the screen as the hardware shows it.
        let now = compose(&scene, Eye::Left);
        if let Some(b) = &before {
            let then = compose(&back(&scene), Eye::Left);
            raw += now.iter().zip(b).filter(|(x, y)| x != y).count();
            smooth += then.iter().zip(b).filter(|(x, y)| x != y).count();
            moved += usize::from(
                scene
                    .quads
                    .iter()
                    .any(|q| q.motion != [0; 2] || q.scroll != [0; 2]),
            );
        }
        before = Some(now);
    }
    eprintln!("{moved} frames with motion; {raw} pixels differ from the frame before, {smooth} a frame back");
    assert!(moved > 800, "{moved}");
    // About a fifth stays: what really changes (Wario's poses; from frame 2716 on a picture that
    // changes every frame, as many pixels either way).
    assert!(smooth * 3 < raw, "{smooth} of {raw}");
}

/// The title and the file select (the recorded session's frames 850 to 1430; then Wario walks
/// off): nothing there goes
/// anywhere. Their objects only bob a pixel in place (the bats); the Nintendo logo's objects change
/// indices every frame with others' and Wario's club changes its pose, and once took those for
/// steps of up to 16 pixels: they shook.
#[test]
fn the_title_and_the_file_select_stay_still() {
    let Some(rom) = rom() else {
        eprintln!("no dump in orig/: skipped");
        return;
    };
    let mut m = rc_runtime::Machine::new(rom);
    m.vip.motion = true;
    let mut scene = Scene::default();
    let (mut bobbing, mut farther) = (0, 0);
    for frame in 0..1430 {
        m.set_keys(keys(frame));
        m.run_frame();
        if frame < 850 {
            continue;
        }
        m.scene(&mut scene);
        for q in scene.quads.iter().filter(|q| q.w == 8 && q.h == 8) {
            match q.motion.iter().map(|d| d.unsigned_abs()).max().unwrap_or(0) {
                0 => {}
                1 => bobbing += 1,
                _ => farther += 1,
            }
        }
    }
    eprintln!("objects bobbing a pixel: {bobbing}, moving farther: {farther}");
    assert_eq!(farther, 0);
}
