// SPDX-License-Identifier: MIT
//! `vbwlsave`: shows and edits a Virtual Boy Wario Land save (the cartridge RAM the shell keeps as
//! `VBWarioLand.sav`). See `vbwlsave help`.

use std::path::PathBuf;
use std::process::ExitCode;
use vbwlsave::{
    clock, describe, field, json, parse_number, parse_time, Error, Record, Save, BASES, COPIES,
    FIELDS, LEN,
};

const HELP: &str = "\
vbwlsave: a save editor for Virtual Boy Wario Land (VBWarioLand.json, or the raw VBWarioLand.sav,
64 KiB; every command reads both, and writes the format OUT's name says: .json, else raw)

  vbwlsave show SAVE                       the header and every file, with each copy's state
  vbwlsave set SAVE KEY=VALUE... (-o OUT | --in-place)
  vbwlsave new SAVE FILE (-o OUT | --in-place)     begin file 1-3 as the game does
  vbwlsave erase SAVE FILE (-o OUT | --in-place)   clear file 1-3 as the game does
  vbwlsave copy SAVE FROM TO (-o OUT | --in-place) one file over another
  vbwlsave fix SAVE (-o OUT | --in-place)  make every sum again
  vbwlsave sync SAVE (-o OUT | --in-place) the copy the game takes over all eight, per file
  vbwlsave dump SAVE FILE                  every byte of the file's record, with what it holds
  vbwlsave diff A B                        the values and bytes two saves differ in
  vbwlsave blank OUT                       a save with three empty files
  vbwlsave convert SAVE OUT                from one format into the other (by OUT's name)

KEY=VALUE (FILE.KEY, or KEY for file 1; each edit goes into all eight copies, sums made again):
  coins=N           0-99999, the coin total
  lives=N           0-99
  time=H:MM:SS      play time (or a number of frames, 1/50 s)
  stage=N           the stage reached (the number on the file's door)
  room=N            the room the file resumes in (31 the first stage, 33..63 odd the save points)
  mode=0|1          the switch that changes the gargoyle and the enemies (meaning open)
  b16..b21=N        the bytes not named yet
  byte.D=N          record byte D (0-31) of the file
  last=1|2|3        the file played last (header)
  brightness=0-5    the brightness (header)
  sram.OFFSET=N     any byte of the 64 KiB file, nothing made again (sram.0xf4=3)
  Numbers are decimal or 0x hexadecimal: 2.coins=500 3.stage=0x0a

--in-place keeps the old file as SAVE.bak.
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("vbwlsave: {e}");
            ExitCode::FAILURE
        }
    }
}

struct Opts {
    rest: Vec<String>,
    out: Option<PathBuf>,
    in_place: bool,
}

fn opts(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        rest: Vec::new(),
        out: None,
        in_place: false,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--out" => o.out = Some(it.next().ok_or("-o needs a file")?.into()),
            "--in-place" => o.in_place = true,
            _ => o.rest.push(a.clone()),
        }
    }
    Ok(o)
}

fn load(path: &str) -> Result<Save, String> {
    Ok(load_with_extra(path)?.0)
}

/// A save in either format, and the JSON save's `extra` (kept when it is written as JSON again).
fn load_with_extra(path: &str) -> Result<(Save, json::Extra), String> {
    let b = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    if json::is_json(&b) {
        let text = String::from_utf8(b).map_err(|e| format!("{path}: {e}"))?;
        return json::from_json(&text).map_err(|e| format!("{path}: {e}"));
    }
    Save::parse(&b)
        .map(|s| (s, json::Extra::default()))
        .map_err(|e| format!("{path}: {e}"))
}

/// `save` into `out`: the JSON save when its name ends in `.json` (with `src`'s `extra`, if it
/// had one), else the raw cartridge RAM.
fn write(save: &Save, src: &str, out: &std::path::Path) -> Result<(), String> {
    let is_json = out
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"));
    let bytes = if is_json {
        let extra = load_with_extra(src).map(|(_, e)| e).unwrap_or_default();
        json::to_json(save, &extra).into_bytes()
    } else {
        save.bytes.clone()
    };
    std::fs::write(out, bytes).map_err(|e| format!("{}: {e}", out.display()))
}

