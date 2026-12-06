// SPDX-License-Identifier: MIT
//! The VIP's layers against its own frame buffers: every world type, parallax, objects in front.

use super::*;
use crate::scene::{compose, Eye};

fn w16(v: &mut Vip, a: usize, x: u16) {
    v.vram[a..a + 2].copy_from_slice(&x.to_le_bytes());
}

/// A VIP with characters, a background map, palettes and brightness set up (our own patterns).
fn setup() -> Vip {
    let mut v = Vip::default();
    // Characters 1–3: stripes, a checker, a diagonal, all four values.
    for ch in 1..4u16 {
        for y in 0..8 {
            let mut row = 0u16;
            for x in 0..8 {
                let p = match ch {
                    1 => (x % 4) as u16,
                    2 => ((x + y) % 2 * 3) as u16,
                    _ => u16::from(x == y) * 2 + 1,
                };
                row |= p << (x * 2);
            }
            w16(&mut v, chr_addr(ch) + y * 2, row);
        }
    }
    // Map 0: cells cycle through the characters with flips and palettes.
    for i in 0..4096usize {
        let cell = (1 + (i % 3)) as u16 | ((i % 4) as u16) << 14 | ((i % 5 == 0) as u16) << 13;
        w16(&mut v, 0x2_0000 + i * 2, cell);
    }
    v.gplt = [0b11_10_01_00, 0b01_10_11_00, 0b10_11_01_00, 0b11_11_11_00];
    v.jplt = [0b11_10_01_00; 4];
    v.brt = [20, 40, 30];
    v.bkcol = 1;
    v.disp = true;
    v.synce = true;
    v.xpen = true;
    v
}

fn world(v: &mut Vip, w: usize, f: [u16; 11]) {
    for (i, x) in f.iter().enumerate() {
        w16(v, 0x3_d800 + w * 32 + i * 2, *x);
    }
}

fn check(v: &mut Vip) {
    v.advance(FRAME_CYCLES - v.pos); // the frame starts: drawn into one pair
    v.advance(FRAME_CYCLES); // the next: that pair is shown
    while !v.frame_done {
        v.advance(1000);
    }
    let mut scene = Scene::default();
    v.scene(&mut scene);
    for (eye, right) in [(Eye::Left, false), (Eye::Right, true)] {
        let fb = v.frame_buffer(right);
        let want: Vec<u32> = fb.iter().map(|&p| v.red(p)).collect();
        let got = compose(&scene, eye);
        let diff = got.iter().zip(&want).filter(|(a, b)| a != b).count();
        assert_eq!(diff, 0, "{eye:?}: {diff} pixels differ");
    }
    assert!(scene.quads.len() > 2, "{} quads", scene.quads.len());
    assert_ne!(
        compose(&scene, Eye::Left),
        compose(&scene, Eye::Right),
        "the eyes must differ"
    );
    assert_ne!(
        v.frame_buffer(false),
        vec![v.bkcol; EYE_W * EYE_H],
        "something drawn"
    );
}

