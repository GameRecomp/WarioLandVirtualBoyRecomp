// SPDX-License-Identifier: MIT
//! The level beside the screen, for a view wider than the screen (docs/RENDERING.md, "Wider
//! views"; the game's level layout in docs/RESEARCH.md, "Wider views").
//!
//! Each of a level's planes is a world on a BG map of 512 × 512 pixels, used as a ring the game
//! fills one or two cells ahead of the screen. The whole plane is described by a *layer*: a block
//! map (a byte per block), a table of blocks (2 × 2 or 4 × 4 cells each) and the map's size. The
//! game builds the ring's columns from it; here the columns beside the screen are built the same
//! way, so the view shows the level as far as it goes. Each plane's layer comes from the room's
//! list of layers, found by the layers that agree with what the worlds show on screen.
//!
//! The title's planes (the hills, the clouds) are whole in their BG maps, which wrap at 512
//! pixels: beside the screen they are the maps as the VIP would show them on a wider screen.
//!
//! The game makes, keeps and draws its objects only near the screen; [`Objects`] widens those
//! limits by the view's margin (a change to the game, part of the wider view, as
//! WarioLand3Recomp's: enemies are made and kept as far as the view reaches).
//!
//! Shared by the window (this crate) and the browser player (`games/vbwarioland-web`, by path):
//! it uses the runtime and the hardware only.

use rc_hw::scene::{ViewRect, EYE_W};
use rc_hw::vip::{Plane, Wide};
use rc_runtime::{Machine, Patch};

/// Where the game keeps the layers whose block map lives in WRAM (blocks that break): four of
/// 40 bytes.
const WRAM_LAYERS: u32 = 0x0500_7f0c;
const LAYER_SIZE: u32 = 40;

/// A level plane's layout, as the game's descriptor gives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Layer {
    /// Where the descriptor is (it names the layer).
    at: u32,
    /// Cells across and down a block: 2 or 4.
    block: i32,
    /// The block map (a byte per block, row by row) and the blocks' cells.
    map: u32,
    table: u32,
    /// Blocks across and down.
    across: i32,
    down: i32,
}

impl Layer {
    /// The descriptor at `at`, if it looks like one: a block size, the map and the table in ROM or
    /// WRAM, a size, and the game's four column buffers in WRAM.
    fn read(m: &Machine, at: u32) -> Option<Layer> {
        let block = match read8(m, at)? as i8 {
            2 | -2 => 2,
            4 | -4 => 4,
            _ => return None,
        };
        let map = read32(m, at + 4)?;
        let table = read32(m, at + 8)?;
        let across = i32::from(read16(m, at + 12)?);
        let down = i32::from(read16(m, at + 14)?);
        let buffers = (0..4).all(|i| {
            read32(m, at + 16 + i * 4).is_some_and(|b| (0x0500_6000..0x0500_8000).contains(&b))
        });
        let readable = |a: u32| read8(m, a).is_some();
        (buffers
            && (1..=1024).contains(&across)
            && (1..=1024).contains(&down)
            && readable(map)
            && readable(table))
        .then_some(Layer {
            at,
            block,
            map,
            table,
            across,
            down,
        })
    }

    /// The cell at column `col` and row `row` of the plane (8-pixel cells), none outside it.
    fn cell(&self, m: &Machine, col: i32, row: i32) -> Option<u16> {
        let b = self.block;
        if col < 0 || row < 0 || col >= self.across * b || row >= self.down * b {
            return None;
        }
        let index = read8(m, self.map + ((row / b) * self.across + col / b) as u32)?;
        let at = (row % b) * b + col % b;
        read16(m, self.table + ((i32::from(index) * b * b + at) * 2) as u32)
    }

    /// The plane's width in pixels.
    fn width(&self) -> i32 {
        self.across * self.block * 8
    }
}