fn store(save: &Save, src: &str, o: &Opts) -> Result<(), String> {
    let out = match (&o.out, o.in_place) {
        (Some(p), false) => p.clone(),
        (None, true) => {
            let bak = format!("{src}.bak");
            std::fs::copy(src, &bak).map_err(|e| format!("{bak}: {e}"))?;
            PathBuf::from(src)
        }
        _ => return Err("say where: -o OUT or --in-place".into()),
    };
    write(save, src, &out)?;
    println!("{}", out.display());
    Ok(())
}

fn file_arg(s: Option<&String>) -> Result<usize, String> {
    s.and_then(|v| v.parse().ok())
        .filter(|n| (1..=3).contains(n))
        .ok_or_else(|| "a file: 1, 2 or 3".to_string())
}

fn show(save: &Save) {
    println!(
        "header: last file {}, brightness {}{}",
        save.last_file() + 1,
        save.brightness(),
        if save.header_valid() {
            ""
        } else {
            " (not valid: the game uses its defaults)"
        }
    );
    for n in 1..=3 {
        let copies = save.copies(n).unwrap();
        let marks: String = copies
            .iter()
            .map(|c| if c.valid { '+' } else { '-' })
            .collect();
        match save.chosen(n).unwrap() {
            Some(c) => {
                let same = copies
                    .iter()
                    .filter(|o| o.valid && o.record == c.record)
                    .count();
                println!(
                    "file {n} (copies {marks}, taken from 0x{:03x}, {same} of {COPIES} alike):",
                    c.at
                );
                print!("{}", describe(&c.record));
            }
            None => println!("file {n}: empty (copies {marks})"),
        }
    }
}

/// Applies `KEY=VALUE` to the save.
fn set(save: &mut Save, kv: &str) -> Result<(), String> {
    let (key, value) = kv
        .split_once('=')
        .ok_or_else(|| format!("{kv:?}: KEY=VALUE"))?;
    let num = |v: &str| parse_number(v).ok_or_else(|| format!("{kv}: not a number"));
    if let Some(off) = key.strip_prefix("sram.") {
        let o = num(off)? as usize;
        let v = num(value)?;
        if o >= save.bytes.len() || v > 255 {
            return Err(format!("{kv}: offset below 0x10000, value 0-255"));
        }
        save.bytes[o] = v as u8;
        return Ok(());
    }
    match key {
        "last" => {
            return save
                .set_header(Some(num(value)? as usize), None)
                .map_err(|e| e.to_string())
        }
        "brightness" => {
            return save
                .set_header(None, Some(num(value)?.min(255) as u8))
                .map_err(|e| e.to_string())
        }
        _ => {}
    }
    let (n, key) = match key.split_once('.') {
        Some((f, k)) if f.len() == 1 && f.as_bytes()[0].is_ascii_digit() => {
            (file_arg(Some(&f.to_string()))?, k)
        }
        _ => (1, key),
    };
    let mut r = save.record(n).map_err(|e| e.to_string())?;
    if let Some(d) = key.strip_prefix("byte.") {
        let d = num(d)? as usize;
        let v = num(value)?;
        if d >= LEN || v > 255 {
            return Err(format!("{kv}: byte 0-{}, value 0-255", LEN - 1));
        }
        r.0[d] = v as u8;
    } else {
        let f = field(key).ok_or_else(|| {
            format!(
                "{key}: not a key ({})",
                FIELDS.iter().map(|f| f.key).collect::<Vec<_>>().join(", ")
            )
        })?;
        let v = if f.key == "time" {
            parse_time(value).ok_or_else(|| format!("{kv}: H:MM:SS or frames"))?
        } else {
            num(value)?
        };
        r.set(f, v).map_err(|e| e.to_string())?;
    }
    save.put(n, &r).map_err(|e| e.to_string())
}