#[test]
fn normal_worlds_with_parallax_equal_the_frame_buffer() {
    let mut v = setup();
    let neg = |x: i32| x as u16;
    // World 31: the whole screen behind, parallax 4, source parallax 1.
    world(&mut v, 31, [0xc000, neg(-8), 4, 0, 3, 1, 5, 399, 223, 0, 0]);
    // World 30: a window in front (negative parallax), partly off the left edge.
    world(
        &mut v,
        30,
        [0xc000, neg(-20), neg(-3), 50, 100, 0, 7, 120, 60, 0, 0],
    );
    // World 29: left eye only.
    world(&mut v, 29, [0x8000, 200, 0, 120, 0, 0, 0, 63, 31, 0, 0]);
    world(&mut v, 28, [0x0040, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    check(&mut v);
}

#[test]
fn hbias_affine_and_objects_equal_the_frame_buffer() {
    let mut v = setup();
    // H-bias parameters at 0x2_8000 (param base 0x4000): each row its own offsets per eye.
    for j in 0..64usize {
        w16(&mut v, 0x2_8000 + j * 4, (j as u16 * 3) & 0x1fff);
        w16(&mut v, 0x2_8000 + j * 4 + 2, (j as u16 * 5) & 0x1fff);
    }
    // Affine parameters at 0x2_c000 (param base 0x6000): a rotation-like step per row.
    for j in 0..80usize {
        let e = 0x2_c000 + j * 16;
        w16(&mut v, e, ((j as i32 * 4) << 3) as u16); // MX 13.3
        w16(&mut v, e + 2, (j as i16 % 7 - 3) as u16); // MP
        w16(&mut v, e + 4, ((j as i32) << 3) as u16); // MY
        w16(&mut v, e + 6, 0x0180); // DX 7.9 = 0.75
        w16(&mut v, e + 8, 0xff80); // DY = -0.25
    }
    world(&mut v, 31, [0xd000, 10, 2, 10, 0, 0, 0, 300, 63, 0x4000, 0]);
    world(&mut v, 30, [0xe080, 40, 1, 90, 0, 0, 0, 200, 79, 0x6000, 0]);
    world(&mut v, 29, [0xf000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    world(&mut v, 28, [0x0040, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    // Objects 0..=9 in group 3 (SPT3 = 9, the others empty below it).
    v.spt = [0, 0, 0, 9];
    for i in 0..10usize {
        let a = 0x3_e000 + i * 8;
        w16(&mut v, a, (i * 37) as u16 & 0x3ff);
        w16(&mut v, a + 2, 0xc000 | ((i as i16 - 5) as u16 & 0x3ff));
        w16(&mut v, a + 4, (i * 20) as u16);
        w16(
            &mut v,
            a + 6,
            (1 + i % 3) as u16 | ((i % 2) as u16) << 13 | ((i % 4) as u16) << 14,
        );
    }
    check(&mut v);
}

#[test]
fn the_drawing_takes_as_long_as_its_content() {
    let mut v = setup();
    // Nothing but an END at world 31: the empty frame.
    for w in 0..32 {
        world(&mut v, w, [0x0040, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
    assert_eq!(v.draw_cost(), DRAW_EMPTY);
    // A full-screen normal world in front: 28 strips of 48 tiles more.
    world(&mut v, 31, [0xc000, 0, 0, 0, 0, 0, 0, 383, 223, 0, 0]);
    world(&mut v, 30, [0x0040, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(v.draw_cost(), DRAW_EMPTY + 880 + 28 * (91 + 2 * 48 + 16));
    // An affine one costs by its pixels (a full-screen one would run past the frame).
    world(&mut v, 31, [0xe000, 0, 0, 0, 0, 0, 0, 99, 49, 0, 0]);
    assert_eq!(v.draw_cost(), DRAW_EMPTY + 908 + 80 * 50 + 4 * 100 * 50);
}

#[test]
fn registers_and_timeline() {
    let mut v = setup();
    v.write16(0x5_f802, int::XPEND | int::FRAMESTART);
    v.advance(FRAME_CYCLES); // frame start
    assert!(v.irq());
    assert_ne!(v.read16(0x5_f840) & 0x000c, 0, "drawing");
    v.write16(0x5_f804, int::FRAMESTART);
    v.advance(v.draw_cycles);
    assert_eq!(v.read16(0x5_f840) & 0x000c, 0, "drawn");
    assert_ne!(v.read16(0x5_f800) & int::XPEND, 0);
    // Byte write to an odd register address: shifted into the high byte.
    v.write8(0x5_f849, 0x01);
    assert_eq!(v.read16(0x5_f848), 0x0100);
    assert_eq!(v.read16(0x5_f844), 2);
}

#[test]
fn right_only_pictures_take_the_left_partners_colours() {
    // The left eye's picture of character 1 (painted), the right eye's own of character 2 (not),
    // two pixels further right, as the game draws pictures per eye.
    let mut layers = Layers::default();
    let shade = 2;
    let left: Vec<u32> = (0..64).map(|i| tag::new(shade, 1, i)).collect();
    let right: Vec<u32> = (0..64).map(|i| tag::new(shade, 2, i)).collect();
    let quad = |x, eyes| Quad {
        x,
        y: 10,
        eyes,
        ..Quad::default()
    };
    layers.add(&left, 8, 8, quad(20, eyes::LEFT));
    layers.add(&right, 8, 8, quad(22, eyes::RIGHT));
    let mut colors = crate::colors::Colors::painting(1, [200, 100, 50]);
    layers.snapshot(&colors);
    let mut atlas = vec![0u32; ATLAS * 8];
    let gains = [0.0, 1.0, 0.5, 1.0];
    let r = layers.quads[1];
    let open: Vec<(usize, usize)> = (0..64)
        .map(|i| {
            (
                1,
                (usize::from(r.v) + i / 8) * ATLAS + usize::from(r.u) + i % 8,
            )
        })
        .collect();
    right_from_left(&layers, &mut atlas, &mut colors, &gains, &open);
    // Every texel found a painted pixel beside it, at the shade's level; and keeps it.
    let want = shaded(&gains, shade, [200, 100, 50]);
    assert!(open.iter().all(|&(_, o)| atlas[o] == want));
    assert_eq!(
        colors.borrowed(2, 7),
        crate::colors::Borrowed::Color([200, 100, 50])
    );
    // A texel with no painted pixel near is searched again only after a while.
    colors.borrow(3, 0, None);
    assert_eq!(colors.borrowed(3, 0), crate::colors::Borrowed::Nothing);
    for _ in 0..crate::colors::RETRY {
        colors.tick();
    }
    assert_eq!(colors.borrowed(3, 0), crate::colors::Borrowed::Unknown);
}

#[test]
fn a_per_eye_picture_gets_its_depth_for_the_layers_view() {
    // The same 8 x 8 picture for the left eye at screen x 100 and the right eye at 106.
    let mut layers = Layers::default();
    let pic: Vec<u32> = (0..64)
        .map(|i| {
            if (i / 8 + i % 8) % 3 == 0 {
                tag::plain(3)
            } else {
                0
            }
        })
        .collect();
    let quad = |x, parallax, eyes| Quad {
        x,
        y: 40,
        parallax,
        eyes,
        ..Quad::default()
    };
    // Left: content x 102, parallax 2 (seen at 100); right: content x 104, parallax 2 (at 106).
    layers.add(&pic, 8, 8, quad(102, 2, eyes::LEFT));
    layers.add(&pic, 8, 8, quad(104, 2, eyes::RIGHT));
    let mut quads = layers.quads.clone();
    place_per_eye_pictures(&layers.tags, &mut quads);
    // Disparity 6: seen at 100 + 3 with parallax 3 in the layers view: shift 6 - 2 * 2 = 2.
    assert_eq!(quads[0].layers_shift, 2);
    assert_eq!(
        quads[1].layers_shift, 0,
        "right-only pictures are not shown there"
    );
}

#[test]
fn unpainted_sprite_pixels_take_their_shades_colour_from_the_sprite() {
    // An object of character 1 (painted) and, beside it, one of character 2 (a pose the pack does
    // not have), the same shade; and one of shade 1, which nothing near paints.
    let mut layers = Layers::default();
    let pic = |shade, ch| -> Vec<u32> { (0..64).map(|i| tag::new(shade, ch, i)).collect() };
    let quad = |x| Quad {
        x,
        y: 10,
        eyes: eyes::BOTH,
        ..Quad::default()
    };
    layers.add_object(&pic(2, 1), quad(20), 0);
    layers.add_object(&pic(2, 2), quad(28), 0);
    layers.add_object(&pic(1, 3), quad(36), 0);
    let colors = crate::colors::Colors::painting(1, [200, 100, 50]);
    layers.snapshot(&colors);
    let texels = |qi: usize| -> Vec<(usize, usize)> {
        let q = layers.quads[qi];
        (0..64)
            .map(|i| {
                (
                    qi,
                    (usize::from(q.v) + i / 8) * ATLAS + usize::from(q.u) + i % 8,
                )
            })
            .collect()
    };
    let unknown = [texels(1), texels(2)].concat();
    let mut atlas = vec![0u32; ATLAS * 8];
    let gains = [0.0, 1.0, 0.5, 1.0];
    let peak = [0, 100, 200, 300];
    let mut cache = SpriteCache::default();
    from_the_sprite(&layers, &mut atlas, &gains, &peak, &unknown, &mut cache);
    // Asked again (the frame after): the same answer, from what the search saw last time.
    let first = atlas.clone();
    atlas.fill(0);
    from_the_sprite(&layers, &mut atlas, &gains, &peak, &unknown, &mut cache);
    assert_eq!(atlas, first);
    assert!(!cache.entries.is_empty());
    let want = shaded(&gains, 2, [200, 100, 50]);
    assert!(texels(1).iter().all(|&(_, o)| atlas[o] == want));
    // No shade 1 painted around: the nearest painted colour, half as bright (shade 1's level to
    // shade 2's) where one lies within reach (its left column, 9 pixels away), else left as it
    // was (its right column, 16 away).
    let darker = shaded(&gains, 1, [100, 50, 25]);
    let t = texels(2);
    assert!((0..8).all(|y| atlas[t[y * 8].1] == darker));
    assert!((0..8).all(|y| atlas[t[y * 8 + 7].1] == 0));
    // Not an object (a world's picture): never coloured so.
    assert!(!layers.object.is_empty() && layers.object.iter().all(|&o| o));
}

/// Both eyes of the frame drawn with `wide` (the view), composed from the layers.
fn view_of(mut v: Vip, wide: Wide) -> [Vec<u32>; 2] {
    v.wide = wide;
    v.advance(FRAME_CYCLES - v.pos);
    v.advance(FRAME_CYCLES);
    while !v.frame_done {
        v.advance(1000);
    }
    let mut scene = Scene::default();
    v.scene(&mut scene);
    [Eye::Left, Eye::Right].map(|eye| crate::scene::compose_view(&scene, eye))
}

#[test]
fn a_whole_map_goes_on_beside_the_screen_as_a_scrolled_screen_shows_it() {
    use crate::scene::ViewRect;
    // Two worlds across the screen on maps 0 and 1 (map 1 every other cell blank: map 0 shows
    // through), each with its own place and source parallax; a window on map 2 (not whole)
    // inside the screen, which stays there.
    let neg = |x: i32| x as u16;
    let scene = |mx0: i32, mx1: i32| {
        let mut v = setup();
        for i in 0..4096usize {
            let cell = if i % 2 == 0 {
                0
            } else {
                2 | (i as u16 % 4) << 14
            };
            w16(&mut v, 0x2_2000 + i * 2, cell);
            w16(&mut v, 0x2_4000 + i * 2, 3 | 1 << 14);
        }
        world(
            &mut v,
            31,
            [0xc000, 0, 0, 0, neg(mx0), 1, 3, 383, 223, 0, 0],
        );
        world(
            &mut v,
            30,
            [0xc001, 0, 0, 40, neg(mx1), neg(-2), 0, 383, 100, 0, 0],
        );
        world(&mut v, 29, [0xc002, 100, 2, 60, 0, 0, 0, 63, 31, 0, 0]);
        world(&mut v, 28, [0x0040, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        v
    };
    let (mx0, mx1, m) = (500, 1200, 69usize);
    let d = m as i32;
    let view = ViewRect {
        x: -d as i16,
        w: (EYE_W + 2 * m) as u16,
    };
    let w = usize::from(view.w);
    let whole = |maps: Vec<u8>| Wide {
        view,
        whole: maps,
        ..Wide::default()
    };
    let plain = view_of(scene(mx0, mx1), Wide::default());
    // Beside the screen, what the screen shows scrolled there: its first columns scrolled left
    // by the margin, its last scrolled right; on the screen the plain picture.
    let left = view_of(scene(mx0 - d, mx1 - d), Wide::default());
    let right = view_of(scene(mx0 + d, mx1 + d), Wide::default());
    let got = view_of(scene(mx0, mx1), whole(vec![0, 1]));
    for e in 0..2 {
        for y in 0..EYE_H {
            let (row, at) = (&got[e][y * w..(y + 1) * w], y * EYE_W);
            assert_eq!(row[..m], left[e][at..at + m], "eye {e} row {y}: left");
            assert_eq!(
                row[m..m + EYE_W],
                plain[e][at..at + EYE_W],
                "eye {e} row {y}"
            );
            assert_eq!(
                row[m + EYE_W..],
                right[e][at + EYE_W - m..at + EYE_W],
                "eye {e} row {y}"
            );
        }
    }
    // Map 0 alone: map 1's world stops at the screen's edge (beside its rows only map 0 then).
    let both = got;
    let got = view_of(scene(mx0, mx1), whole(vec![0]));
    for e in 0..2 {
        for y in (0..40).chain(141..EYE_H) {
            let at = y * w;
            assert_eq!(got[e][at..at + w], both[e][at..at + w], "eye {e} row {y}");
        }
        let differ = (40..141)
            .flat_map(|y| (0..m).map(move |x| y * w + x))
            .filter(|&i| got[e][i] != both[e][i])
            .count();
        assert!(differ > 300, "eye {e}: map 1 beside the screen ({differ})");
    }
    // No whole map: nothing beside the screen.
    let got_none = view_of(scene(mx0, mx1), whole(Vec::new()));
    let bk = got_none[0][0];
    for e in 0..2 {
        for y in 0..EYE_H {
            let row = &got_none[e][y * w..(y + 1) * w];
            assert!(row[..m].iter().chain(&row[m + EYE_W..]).all(|&p| p == bk));
            let row = &got[e][y * w..(y + 1) * w];
            assert!(row[..m].iter().any(|&p| p != bk), "eye {e} row {y}: map 0");
        }
    }
}
