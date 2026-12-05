// SPDX-License-Identifier: MIT
//! Text drawn again from an outline font (docs/RENDERING.md, "Outline font"; not the original).
//!
//! A game draws its digits and letters from characters; a glyph table, the game's, names which
//! characters make which letter, by the key of their bytes (`rc_colorpack::tile_key`: FNV-1a over the
//! 16 bytes) and how they are flipped, a letter possibly made of several cells
//! (8 × 16 digits). The VIP finds such letters in the worlds it draws, and the scene gives each one
//! as a [`Glyph`]: where its ink is and in which colours (the colour pack's, else the original's),
//! for the renderer to draw from the font at the window's resolution over its cells filled with
//! the letter's background colour.

use std::collections::HashMap;

/// A cell's flip: BG cell bits 13 (horizontal) and 12 (vertical), as `0b10` and `0b01`.
pub const H: u8 = 2;
pub const V: u8 = 1;

/// A letter: the cells it is made of, row by row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub ch: char,
    pub cols: u8,
    pub rows: u8,
    /// Key and flip of each cell, row by row.
    pub cells: Vec<(u32, u8)>,
}

/// A game's glyph table.
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub entries: Vec<Entry>,
    /// The entries by their first cell (key, flip).
    first: HashMap<(u32, u8), Vec<u16>>,
    /// Every key the table uses.
    keys: std::collections::HashSet<u32>,
}

impl Table {
    /// Lines of `<cells> = <character>`: cells left to right, rows split by `/`, each cell a key
    /// in hex with `:h`, `:v` or `:hv` when flipped; `#` starts a comment.
    pub fn parse(text: &str) -> Result<Table, String> {
        let mut t = Table::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let err = |what: &str| format!("glyph table line {}: {what}", n + 1);
            let (cells, ch) = line.rsplit_once('=').ok_or_else(|| err("no `=`"))?;
            let ch = ch.trim();
            let mut chars = ch.chars();
            let ch = match (chars.next(), chars.next()) {
                (Some(c), None) => c,
                _ => return Err(err("one character after `=`")),
            };
            let mut rows: Vec<Vec<(u32, u8)>> = Vec::new();
            for row in cells.split('/') {
                let mut r = Vec::new();
                for cell in row.split_whitespace() {
                    let (k, flip) = cell.split_once(':').unwrap_or((cell, ""));
                    let k = u32::from_str_radix(k, 16).map_err(|_| err("a key in hex"))?;
                    let flip = match flip {
                        "" => 0,
                        "h" => H,
                        "v" => V,
                        "hv" | "vh" => H | V,
                        _ => return Err(err("a flip: h, v or hv")),
                    };
                    r.push((k, flip));
                }
                rows.push(r);
            }
            let cols = rows[0].len();
            if cols == 0 || rows.iter().any(|r| r.len() != cols) || cols > 8 || rows.len() > 8 {
                return Err(err("rows of the same number of cells (1 to 8)"));
            }
            let entry = Entry {
                ch,
                cols: cols as u8,
                rows: rows.len() as u8,
                cells: rows.concat(),
            };
            t.keys.extend(entry.cells.iter().map(|c| c.0));
            t.first
                .entry(entry.cells[0])
                .or_default()
                .push(t.entries.len() as u16);
            t.entries.push(entry);
        }
        Ok(t)
    }

    /// Whether a cell of this key is part of any letter.
    pub fn has(&self, key: u32) -> bool {
        self.keys.contains(&key)
    }

    /// The letters whose first cell is this one.
    pub fn starting(&self, key: u32, flip: u8) -> &[u16] {
        self.first.get(&(key, flip)).map_or(&[], Vec::as_slice)
    }
}

/// A letter found in a frame, to be drawn from the outline font: its ink's box on screen (without
/// parallax, as a [`crate::scene::Quad`]'s place) and how the quad it lies in is placed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    pub ch: char,
    /// The ink's box: the pixels of the letter's brightest shade (and its shadow).
    pub x: i16,
    pub y: i16,
    pub w: u8,
    pub h: u8,
    /// The quad it lies in, by its place in the atlas (drawn right after it), and its depth.
    pub u: u16,
    pub v: u16,
    pub parallax: i16,
    pub eyes: u8,
    pub layers_shift: i16,
    /// Colours (`0xAABBGGRR`, alpha 0: none): the letter, its shadow one pixel to the right, its
    /// outline one pixel around.
    pub ink: u32,
    pub shadow: u32,
    pub outline: u32,
    /// Its background, and its cells in the atlas (x, y, w, h), which the renderer fills with it
    /// under the letter (the scene's atlas keeps the game's pixels: `compose` is the original).
    pub paper: u32,
    pub cells: [u16; 4],
    /// Where it was a frame before, from where it is (smooth motion: its quad's step and its
    /// content's scrolling).
    pub motion: [i8; 2],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_of_cells() {
        let t = Table::parse(
            "# digits\n0000000a / 0000000b = 1\n0c 0c:h / 0c:v 0c:hv = ×  # times\n\n0d = :",
        )
        .unwrap();
        assert_eq!(t.entries.len(), 3);
        assert_eq!(t.entries[0].ch, '1');
        assert_eq!((t.entries[0].cols, t.entries[0].rows), (1, 2));
        assert_eq!(
            t.entries[1].cells,
            vec![(12, 0), (12, H), (12, V), (12, H | V)]
        );
        assert_eq!(t.starting(12, 0), &[1]);
        assert!(t.starting(12, H).is_empty());
        assert!(t.has(11) && !t.has(14));
        assert!(Table::parse("0a 0b / 0c = 1").is_err());
        assert!(Table::parse("zz = 1").is_err());
        assert!(Table::parse("0a = 12").is_err());
    }
}
