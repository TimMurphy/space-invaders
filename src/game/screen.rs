//! The 224x256 monochrome game screen.

use super::font;
use super::sprites::Sprite;

pub const W: i32 = 224;
pub const H: i32 = 256;

/// One byte per pixel, row-major: 0 is unlit, anything else is lit.
pub struct Screen {
    pub px: Vec<u8>,
}

impl Default for Screen {
    fn default() -> Self {
        Self::new()
    }
}

impl Screen {
    pub fn new() -> Self {
        Screen {
            px: vec![0; (W * H) as usize],
        }
    }

    pub fn clear(&mut self) {
        self.px.fill(0);
    }

    pub fn set(&mut self, x: i32, y: i32) {
        if (0..W).contains(&x) && (0..H).contains(&y) {
            self.px[(y * W + x) as usize] = 1;
        }
    }

    pub fn sprite(&mut self, s: &Sprite, x: i32, y: i32) {
        for (sx, sy) in s.pixels() {
            self.set(x + sx, y + sy);
        }
    }

    pub fn unset(&mut self, x: i32, y: i32) {
        if (0..W).contains(&x) && (0..H).contains(&y) {
            self.px[(y * W + x) as usize] = 0;
        }
    }

    pub fn clear_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        for yy in y..y + h {
            for xx in x..x + w {
                self.unset(xx, yy);
            }
        }
    }

    pub fn get(&self, x: i32, y: i32) -> bool {
        (0..W).contains(&x) && (0..H).contains(&y) && self.px[(y * W + x) as usize] != 0
    }

    /// Draws text in 8-pixel cells starting at (x, y).
    pub fn text(&mut self, x: i32, y: i32, s: &str) {
        for (i, c) in s.chars().enumerate() {
            let cx = x + i as i32 * 8;
            for (col, bits) in font::glyph(c).iter().enumerate() {
                for row in 0..8 {
                    if bits & (0x80 >> row) != 0 {
                        self.set(cx + col as i32, y + row);
                    }
                }
            }
        }
    }
}