/// A byte, halfword or word of ROM (any mirror) or WRAM; none elsewhere.
fn read8(m: &Machine, a: u32) -> Option<u8> {
    match a >> 24 {
        0x05 => m.wram.get((a & 0xffff) as usize).copied(),
        0x07 | 0xff => {
            let mask = m.rom.len().checked_sub(1)?;
            m.rom.get(a as usize & mask).copied()
        }
        _ => None,
    }
}

fn read16(m: &Machine, a: u32) -> Option<u16> {
    Some(u16::from(read8(m, a)?) | u16::from(read8(m, a + 1)?) << 8)
}

fn read32(m: &Machine, a: u32) -> Option<u32> {
    Some(u32::from(read16(m, a)?) | u32::from(read16(m, a + 2)?) << 16)
}

/// A world's place as the VIP reads it (its attributes in VRAM).
#[derive(Debug, Clone, Copy)]
struct World {
    map: u8,
    gx: i32,
    gp: i32,
    mx: i32,
    mp: i32,
    my: i32,
    width: i32,
    height: i32,
}

impl World {
    /// The worlds that could be a level's plane: normal or H-bias backgrounds on one 512 × 512
    /// map, across the whole screen.
    fn planes(m: &Machine) -> Vec<World> {
        let vram = &m.vip.vram;
        let hw = |a: usize| u16::from_le_bytes([vram[a], vram[a + 1]]);
        let sext = |v: u16, bits: u32| i32::from((v << (16 - bits)) as i16) >> (16 - bits);
        let mut out = Vec::new();
        for w in (0..32usize).rev() {
            let a = 0x3_d800 + w * 32;
            let head = hw(a);
            if head & 0x40 != 0 {
                break;
            }
            let field = |i: usize| hw(a + i * 2);
            let world = World {
                map: (head & 15) as u8,
                gx: sext(field(1), 10),
                gp: sext(field(2), 10),
                // The game keeps the whole place in the halfword (levels wider than the 13 bits
                // the VIP reads, which it wraps at 512 anyway).
                mx: i32::from(field(4) as i16),
                mp: sext(field(5), 15),
                my: i32::from(field(6) as i16),
                width: sext(field(7), 13) + 1,
                height: sext(field(8), 16) + 1,
            };
            let across = (0..2).all(|s| {
                let x0 = world.gx + (2 * s - 1) * world.gp;
                x0 <= 0 && x0 + world.width >= EYE_W as i32
            });
            if head & 0xc000 != 0 && (head >> 12) & 3 < 2 && head & 0x0f00 == 0 && across {
                out.push(world);
            }
        }
        out
    }

    /// The columns of its plane both eyes show on screen (with a cell's margin).
    fn screen_columns(&self) -> std::ops::Range<i32> {
        let left = self.mx + self.mp.abs() - self.gx + self.gp.abs();
        let right = self.mx - self.mp.abs() - self.gx - self.gp.abs() + EYE_W as i32;
        (left.div_euclid(8) + 1)..(right.div_euclid(8) - 1)
    }

    /// The plane's rows (8-pixel cells) the world shows: the BG map holds row `r` in its row
    /// `r mod 64` (a ring, down as across).
    fn rows(&self) -> std::ops::Range<i32> {
        self.my.div_euclid(8)..(self.my + self.height + 7).div_euclid(8)
    }

    /// Whether `layer` holds what the world's BG map shows on screen: none when it does not;
    /// true when cells drawn agree (a wrong layer would have to agree in every cell of the
    /// screen), false when only blank ones do (they agree with any layer blank there).
    fn agrees(&self, m: &Machine, layer: &Layer) -> Option<bool> {
        let vram = &m.vip.vram;
        let base = 0x2_0000 + usize::from(self.map) * 0x2000;
        let rows = self.rows();
        let (mut same, mut drawn, mut differ, mut total) = (0, 0, 0, 0);
        for col in self.screen_columns() {
            for row in rows.clone() {
                let Some(want) = layer.cell(m, col, row) else {
                    continue;
                };
                let a = base + (row.rem_euclid(64) as usize * 64 + col.rem_euclid(64) as usize) * 2;
                let got = u16::from_le_bytes([vram[a], vram[a + 1]]);
                total += 1;
                if got == want {
                    same += 1;
                    drawn += usize::from(want & 0x7ff != 0x7ff);
                } else {
                    differ += 1;
                    // Some cells may change while the game works (a block breaking): a few.
                    if differ > 4 + total / 32 {
                        return None;
                    }
                }
            }
        }
        (same >= 32 && differ <= same / 32).then_some(drawn >= 1)
    }
}