fn dump(save: &Save, n: usize) -> Result<(), String> {
    let c = save
        .chosen(n)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| Error::Empty(n).to_string())?;
    println!(
        "file {n}, copy at 0x{:03x} (byte D at 0x{:03x} + 2*D; sum 0x{:08x}):",
        c.at, c.at, c.stored_sum
    );
    for (d, b) in c.record.0.iter().enumerate() {
        let what = FIELDS
            .iter()
            .find(|f| (f.at..f.at + f.len).contains(&d))
            .map_or("unused (0xff)".to_string(), |f| {
                if f.wram != 0 {
                    format!("{} (WRAM 0x{:08x})", f.key, f.wram + (d - f.at) as u32)
                } else {
                    f.key.to_string()
                }
            });
        println!("  {d:2} 0x{:03x}  {b:02x}  {what}", c.at + 2 * d);
    }
    Ok(())
}

fn diff(a: &Save, b: &Save) {
    for n in 1..=3 {
        match (a.record(n), b.record(n)) {
            (Ok(x), Ok(y)) => {
                for f in &FIELDS {
                    let (u, v) = (x.get(f), y.get(f));
                    if u != v {
                        let show = |w: u32| match f.key {
                            "time" => clock(w),
                            "room" => format!("{w}"),
                            _ => w.to_string(),
                        };
                        println!("file {n} {}: {} -> {}", f.key, show(u), show(v));
                    }
                }
            }
            (Err(_), Ok(_)) => println!("file {n}: begun"),
            (Ok(_), Err(_)) => println!("file {n}: cleared"),
            _ => {}
        }
    }
    for (what, o) in [
        ("last file", 0x0f0),
        ("header", 0x0f2),
        ("brightness", 0x0f4),
    ] {
        if a.bytes[o] != b.bytes[o] {
            println!("{what}: {} -> {}", a.bytes[o], b.bytes[o]);
        }
    }
    let other = (0..a.bytes.len())
        .filter(|&o| a.bytes[o] != b.bytes[o])
        .filter(|&o| {
            !BASES.iter().any(|&base| {
                (0..COPIES).any(|c| (base + c * 0x100..base + c * 0x100 + 0x48).contains(&o))
            }) && ![0x0f0, 0x0f2, 0x0f4].contains(&o)
        })
        .count();
    if other > 0 {
        println!("{other} other bytes differ (outside the files and the header)");
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let cmd = args.first().map(String::as_str).unwrap_or("help");
    let o = opts(&args[args.len().min(1)..])?;
    let path = o.rest.first().cloned().unwrap_or_default();
    match cmd {
        "show" => show(&load(&path)?),
        "set" => {
            let mut s = load(&path)?;
            if o.rest.len() < 2 {
                return Err("set SAVE KEY=VALUE...".into());
            }
            for kv in &o.rest[1..] {
                set(&mut s, kv)?;
            }
            store(&s, &path, &o)?;
        }
        "new" | "erase" => {
            let mut s = load(&path)?;
            let n = file_arg(o.rest.get(1))?;
            if cmd == "new" {
                s.put(n, &Record::new_file()).map_err(|e| e.to_string())?;
            } else {
                s.erase(n).map_err(|e| e.to_string())?;
            }
            store(&s, &path, &o)?;
        }
        "copy" => {
            let mut s = load(&path)?;
            let (from, to) = (file_arg(o.rest.get(1))?, file_arg(o.rest.get(2))?);
            let r = s.record(from).map_err(|e| e.to_string())?;
            s.put(to, &r).map_err(|e| e.to_string())?;
            store(&s, &path, &o)?;
        }
        "fix" | "sync" => {
            let mut s = load(&path)?;
            if cmd == "fix" {
                s.fix();
            } else {
                s.sync();
            }
            store(&s, &path, &o)?;
        }
        "dump" => dump(&load(&path)?, file_arg(o.rest.get(1))?)?,
        "diff" => diff(&load(&path)?, &load(o.rest.get(1).ok_or("diff A B")?)?),
        "blank" => {
            if path.is_empty() {
                return Err("blank OUT".into());
            }
            write(&Save::blank(), "", std::path::Path::new(&path))?;
            println!("{path}");
        }
        "convert" => {
            let out = o.rest.get(1).ok_or("convert SAVE OUT")?;
            write(&load(&path)?, &path, std::path::Path::new(out))?;
            println!("{out}");
        }
        _ => print!("{HELP}"),
    }
    Ok(())
}
