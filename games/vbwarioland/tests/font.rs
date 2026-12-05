// SPDX-License-Identifier: MIT
//! The simple text from the outline font (`assets/glyphs.txt`, docs/RENDERING.md "Outline font"):
//! the table reads and the built-in font has its letters; at a save point with known totals the
//! VIP finds exactly those digits, in both eyes. Needs the player's dump in `orig/` (git-ignored)
//! for the second part; without it the test says so and passes.

fn rom() -> Option<Vec<u8>> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../orig");
    let path = std::fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vb")))?;
    std::fs::read(path).ok()
}

#[test]
fn the_table_and_the_font() {
    let t = vbwarioland::glyph_table();
    assert_eq!(t.entries.len(), 22);
    for e in &t.entries {
        assert!(
            rc_render::glyphs::font_has(e.ch),
            "the font lacks {:?}",
            e.ch
        );
    }
}

#[test]
fn a_save_points_totals_are_found() {
    let Some(rom) = rom() else {
        eprintln!("no dump in orig/: skipped");
        return;
    };
    let mut m = rc_runtime::Machine::new(rom);
    // File 1 at the first save point, with totals of every digit.
    vbwlsave::teleport(&mut m.sram, 33).unwrap();
    let mut save = vbwlsave::Save::parse(&m.sram).unwrap();
    let mut r = save.record(1).unwrap();
    r.set(vbwlsave::field("coins").unwrap(), 12_345).unwrap();
    let time = (9 * 3600 + 47 * 60 + 58) * 50;
    r.set(vbwlsave::field("time").unwrap(), time).unwrap();
    r.set(vbwlsave::field("lives").unwrap(), 60).unwrap();
    save.put(1, &r).unwrap();
    m.sram.copy_from_slice(&save.bytes);
    vbwarioland::teleport(&mut m, 33).unwrap();
    m.vip.text = Some(std::sync::Arc::new(vbwarioland::glyph_table()));
    for _ in 0..60 {
        m.run_frame();
    }
    let mut scene = rc_hw::scene::Scene::default();
    m.scene(&mut scene);
    for eye in [rc_hw::scene::eyes::LEFT, rc_hw::scene::eyes::RIGHT] {
        // Each row of letters, left to right.
        let mut g: Vec<_> = scene.glyphs.iter().filter(|g| g.eyes & eye != 0).collect();
        g.sort_by_key(|g| (g.y / 8, g.x));
        let mut rows: Vec<String> = Vec::new();
        let mut last = None;
        for g in g {
            if last != Some(g.y / 8) {
                rows.push(String::new());
                last = Some(g.y / 8);
            }
            rows.last_mut().unwrap().push(g.ch);
        }
        eprintln!("{rows:?}");
        // The totals (coins, time), then the status bar (lives, hearts, coins, time).
        assert_eq!(rows, ["123459:47:58", "6000000000:00"], "eye {eye}");
        for g in scene.glyphs.iter().filter(|g| g.ch.is_ascii_digit()) {
            assert!(
                g.ink >> 24 != 0 && (1..=7).contains(&g.w) && g.h == 10,
                "{g:?}"
            );
        }
    }
}