/// What the wider view knows of the level: the layers there are, and which one each BG map showed
/// (by map: a plane keeps its map while the game puts other worlds before it, which renumbers the
/// worlds).
#[derive(Debug, Clone, Default)]
pub struct Surroundings {
    /// Every layer in the ROM, found by its descriptor's shape once.
    rom_layers: Vec<Layer>,
    /// Per descriptor (the ROM's and the four in WRAM), the words in the ROM that name it: the
    /// rooms' lists of layers.
    lists: std::collections::HashMap<u32, Vec<u32>>,
    /// The room's list of layers (where it starts in the ROM), while it fits.
    room: Option<u32>,
    /// The frame from which to look for a room's list again after none was found.
    room_retry: u32,
    /// Per BG map, the layer it showed last (rooms without a list).
    seen: [Option<u32>; 16],
    /// Per BG map, the frame from which to look for its layer again after none was found (a
    /// status bar, a screen without a level: looked for every [`RETRY`] frames).
    retry: [u32; 16],
    frame: u32,
    /// The BG maps that hold their whole plane (the title's), with what they held as the title
    /// showed them.
    whole: Vec<(u8, Vec<u8>)>,
}

/// The game's mode (title, file select, a stage…): docs/RESEARCH.md, "The game's rooms".
const MODE: u32 = 0x0500_b96c;
/// The title's mode: its planes are whole in their BG maps (docs/RESEARCH.md, "Wider views").
const TITLE: u32 = 2;

/// A BG map's 64 × 64 cells in VRAM.
fn bg_map(m: &Machine, map: u8) -> &[u8] {
    &m.vip.vram[0x2_0000 + usize::from(map & 15) * 0x2000..][..0x2000]
}

/// Where the game keeps the room's planes, in the order of the room's list of layers: 24 bytes
/// each, the BG map in the low 4 bits of the first halfword, its top bits set while in use.
const PLANES: u32 = 0x0500_7da4;
const PLANE_SIZE: u32 = 24;

/// Frames between two searches for the layer of a world that showed none.
const RETRY: u32 = 8;

impl Surroundings {
    /// Finds the level layers in the ROM (745 in the dump).
    pub fn new(m: &Machine) -> Surroundings {
        let rom_layers: Vec<Layer> = (0..m.rom.len() as u32 - LAYER_SIZE)
            .step_by(4)
            .filter_map(|o| Layer::read(m, 0x0700_0000 + o))
            .collect();
        let mask = m.rom.len() as u32 - 1;
        let mut lists: std::collections::HashMap<u32, Vec<u32>> = rom_layers
            .iter()
            .map(|l: &Layer| l.at)
            .chain((0..4).map(|k| WRAM_LAYERS + k * LAYER_SIZE))
            .map(|at| (at, Vec::new()))
            .collect();
        for o in (0..m.rom.len() as u32 - 3).step_by(4) {
            let v = read32(m, 0x0700_0000 + o).unwrap_or(0);
            let at = match v >> 24 {
                0x07 | 0xff => 0x0700_0000 | (v & mask),
                _ => v,
            };
            if let Some(words) = lists.get_mut(&at) {
                words.push(0x0700_0000 + o);
            }
        }
        Surroundings {
            rom_layers,
            lists,
            room: None,
            room_retry: 0,
            seen: [None; 16],
            retry: [0; 16],
            frame: 0,
            whole: Vec::new(),
        }
    }

