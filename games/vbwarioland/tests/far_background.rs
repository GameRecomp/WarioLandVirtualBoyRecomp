// SPDX-License-Identifier: MIT
//! The second stage's far background (docs/RENDERING.md "Colour", "Wider views"): its upper rows
//! go on beside the screen in a wider view though another world shows its lower rows (one plane a
//! BG map, with the rows of every world that shows it), and with the colour pack it is in the
//! colours by depth throughout (a plain fill the pack paints only on the save points' panels took
//! their colour there: squares), while those panels keep it. Needs the player's dump and the
//! colour pack in `orig/` (git-ignored); without them the test says so and passes.

use rc_hw::scene::{compose_view, Eye, Scene, ViewRect};

fn file(ext: &str) -> Option<Vec<u8>> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../orig");
    let path = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case(ext)))?;
    std::fs::read(path).ok()
}

/// The second save point (room 35), up into the stage if `walk`; the scene at `frames` (wide:
/// 2:1).
fn scene(rom: &[u8], pack: &[u8], frames: u64, walk: bool) -> Scene {
    let mut m = rc_runtime::Machine::new(rom.to_vec());
    m.vip.colors = rc_hw::colors::Colors::from_pack(&rc_colorpack::Pack::parse(pack).unwrap());
    vbwarioland::teleport(&mut m, 35).unwrap();
    let mut surroundings = vbwarioland::wide::Surroundings::new(&m);
    let mut objects = vbwarioland::wide::Objects::new(&mut m);
    let width = ViewRect::width_for(2.0);
    for f in 0..frames {
        let up = walk && ((100..140).contains(&f) || (300..340).contains(&f));
        let keys = rc_hw::keypad::SIGNATURE
            | if up { rc_hw::keypad::LEFT_UP } else { 0 }
            | if walk && (500..505).contains(&f) {
                rc_hw::keypad::A
            } else {
                0
            };
        m.set_keys(keys);
        objects.set(&mut m, width);
        m.vip.wide = surroundings.wide(&m, width);
        m.run_frame();
    }
    let mut scene = Scene::default();
    m.scene(&mut scene);
    scene
}

/// Pixels of a blue gray (the fill's colour: bluer and greener than red, unlike the far
/// background's violet) in rows `rows` and columns `cols` of the view.
fn bluish(
    px: &[u32],
    w: usize,
    rows: std::ops::Range<usize>,
    cols: std::ops::Range<usize>,
) -> usize {
    rows.flat_map(|y| cols.clone().map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let p = px[y * w + x];
            let (r, g, b) = (p & 0xff, (p >> 8) & 0xff, (p >> 16) & 0xff);
            b > r + 20 && g > r
        })
        .count()
}

#[test]
fn the_far_background_goes_on_in_its_own_colours() {
    let (Some(rom), Some(pack)) = (file("vb"), file("vbcp")) else {
        eprintln!("no dump or colour pack in orig/: skipped");
        return;
    };
    let s = scene(&rom, &pack, 700, true);
    let w = usize::from(s.view.w);
    let x0 = (-i32::from(s.view.x)) as usize;
    let px = compose_view(&s, Eye::Left);
    // The figures of the far background (rows 32–80): beside the screen too.
    let beside = (32..80)
        .flat_map(|y| (x0 + 384..w).map(move |x| (x, y)))
        .filter(|&(x, y)| px[y * w + x] != s.background)
        .count();
    eprintln!("{beside} pixels of the far background beside the screen");
    assert!(beside > 200, "{beside}");
    // No squares of the panels' blue gray in it.
    let blue = bluish(&px, w, 32..80, 0..w);
    assert!(blue < 20, "{blue} blue gray pixels in the far background");
    // The save point's panels keep it.
    let s = scene(&rom, &pack, 150, false);
    let px = compose_view(&s, Eye::Left);
    let panels = bluish(&px, usize::from(s.view.w), 0..200, 0..usize::from(s.view.w));
    eprintln!("{panels} blue gray pixels on the save point's panels");
    assert!(panels > 5000, "{panels}");
}
