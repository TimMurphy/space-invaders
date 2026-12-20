//! Turns the monochrome game screen into a colour, letterboxed, integer-scaled image.

use crate::game::screen::{H, W};

pub const BLACK: u32 = 0x000000;
pub const WHITE: u32 = 0xFFFFFF;
pub const RED: u32 = 0xFF2828;
pub const GREEN: u32 = 0x28FF28;

/// Overlay band boundaries (rows), like the coloured strips on the original cabinet.
pub const RED_BAND: std::ops::Range<i32> = 32..64;
pub const GREEN_BAND: std::ops::Range<i32> = 184..240;
/// Below the green band, only the lives area on the left is green.
pub const GREEN_LIVES_MAX_X: i32 = 136;

/// The colour a lit pixel at (x, y) shows through the overlay.
pub fn overlay(x: i32, y: i32) -> u32 {
    if RED_BAND.contains(&y) {
        RED
    } else if GREEN_BAND.contains(&y) || (y >= GREEN_BAND.end && x < GREEN_LIVES_MAX_X) {
        GREEN
    } else {
        WHITE
    }
}

/// Largest whole-number scale that fits, and the top-left offset that centres the image.
/// The offset is negative if even 1x doesn't fit, which crops the image.
pub fn layout(out_w: usize, out_h: usize) -> (usize, i64, i64) {
    let scale = (out_w / W as usize).min(out_h / H as usize).max(1);
    let ox = (out_w as i64 - (W as usize * scale) as i64) / 2;
    let oy = (out_h as i64 - (H as usize * scale) as i64) / 2;
    (scale, ox, oy)
}

/// Draws `px` (one byte per game pixel) into `out`, a 0x00RRGGBB image `out_w` x `out_h`
/// with `stride` pixels per row.
pub fn compose(px: &[u8], out: &mut [u32], out_w: usize, out_h: usize, stride: usize) {
    let (scale, ox, oy) = layout(out_w, out_h);
    for row in out.chunks_mut(stride).take(out_h) {
        row[..out_w].fill(BLACK);
    }
    let mut line = vec![BLACK; W as usize * scale];
    // Visible part of the scaled line.
    let x0 = (-ox).max(0) as usize;
    let x1 = ((out_w as i64 - ox).min((W as usize * scale) as i64)).max(0) as usize;
    if x0 >= x1 {
        return;
    }
    let dst_x = (ox + x0 as i64) as usize;
    for gy in 0..H {
        for gx in 0..W {
            let c = if px[(gy * W + gx) as usize] != 0 {
                overlay(gx, gy)
            } else {
                BLACK
            };
            let start = gx as usize * scale;
            line[start..start + scale].fill(c);
        }
        for sub in 0..scale as i64 {
            let y = oy + gy as i64 * scale as i64 + sub;
            if (0..out_h as i64).contains(&y) {
                let off = y as usize * stride + dst_x;
                out[off..off + (x1 - x0)].copy_from_slice(&line[x0..x1]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_scale_fits_1080p() {
        assert_eq!(layout(1920, 1080), (4, (1920 - 896) / 2, (1080 - 1024) / 2));
    }

    #[test]
    fn integer_scale_fits_4k() {
        let (s, _, _) = layout(3840, 2160);
        assert_eq!(s, 8);
    }

    #[test]
    fn small_window_crops_at_1x() {
        let (s, ox, oy) = layout(200, 200);
        assert_eq!(s, 1);
        assert!(ox < 0 && oy < 0);
        let px = vec![1u8; (W * H) as usize];
        let mut out = vec![0u32; 200 * 200];
        compose(&px, &mut out, 200, 200, 200);
        assert!(out.iter().all(|&c| c != BLACK));
    }

    #[test]
    fn letterbox_is_black_and_pixels_are_coloured() {
        let mut px = vec![0u8; (W * H) as usize];
        px[(40 * W + 10) as usize] = 1; // in the red band
        px[(100 * W + 10) as usize] = 1; // white
        px[(200 * W + 10) as usize] = 1; // green band
        let (w, h) = (1000, 600);
        let mut out = vec![0xDEADBEEF; w * h];
        compose(&px, &mut out, w, h, w);
        let (s, ox, oy) = layout(w, h);
        let at = |gx: i32, gy: i32| {
            out[(oy as usize + gy as usize * s) * w + ox as usize + gx as usize * s]
        };
        assert_eq!(at(10, 40), RED);
        assert_eq!(at(10, 100), WHITE);
        assert_eq!(at(10, 200), GREEN);
        assert_eq!(at(11, 100), BLACK);
        assert_eq!(out[0], BLACK);
        assert_eq!(out[w * h - 1], BLACK);
    }

    #[test]
    fn overlay_bands() {
        assert_eq!(overlay(100, 8), WHITE);
        assert_eq!(overlay(100, 40), RED);
        assert_eq!(overlay(100, 120), WHITE);
        assert_eq!(overlay(100, 216), GREEN);
        assert_eq!(overlay(20, 244), GREEN);
        assert_eq!(overlay(150, 244), WHITE);
    }
}