    /// The wider view for the frame about to be drawn: `width` pixels wide (none: the screen),
    /// the screen in its middle unless that would show beyond the level's sides, and the planes
    /// beside the screen of every world that shows a level layer.
    pub fn wide(&mut self, m: &Machine, width: Option<u16>) -> Wide {
        let Some(width) = width.filter(|&w| usize::from(w) > EYE_W) else {
            self.seen = [None; 16];
            self.retry = [0; 16];
            self.room = None;
            self.room_retry = 0;
            self.whole.clear();
            return Wide::default();
        };
        self.frame = self.frame.wrapping_add(1);
        let w = i32::from(width);
        let worlds = World::planes(m);
        // The title: its planes are their BG maps, the screen in the view's middle; no level.
        let whole = self.whole_maps(m, &worlds);
        if !whole.is_empty() {
            self.seen = [None; 16];
            self.retry = [0; 16];
            self.room = None;
            return Wide {
                view: ViewRect {
                    x: (-(w - EYE_W as i32) / 2) as i16,
                    w: width,
                },
                whole,
                ..Wide::default()
            };
        }
        let mut planes = Vec::new();
        // The widest plane (the level itself, not a background behind it): its sides in screen
        // pixels.
        let mut sides: Option<(i32, i32, i32)> = None;
        // The room's list of layers names each plane's (the game keeps its planes in the list's
        // order, each with its BG map); without one, each world's own match.
        let found = match self.room_layers(m, &worlds) {
            Some(found) => found,
            None => worlds.iter().map(|x| self.layer_of(m, x)).collect(),
        };
        for (world, layer) in worlds.iter().zip(found) {
            let Some(layer) = layer else {
                continue;
            };
            // The rows the world shows and a cell's margin (it may scroll a little before the VIP
            // draws), each where the BG map would hold it; the columns beside the screen only
            // (on it the VIP draws the BG map).
            let rows = world.rows();
            let (top, down) = (rows.start - 8, (rows.len() as i32 + 16).min(64));
            let screen = world.screen_columns();
            let inside = screen.start + 4..screen.end - 4;
            // One plane a map (worlds that show the same map show the same plane), with the rows
            // of each: another world may show other rows of it (the stages' far backgrounds:
            // their upper rows plain, their lower ones with H-bias).
            if let Some(p) = planes.iter_mut().find(|p: &&mut Plane| p.map == world.map) {
                for (i, c) in p.cells.iter_mut().enumerate() {
                    let col = p.col0 + i as i32;
                    if inside.contains(&col) {
                        continue;
                    }
                    for row in top..top + down {
                        let slot = &mut c[row.rem_euclid(64) as usize];
                        if *slot == Plane::NONE {
                            if let Some(v) = layer.cell(m, col, row) {
                                *slot = v;
                            }
                        }
                    }
                }
                continue;
            }
            // The columns the view can show, either eye, with room for the world to scroll a
            // little before the VIP draws.
            let reach = world.mp.abs() + world.gp.abs() + 32;
            let first = (world.mx - world.gx - (w - EYE_W as i32) - reach).div_euclid(8);
            let last = (world.mx - world.gx + w + reach).div_euclid(8);
            let cells = (first..=last)
                .map(|col| {
                    let mut c = [Plane::NONE; 64];
                    if !inside.contains(&col) {
                        for row in top..top + down {
                            if let Some(v) = layer.cell(m, col, row) {
                                c[row.rem_euclid(64) as usize] = v;
                            }
                        }
                    }
                    c
                })
                .collect();
            planes.push(Plane {
                map: world.map,
                col0: first,
                cells,
            });
            let left = world.gx - world.mx;
            if sides.is_none_or(|s| layer.width() > s.2) {
                sides = Some((left, left + layer.width(), layer.width()));
            }
        }
        // A map no world shows forgets its layer, and is looked at as soon as it is back.
        for map in 0..16 {
            if !worlds.iter().any(|x| usize::from(x.map) == map) {
                self.seen[map] = None;
                self.retry[map] = 0;
            }
        }
        // The screen in the middle; at a level's side the view stops there and the screen moves
        // off the middle; a level narrower than the view in its middle.
        let middle = -(w - EYE_W as i32) / 2;
        let x = match sides {
            Some((left, right, _)) if right - left >= w => middle.clamp(left, right - w),
            Some((left, right, _)) => left - (w - (right - left)) / 2,
            None => middle,
        }
        .clamp(-(w - EYE_W as i32), 0);
        Wide {
            view: ViewRect {
                x: x as i16,
                w: width,
            },
            level: !planes.is_empty(),
            planes,
            whole: Vec::new(),
        }
    }

