// SPDX-License-Identifier: MIT
//! The developer menu's TELEPORT TO against the game: from any moment, the console starts again
//! and goes into the room asked (the first stage, a save point with the stage reached it sets).
//! Needs the player's dump in `orig/` (git-ignored); without it the test says so and passes.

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
fn teleport_goes_into_the_room() {
    let Some(rom) = rom() else {
        eprintln!("no dump in orig/: skipped");
        return;
    };
    let w32 = |m: &rc_runtime::Machine, a: usize| {
        u32::from_le_bytes(m.wram[a..a + 4].try_into().unwrap())
    };
    for (room, stage) in [(31, 0u8), (43, 5), (63, 13)] {
        let mut m = rc_runtime::Machine::new(rom.clone());
        // From the middle of the title sequence, an empty cartridge RAM.
        for _ in 0..300 {
            m.run_frame();
        }
        vbwarioland::teleport(&mut m, room).unwrap();
        // The room the game is in (0x0500_B970), the stage reached (0x0500_B985); the first
        // stage's start is a level running (mode 70, 0x0500_B96C).
        if room == 31 {
            assert_eq!(w32(&m, 0xb96c), 70, "room 31: a level running");
        } else {
            assert_eq!(w32(&m, 0xb970), room, "room {room}");
        }
        assert_eq!(m.wram[0xb985], stage, "room {room}: the stage reached");
    }
}
