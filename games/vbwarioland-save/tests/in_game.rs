// SPDX-License-Identifier: MIT
//! The editor against the game: a save made here is loaded by the game (interpreted), which must
//! put every value where it keeps it and go on writing the file as valid. Needs the player's dump
//! in `orig/` (git-ignored); without it the test says so and passes.

use rc_runtime::{keypad, Machine};
use vbwlsave::{field, json, live_edit, LiveEdit, Record, Save};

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
fn the_game_loads_an_edited_file() {
    let Some(rom) = rom() else {
        eprintln!("no dump in orig/: skipped");
        return;
    };
    let mut save = Save::blank();
    let mut r = Record::new_file();
    let values = [
        ("events", 0x1f),
        ("coins", 12_345),
        ("lives", 7),
        ("stage", 3),
        ("time", 4_321),
    ];
    for (k, v) in values {
        r.set(field(k).unwrap(), v).unwrap();
    }
    save.put(1, &r).unwrap();
    save.set_header(Some(1), Some(2)).unwrap();

    // The same save through the JSON save: the game must not tell them apart.
    let (through_json, _) = json::from_json(&json::to_json(&save, &Default::default())).unwrap();
    let raw = run(rom.clone(), &save);
    let via = run(rom, &through_json);
    assert_eq!(
        raw.wram, via.wram,
        "the same memory after starting the file"
    );
    let differ: Vec<usize> = (0..raw.sram.len())
        .filter(|&i| raw.sram[i] != via.sram[i])
        .collect();
    assert!(
        differ.is_empty(),
        "the same next save: {:x?}",
        &differ[..differ.len().min(40)]
    );
    check(&raw, &r);
}

/// The game started with `save` through the precaution screen, the title and the file select into
/// file 1.
fn run(rom: Vec<u8>, save: &Save) -> Machine {
    let mut m = Machine::new(rom);
    m.sram.copy_from_slice(&save.bytes);
    // Start through the precaution screen, the title and the file select into file 1.
    for frame in 0..1500u32 {
        let start = (200..=1200)
            .step_by(200)
            .any(|f| (f..f + 5).contains(&frame));
        m.set_keys(keypad::SIGNATURE | if start { keypad::START } else { 0 });
        m.run_frame();
    }
    m
}

fn check(m: &Machine, r: &Record) {
    let w8 = |a: u32| m.wram[(a & 0xffff) as usize];
    let w16 = |a: u32| u16::from_le_bytes([w8(a), w8(a + 1)]);
    let w32 = |a: u32| u32::from(w16(a)) | u32::from(w16(a + 2)) << 16;
    assert_eq!(w32(field("coins").unwrap().wram), 12_345);
    assert_eq!(w16(field("lives").unwrap().wram), 7);
    assert_eq!(w8(field("stage").unwrap().wram), 3);
    assert_eq!(w32(field("events").unwrap().wram) & 0x1f, 0x1f);
    // The game has written file 1 back since, valid, with the same values and a later time.
    let back = Save::parse(&m.sram).unwrap();
    let got = back
        .record(1)
        .expect("file 1 valid after the game wrote it");
    for k in ["coins", "lives", "stage"] {
        assert_eq!(got.get(field(k).unwrap()), r.get(field(k).unwrap()), "{k}");
    }
    assert!(got.get(field("time").unwrap()) >= 4_321);
    assert_eq!(back.brightness(), 2);
}

#[test]
fn the_developer_menu_changes_the_running_game() {
    let Some(rom) = rom() else {
        eprintln!("no dump in orig/: skipped");
        return;
    };
    let mut save = Save::blank();
    save.put(1, &Record::new_file()).unwrap();
    save.set_header(Some(1), Some(3)).unwrap();
    let mut m = run(rom, &save);
    live_edit(&mut m.wram, &mut m.sram, LiveEdit::Coins(54_321)).unwrap();
    live_edit(&mut m.wram, &mut m.sram, LiveEdit::Lives(42)).unwrap();
    for _ in 0..300 {
        m.set_keys(keypad::SIGNATURE);
        m.run_frame();
    }
    // The game goes on with them, and its next save keeps them.
    let w8 = |a: u32| m.wram[(a & 0xffff) as usize];
    let w16 = |a: u32| u16::from_le_bytes([w8(a), w8(a + 1)]);
    let w32 = |a: u32| u32::from(w16(a)) | u32::from(w16(a + 2)) << 16;
    assert_eq!(w32(field("coins").unwrap().wram), 54_321);
    assert_eq!(w16(field("lives").unwrap().wram), 42);
    let back = Save::parse(&m.sram).unwrap().record(1).unwrap();
    assert_eq!(back.get(field("coins").unwrap()), 54_321);
    assert_eq!(back.get(field("lives").unwrap()), 42);
    // Without a begun file there is nothing to change.
    let mut blank = Save::blank();
    let mut w = vec![0u8; 0x1_0000];
    assert!(live_edit(&mut w, &mut blank.bytes, LiveEdit::Coins(1)).is_err());
}