    /// The BG maps that hold their whole plane: the title's (the game's mode [`TITLE`]), which
    /// the game writes once and scrolls, each at its speed, without writing to them again, so
    /// that each map is its plane, wrapping at 512 pixels (docs/RESEARCH.md, "Wider views"); the
    /// VIP draws their worlds across the view. Only maps a world across the screen shows; kept
    /// after the title while a map stays as the title left it (the title fading out), dropped
    /// once the game writes to it.
    fn whole_maps(&mut self, m: &Machine, worlds: &[World]) -> Vec<u8> {
        let title = read32(m, MODE) == Some(TITLE);
        self.whole.retain(|(map, kept)| {
            worlds.iter().any(|x| x.map == *map) && (title || bg_map(m, *map) == &kept[..])
        });
        if title {
            for world in worlds {
                let now = bg_map(m, world.map);
                match self.whole.iter_mut().find(|k| k.0 == world.map) {
                    Some((_, kept)) => kept.copy_from_slice(now),
                    None => self.whole.push((world.map, now.to_vec())),
                }
            }
        }
        self.whole.iter().map(|k| k.0).collect()
    }

    /// A descriptor as the lists name it: the ROM's (any mirror) as `0x0700_0000` up, WRAM's as
    /// they are; none for anything else.
    fn descriptor(&self, m: &Machine, v: u32) -> Option<u32> {
        let at = match v >> 24 {
            0x07 | 0xff => 0x0700_0000 | (v & (m.rom.len() as u32 - 1)),
            0x05 => v,
            _ => return None,
        };
        self.lists.contains_key(&at).then_some(at)
    }

    /// The index of the room's plane shown in BG map `map`, as the game keeps its planes.
    fn plane_of(m: &Machine, map: u8) -> Option<u32> {
        (0..16)
            .map_while(|k| read16(m, PLANES + k * PLANE_SIZE).filter(|h| h & 0xc000 != 0))
            .position(|h| h & 15 == u16::from(map & 15))
            .map(|k| k as u32)
    }

    /// Each world's layer from the room's list of layers: the list the game set the room up
    /// with, found among the ROM's by the layers that agree with a world's drawn cells, and kept
    /// while it fits ([`Surroundings::fit`]). None without such a list.
    fn room_layers(&mut self, m: &Machine, worlds: &[World]) -> Option<Vec<Option<Layer>>> {
        let planes: Vec<Option<u32>> = worlds.iter().map(|x| Self::plane_of(m, x.map)).collect();
        if let Some(start) = self.room {
            if let Some((found, ..)) = self.fit(m, start, worlds, &planes) {
                return Some(found);
            }
            self.room = None;
        }
        if self.frame < self.room_retry {
            return None;
        }
        // The lists that name, at a world's plane, a layer agreeing with its drawn cells; the
        // one that fits best.
        let mut best: Option<(u32, usize, usize)> = None;
        for (world, &k) in worlds.iter().zip(&planes) {
            let Some(k) = k else { continue };
            let wram = (0..4).filter_map(|i| Layer::read(m, WRAM_LAYERS + i * LAYER_SIZE));
            let shown: Vec<Layer> = wram
                .chain(self.rom_layers.iter().copied())
                .filter(|l| world.agrees(m, l) == Some(true))
                .collect();
            for layer in shown {
                for &word in self.lists.get(&layer.at).into_iter().flatten() {
                    let Some(start) = word.checked_sub(4 * k) else {
                        continue;
                    };
                    if let Some((_, drawn, differ)) = self.fit(m, start, worlds, &planes) {
                        if best
                            .is_none_or(|b| (drawn, usize::MAX - differ) > (b.1, usize::MAX - b.2))
                        {
                            best = Some((start, drawn, differ));
                        }
                    }
                }
            }
            if best.is_some() {
                break;
            }
        }
        match best {
            Some((start, ..)) => {
                self.room = Some(start);
                self.fit(m, start, worlds, &planes).map(|f| f.0)
            }
            None => {
                self.room_retry = self.frame.wrapping_add(RETRY);
                None
            }
        }
    }

