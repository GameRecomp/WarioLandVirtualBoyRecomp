// SPDX-License-Identifier: MIT
//! The level beside the screen, for a view wider than the screen (docs/RENDERING.md, "Wider
//! views"; the game's level layout in docs/RESEARCH.md, "Wider views").
//!
//! Each of a level's planes is a world on a BG map of 512 × 512 pixels, used as a ring the game
//! fills one or two cells ahead of the screen. The whole plane is described by a *layer*: a block
//! map (a byte per block), a table of blocks (2 × 2 or 4 × 4 cells each) and the map's size. The
//! game builds the ring's columns from it; here the columns beside the screen are built the same
//! way, so the view shows the level as far as it goes. Which layer a world shows is found by
//! comparing the cells on screen with each layer's (the game keeps no list of them where it could
//! be read), and kept while they agree. The game's state is only read.
//!
//! Shared by the window (this crate) and the browser player (`games/vbwarioland-web`, by path):
//! it uses the runtime and the hardware only.

use rc_hw::scene::{ViewRect, EYE_W};
use rc_hw::vip::{Plane, Wide};
use rc_runtime::Machine;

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
    index: u8,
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
                index: w as u8,
                map: (head & 15) as u8,
                gx: sext(field(1), 10),
                gp: sext(field(2), 10),
                mx: sext(field(4), 13),
                mp: sext(field(5), 15),
                my: sext(field(6), 13),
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

    /// Whether `layer` holds what the world's BG map shows on screen.
    fn shows(&self, m: &Machine, layer: &Layer) -> bool {
        let vram = &m.vip.vram;
        let base = 0x2_0000 + usize::from(self.map) * 0x2000;
        let rows = self.rows();
        let (mut same, mut drawn, mut differ, mut total) = (0, 0, 0, 0);
        for col in self.screen_columns().step_by(2) {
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
                        return false;
                    }
                }
            }
        }
        same >= 32 && drawn >= 8 && differ <= same / 32
    }
}

/// What the wider view knows of the level: the layers there are, and which one each world showed.
#[derive(Debug, Clone, Default)]
pub struct Surroundings {
    /// Every layer in the ROM, found by its descriptor's shape once.
    rom_layers: Vec<Layer>,
    /// Per world, the layer it showed last.
    seen: [Option<u32>; 32],
    /// Per world, the frame from which to look for its layer again after none was found (a
    /// status bar, a screen without a level: looked for every [`RETRY`] frames).
    retry: [u32; 32],
    frame: u32,
}

/// Frames between two searches for the layer of a world that showed none.
const RETRY: u32 = 8;

impl Surroundings {
    /// Finds the level layers in the ROM (745 in the dump).
    pub fn new(m: &Machine) -> Surroundings {
        let rom_layers = (0..m.rom.len() as u32 - LAYER_SIZE)
            .step_by(4)
            .filter_map(|o| Layer::read(m, 0x0700_0000 + o))
            .collect();
        Surroundings {
            rom_layers,
            seen: [None; 32],
            retry: [0; 32],
            frame: 0,
        }
    }

    /// The wider view for the frame about to be drawn: `width` pixels wide (none: the screen),
    /// the screen in its middle unless that would show beyond the level's sides, and the planes
    /// beside the screen of every world that shows a level layer.
    pub fn wide(&mut self, m: &Machine, width: Option<u16>) -> Wide {
        let Some(width) = width.filter(|&w| usize::from(w) > EYE_W) else {
            self.seen = [None; 32];
            self.retry = [0; 32];
            return Wide::default();
        };
        self.frame = self.frame.wrapping_add(1);
        let w = i32::from(width);
        let mut planes = Vec::new();
        // The widest plane (the level itself, not a background behind it): its sides in screen
        // pixels.
        let mut sides: Option<(i32, i32, i32)> = None;
        let worlds = World::planes(m);
        for world in &worlds {
            let Some(layer) = self.layer_of(m, world) else {
                continue;
            };
            // The columns the view can show, either eye, with room for the world to scroll a
            // little before the VIP draws.
            let reach = world.mp.abs() + world.gp.abs() + 32;
            let first = (world.mx - world.gx - (w - EYE_W as i32) - reach).div_euclid(8);
            let last = (world.mx - world.gx + w + reach).div_euclid(8);
            // The rows the world shows and a cell's margin (it may scroll a little before the VIP
            // draws), each where the BG map would hold it; the columns beside the screen only
            // (on it the VIP draws the BG map).
            let rows = world.rows();
            let (top, down) = (rows.start - 8, (rows.len() as i32 + 16).min(64));
            let screen = world.screen_columns();
            let inside = screen.start + 4..screen.end - 4;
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
                world: world.index,
                map: world.map,
                col0: first,
                cells,
            });
            let left = world.gx - world.mx;
            if sides.is_none_or(|s| layer.width() > s.2) {
                sides = Some((left, left + layer.width(), layer.width()));
            }
        }
        // A world gone forgets its layer, and is looked at as soon as it is back.
        for index in 0..32 {
            if !worlds.iter().any(|x| usize::from(x.index) == index) {
                self.seen[index] = None;
                self.retry[index] = 0;
            }
        }
        // The screen in the middle; at a level's side the view stops there and the screen moves
        // off the middle, unless the level is narrower than the view.
        let middle = -(w - EYE_W as i32) / 2;
        let x = match sides {
            Some((left, right, _)) if right - left >= w => {
                middle.clamp(left, right - w).clamp(-(w - EYE_W as i32), 0)
            }
            _ => middle,
        };
        Wide {
            view: ViewRect {
                x: x as i16,
                w: width,
            },
            level: !planes.is_empty(),
            planes,
        }
    }

    /// The layer world `world` shows: the one it showed before while the screen agrees, else the
    /// first that does, of the WRAM's and the ROM's.
    fn layer_of(&mut self, m: &Machine, world: &World) -> Option<Layer> {
        let i = usize::from(world.index);
        if let Some(layer) = self.seen[i].and_then(|at| Layer::read(m, at)) {
            if world.shows(m, &layer) {
                return Some(layer);
            }
        }
        if self.frame < self.retry[i] {
            return None;
        }
        let wram = (0..4).filter_map(|k| Layer::read(m, WRAM_LAYERS + k * LAYER_SIZE));
        let found = wram
            .chain(self.rom_layers.iter().copied())
            .find(|layer| world.shows(m, layer));
        self.seen[i] = found.map(|l| l.at);
        if found.is_none() {
            self.retry[i] = self.frame.wrapping_add(RETRY);
        }
        found
    }
}