    /// How the list of layers at `start` fits the worlds (their planes `planes`): each world's
    /// layer if it agrees with what the world shows (a world whose entry does not, or names no
    /// layer, is no plane of the list: a status bar, a picture), the worlds whose drawn cells
    /// agree and those that disagree. None unless more agree with drawn cells than disagree.
    fn fit(
        &self,
        m: &Machine,
        start: u32,
        worlds: &[World],
        planes: &[Option<u32>],
    ) -> Option<(Vec<Option<Layer>>, usize, usize)> {
        let (mut drawn, mut differ) = (0, 0);
        let found = worlds
            .iter()
            .zip(planes)
            .map(|(world, k)| {
                let at = read32(m, start + 4 * (*k)?).and_then(|v| self.descriptor(m, v))?;
                let layer = Layer::read(m, at)?;
                match world.agrees(m, &layer) {
                    Some(d) => {
                        drawn += usize::from(d);
                        Some(layer)
                    }
                    None => {
                        differ += 1;
                        None
                    }
                }
            })
            .collect();
        (drawn > 0 && drawn > differ).then_some((found, drawn, differ))
    }

    /// The layer world `world` shows: the one its BG map showed before while the screen agrees,
    /// else the first that does, of the WRAM's and the ROM's.
    fn layer_of(&mut self, m: &Machine, world: &World) -> Option<Layer> {
        let i = usize::from(world.map & 15);
        if let Some(layer) = self.seen[i].and_then(|at| Layer::read(m, at)) {
            if world.agrees(m, &layer) == Some(true) {
                return Some(layer);
            }
        }
        if self.frame < self.retry[i] {
            return None;
        }
        let wram = (0..4).filter_map(|k| Layer::read(m, WRAM_LAYERS + k * LAYER_SIZE));
        let found = wram
            .chain(self.rom_layers.iter().copied())
            .find(|layer| world.agrees(m, layer) == Some(true));
        self.seen[i] = found.map(|l| l.at);
        if found.is_none() {
            self.retry[i] = self.frame.wrapping_add(RETRY);
        }
        found
    }
}

/// How a limit of the game's objects widens with a view's margin `m` (pixels beyond the screen on
/// a side; for drawing, all a side can have where the screen is off the view's middle).
#[derive(Debug, Clone, Copy)]
enum Widen {
    /// Where objects are drawn: the whole margin left or right.
    DrawLeft,
    DrawRight,
    /// A place left of the screen: `m` (rounded up to the block size) further left.
    Left(i32),
    /// A place right of the screen: further right.
    Right(i32),
    /// A count of blocks across: a block size's worth more on each side.
    Across(i32),
    /// A distance in blocks: as many more blocks as `m` takes.
    Blocks(i32),
}

impl Widen {
    fn apply(self, original: i32, m: i32, all: i32) -> i32 {
        let up = |b: i32| (m + b - 1) / b;
        match self {
            Widen::DrawLeft => original - all,
            Widen::DrawRight => original + all,
            Widen::Left(b) => original - up(b) * b,
            Widen::Right(b) => original + up(b) * b,
            Widen::Across(b) => original + 2 * up(b),
            Widen::Blocks(b) => original + up(b),
        }
    }
}

/// The game's limits for its objects, relative to the camera (docs/RESEARCH.md, "Wider views"):
/// the instruction, its immediate in the ROM, how it widens. Made beyond the screen, objects are
/// kept to a little further, so the widened limits keep that order.
const LIMITS: [(u32, i32, Widen); 55] = [
    // Drawn: an object's place on screen from -7 to 383; sprites the room's code draws (decor,
    // a sprite at a place of the level) from -32 to 416 and -16 to 400.
    (0xfff4_3024, -7, Widen::DrawLeft),
    (0xfff4_302c, 383, Widen::DrawRight),
    (0xfff5_27f2, -32, Widen::DrawLeft),
    (0xfff5_27fe, 416, Widen::DrawRight),
    (0xfff5_2950, -32, Widen::DrawLeft),
    (0xfff5_295c, 416, Widen::DrawRight),
    (0xfff5_a160, -16, Widen::DrawLeft),
    (0xfff5_a170, 400, Widen::DrawRight),
    // Seen (the kind's top bit, which objects drawn as worlds need to be shown at all, the
    // spiked balls): the object's place plus its extent on the screen below 384 as it runs
    // (above 0: [`SEEN_LEFT`]), from -32 to 511 as it is made and as some kinds run.
    (0xfff8_2950, 384, Widen::DrawRight),
    (0xfff8_2ef0, -32, Widen::DrawLeft),
    (0xfff8_2ede, 511, Widen::DrawRight),
    (0xfff8_2c4a, -32, Widen::DrawLeft),
    (0xfff8_2c3e, 511, Widen::DrawRight),
    // Kept: within 3 (in a level), 8 or 12 blocks of 32 pixels beyond the screen...
    (0xfff8_1e36, 3, Widen::Blocks(32)),
    (0xfff8_1e4c, 8, Widen::Blocks(32)),
    (0xfff8_1e52, 12, Widen::Blocks(32)),
    // ... or of 16 pixels.
    (0xfff8_1f20, 3, Widen::Blocks(16)),
    (0xfff8_1f36, 8, Widen::Blocks(16)),
    (0xfff8_1f3c, 12, Widen::Blocks(16)),
    // Made from the level's blocks of 32 pixels: the grid around the screen when a room starts
    // (from 64 pixels left, 17 blocks across), the column coming into reach right and left, the
    // row below and above.
    (0xfff8_6c10, -64, Widen::Left(32)),
    (0xfff8_6cbe, -64, Widen::Left(32)),
    (0xfff8_6ca8, 14, Widen::Across(32)),
    (0xfff8_6de4, 448, Widen::Right(32)),
    (0xfff8_6ea4, -64, Widen::Left(32)),
    (0xfff8_6f64, -64, Widen::Left(32)),
    (0xfff8_6fe8, 14, Widen::Across(32)),
    (0xfff8_7024, -64, Widen::Left(32)),
    (0xfff8_70a8, 14, Widen::Across(32)),
    // The same for blocks of 16 pixels (from 32 pixels left, 29 across).
    (0xfff8_6d04, -32, Widen::Left(16)),
    (0xfff8_6d9a, -32, Widen::Left(16)),
    (0xfff8_6d86, 26, Widen::Across(16)),
    (0xfff8_70de, 416, Widen::Right(16)),
    (0xfff8_7196, -32, Widen::Left(16)),
    (0xfff8_724e, -32, Widen::Left(16)),
    (0xfff8_72cc, 26, Widen::Across(16)),
    (0xfff8_7306, -32, Widen::Left(16)),
    (0xfff8_7384, 26, Widen::Across(16)),
    // A breaking block's animation (else the block changes at once).
    (0xfff5_a35a, -32, Widen::Left(1)),
    (0xfff5_a366, 416, Widen::Right(1)),
    (0xfff5_a406, -32, Widen::Left(1)),
    (0xfff5_a412, 416, Widen::Right(1)),
    // Kinds of objects that end themselves off the screen (their place on it: x minus the
    // camera, or the object's halfword at +14 that holds it), or turn round 64 pixels beyond it.
    (0xfffb_2e50, -16, Widen::Left(1)),
    (0xfffb_2e44, 400, Widen::Right(1)),
    (0xfffb_2fd4, -16, Widen::Left(1)),
    (0xfffb_2fc8, 400, Widen::Right(1)),
    (0xfffb_afba, -16, Widen::Left(1)),
    (0xfffb_afae, 400, Widen::Right(1)),
    (0xfff7_25d2, -32, Widen::Left(1)),
    (0xfff7_25f0, 416, Widen::Right(1)),
    (0xfffb_7736, -64, Widen::Left(1)),
    (0xfffb_7806, 447, Widen::Right(1)),
    (0xfffb_810e, -64, Widen::Left(1)),
    (0xfffb_81de, 447, Widen::Right(1)),
    (0xfffb_90fe, -64, Widen::Left(1)),
    (0xfffb_91ce, 447, Widen::Right(1)),
];

/// Where the game decides whether an object is seen as it runs (`0xFFF82950`): its place plus
/// its extent must lie below 384 (an immediate, in [`LIMITS`]) and above 0 (a sum's sign, no
/// immediate): the place, in r6 there and unused after, is moved right by the view's margin
/// just before.
const SEEN_LEFT: u32 = 0xfff8_2960;

/// The game's objects in a wider view: made, kept and drawn as far as the view reaches (a change
/// to the game; with the screen's view, none).
#[derive(Debug, Clone, Default)]
pub struct Objects {
    /// The margin the limits are widened for now.
    margin: i32,
    /// The limits found in the ROM as expected (none: the change is not made).
    limits: Vec<(u32, i32, Widen)>,
}

impl Objects {
    /// Checks the limits against the ROM.
    pub fn new(m: &mut Machine) -> Objects {
        let limits = LIMITS.to_vec();
        let seen = m.instruction(SEEN_LEFT);
        let ok = limits.iter().all(|&(pc, v, _)| m.instruction(pc).imm == v)
            && (seen.op, seen.reg1, seen.reg2) == (rc_runtime::Op::Add, 6, 11);
        if !ok {
            eprintln!("wide: the objects' limits are not where expected: objects stay as they are");
        }
        Objects {
            margin: 0,
            limits: if ok { limits } else { Vec::new() },
        }
    }

    /// Widens the limits for a view `width` pixels wide (none: the original's): objects are made
    /// and kept as far beyond the view's sides (the screen in its middle) as the original's
    /// beyond the screen's, and drawn as far as the view can reach.
    pub fn set(&mut self, m: &mut Machine, width: Option<u16>) {
        let margin = width.map_or(0, |w| (i32::from(w) - EYE_W as i32).max(0));
        let want = if margin == 0 || self.limits.is_empty() {
            0
        } else {
            self.limits.len() + 1
        };
        if margin == self.margin && m.patches().len() == want {
            return;
        }
        if margin != self.margin {
            match width.filter(|_| margin > 0) {
                Some(w) => eprintln!(
                    "wide view: {w} pixels; objects made and kept {} pixels further out",
                    (margin + 1) / 2
                ),
                None => eprintln!("wide view: off (the screen's shape)"),
            }
        }
        self.margin = margin;
        let mut list: Vec<(u32, Patch)> = Vec::new();
        if want > 0 {
            list.extend(
                self.limits.iter().map(|&(pc, v, w)| {
                    (pc, Patch::Immediate(w.apply(v, (margin + 1) / 2, margin)))
                }),
            );
            list.push((SEEN_LEFT, Patch::AddToRegister(6, margin)));
        }
        m.set_patches(&list);
    }
}
