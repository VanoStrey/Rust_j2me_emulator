use crate::midp::lcdui::graphics::Graphics;
use crate::midp::lcdui::image::{unpack_rgba, Image};

pub const TRANS_NONE: i32 = 0;
pub const TRANS_MIRROR_ROT180: i32 = 1;
pub const TRANS_MIRROR: i32 = 2;
pub const TRANS_ROT180: i32 = 3;
pub const TRANS_MIRROR_ROT270: i32 = 4;
pub const TRANS_ROT90: i32 = 5;
pub const TRANS_ROT270: i32 = 6;
pub const TRANS_MIRROR_ROT90: i32 = 7;

/// Computes the transformed displacement `(dx, dy)` of a reference pixel `(ref_x, ref_y)`
/// inside a sprite frame of size `frame_w × frame_h` under MIDP 2.0 `Sprite` `transform`.
#[inline]
pub fn ref_pixel_displacement(
    ref_x: i32,
    ref_y: i32,
    frame_w: i32,
    frame_h: i32,
    transform: i32,
) -> (i32, i32) {
    match transform {
        TRANS_NONE => (ref_x, ref_y),
        TRANS_MIRROR_ROT180 => (ref_x, frame_h - 1 - ref_y),
        TRANS_MIRROR => (frame_w - 1 - ref_x, ref_y),
        TRANS_ROT180 => (frame_w - 1 - ref_x, frame_h - 1 - ref_y),
        TRANS_MIRROR_ROT270 => (ref_y, ref_x),
        TRANS_ROT90 => (frame_h - 1 - ref_y, ref_x),
        TRANS_ROT270 => (ref_y, frame_w - 1 - ref_x),
        TRANS_MIRROR_ROT90 => (frame_h - 1 - ref_y, frame_w - 1 - ref_x),
        _ => (ref_x, ref_y),
    }
}

/// Returns `(width, height)` of a `frame_w × frame_h` sprite after applying `transform`.
#[inline]
pub fn transformed_dimensions(frame_w: i32, frame_h: i32, transform: i32) -> (i32, i32) {
    match transform {
        TRANS_MIRROR_ROT270 | TRANS_ROT90 | TRANS_ROT270 | TRANS_MIRROR_ROT90 => {
            (frame_h, frame_w)
        }
        _ => (frame_w, frame_h),
    }
}

/// Transforms a sprite-local collision rectangle `(cx, cy, cw, ch)` defined in untransformed
/// `frame_w × frame_h` coordinates into transformed sprite-local coordinates `(tx, ty, tw, th)`.
#[inline]
pub fn transform_collision_rect(
    cx: i32,
    cy: i32,
    cw: i32,
    ch: i32,
    frame_w: i32,
    frame_h: i32,
    transform: i32,
) -> (i32, i32, i32, i32) {
    match transform {
        TRANS_NONE => (cx, cy, cw, ch),
        TRANS_MIRROR_ROT180 => (cx, frame_h - cy - ch, cw, ch),
        TRANS_MIRROR => (frame_w - cx - cw, cy, cw, ch),
        TRANS_ROT180 => (frame_w - cx - cw, frame_h - cy - ch, cw, ch),
        TRANS_MIRROR_ROT270 => (cy, cx, ch, cw),
        TRANS_ROT90 => (frame_h - cy - ch, cx, ch, cw),
        TRANS_ROT270 => (cy, frame_w - cx - cw, ch, cw),
        TRANS_MIRROR_ROT90 => (frame_h - cy - ch, frame_w - cx - cw, ch, cw),
        _ => (cx, cy, cw, ch),
    }
}

/// Maps a pixel `(local_x, local_y)` in the transformed sprite bounding box back to
/// `(u_x, u_y)` in untransformed `frame_w × frame_h` coordinates.
#[inline]
pub fn inverse_transform_pixel(
    local_x: i32,
    local_y: i32,
    frame_w: i32,
    frame_h: i32,
    transform: i32,
) -> (i32, i32) {
    match transform {
        TRANS_NONE => (local_x, local_y),
        TRANS_MIRROR_ROT180 => (local_x, frame_h - 1 - local_y),
        TRANS_MIRROR => (frame_w - 1 - local_x, local_y),
        TRANS_ROT180 => (frame_w - 1 - local_x, frame_h - 1 - local_y),
        TRANS_MIRROR_ROT270 => (local_y, local_x),
        TRANS_ROT90 => (local_y, frame_h - 1 - local_x),
        TRANS_ROT270 => (frame_w - 1 - local_y, local_x),
        TRANS_MIRROR_ROT90 => (frame_w - 1 - local_y, frame_h - 1 - local_x),
        _ => (local_x, local_y),
    }
}

#[derive(Debug, Clone)]
pub struct Sprite {
    pub image: Image,
    pub frame_w: i32,
    pub frame_h: i32,
    pub cols: i32,
    pub rows: i32,
    pub frames_count: usize,
    pub frame_sequence: Option<Vec<usize>>,
    pub current_frame_idx: usize,
    pub x: i32,
    pub y: i32,
    pub ref_x: i32,
    pub ref_y: i32,
    pub transform: i32,
    pub visible: bool,
}

impl Sprite {
    pub fn new(image: Image, frame_w: i32, frame_h: i32) -> Self {
        let cols = (image.width / frame_w).max(1);
        let rows = (image.height / frame_h).max(1);
        let frames_count = (cols * rows) as usize;

        Self {
            image,
            frame_w,
            frame_h,
            cols,
            rows,
            frames_count,
            frame_sequence: None,
            current_frame_idx: 0,
            x: 0,
            y: 0,
            ref_x: 0,
            ref_y: 0,
            transform: TRANS_NONE,
            visible: true,
        }
    }

    pub fn set_frame(&mut self, sequence_idx: usize) {
        let total = self
            .frame_sequence
            .as_ref()
            .map(|s| s.len())
            .unwrap_or(self.frames_count);
        if sequence_idx < total {
            self.current_frame_idx = sequence_idx;
        }
    }

    pub fn get_raw_frame(&self) -> usize {
        if let Some(ref seq) = self.frame_sequence {
            seq.get(self.current_frame_idx).copied().unwrap_or(0)
        } else {
            self.current_frame_idx
        }
    }

    pub fn define_reference_pixel(&mut self, x: i32, y: i32) {
        self.ref_x = x;
        self.ref_y = y;
    }

    pub fn set_ref_pixel_position(&mut self, target_x: i32, target_y: i32) {
        let (dx, dy) = ref_pixel_displacement(
            self.ref_x,
            self.ref_y,
            self.frame_w,
            self.frame_h,
            self.transform,
        );

        self.x = target_x - dx;
        self.y = target_y - dy;
    }

    pub fn set_transform(&mut self, new_transform: i32) {
        if self.transform == new_transform {
            return;
        }
        let (dx_old, dy_old) = ref_pixel_displacement(
            self.ref_x,
            self.ref_y,
            self.frame_w,
            self.frame_h,
            self.transform,
        );
        let (dx_new, dy_new) = ref_pixel_displacement(
            self.ref_x,
            self.ref_y,
            self.frame_w,
            self.frame_h,
            new_transform,
        );

        self.x += dx_old - dx_new;
        self.y += dy_old - dy_new;
        self.transform = new_transform;
    }

    pub fn set_position(&mut self, x: i32, y: i32) {
        self.x = x;
        self.y = y;
    }

    pub fn get_transformed_bounds(&self) -> (i32, i32, i32, i32) {
        let (w, h) = transformed_dimensions(self.frame_w, self.frame_h, self.transform);
        (self.x, self.y, w, h)
    }

    pub fn collides_with_sprite(&self, other: &Sprite, pixel_level: bool) -> bool {
        if !self.visible || !other.visible {
            return false;
        }

        let (x1, y1, w1, h1) = self.get_transformed_bounds();
        let (x2, y2, w2, h2) = other.get_transformed_bounds();

        // Bounding-box test
        let inter_x1 = x1.max(x2);
        let inter_y1 = y1.max(y2);
        let inter_x2 = (x1 + w1).min(x2 + w2);
        let inter_y2 = (y1 + h1).min(y2 + h2);

        if inter_x2 <= inter_x1 || inter_y2 <= inter_y1 {
            return false;
        }

        if !pixel_level {
            return true;
        }

        // Pixel-level collision check in overlap rectangle
        for py in inter_y1..inter_y2 {
            for px in inter_x1..inter_x2 {
                let a1 = self.get_pixel_alpha_at(px, py);
                let a2 = other.get_pixel_alpha_at(px, py);
                if a1 > 0 && a2 > 0 {
                    return true;
                }
            }
        }

        false
    }

    pub fn get_pixel_alpha_at(&self, screen_x: i32, screen_y: i32) -> u8 {
        let local_x = screen_x - self.x;
        let local_y = screen_y - self.y;
        let (_bx, _by, bw, bh) = self.get_transformed_bounds();

        if local_x < 0 || local_x >= bw || local_y < 0 || local_y >= bh {
            return 0;
        }

        let (u_x, u_y) = inverse_transform_pixel(
            local_x,
            local_y,
            self.frame_w,
            self.frame_h,
            self.transform,
        );

        let frame_num = self.get_raw_frame();
        let frame_col = (frame_num as i32) % self.cols;
        let frame_row = (frame_num as i32) / self.cols;

        let src_x = frame_col * self.frame_w + u_x;
        let src_y = frame_row * self.frame_h + u_y;

        if src_x >= 0 && src_x < self.image.width && src_y >= 0 && src_y < self.image.height {
            let px = self.image.pixels[(src_y * self.image.width + src_x) as usize];
            unpack_rgba(px).3
        } else {
            0
        }
    }

    pub fn paint(&self, g: &Graphics, pixels: &mut [u32]) {
        if !self.visible {
            return;
        }

        let frame_num = self.get_raw_frame();
        let frame_col = (frame_num as i32) % self.cols;
        let frame_row = (frame_num as i32) / self.cols;

        let src_x = frame_col * self.frame_w;
        let src_y = frame_row * self.frame_h;

        g.draw_region(
            pixels,
            &self.image,
            src_x,
            src_y,
            self.frame_w,
            self.frame_h,
            self.transform,
            self.x,
            self.y,
            0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sprite_transform_math_roundtrips_and_matches_collision_rect_all_8_transforms() {
        let fw = 4;
        let fh = 6;
        for t in 0..=7 {
            let (tw, th) = transformed_dimensions(fw, fh, t);
            if matches!(t, 4..=7) {
                assert_eq!((tw, th), (fh, fw));
            } else {
                assert_eq!((tw, th), (fw, fh));
            }

            for y in 0..fh {
                for x in 0..fw {
                    let (dx, dy) = ref_pixel_displacement(x, y, fw, fh, t);
                    assert!(dx >= 0 && dx < tw && dy >= 0 && dy < th);
                    let (ux, uy) = inverse_transform_pixel(dx, dy, fw, fh, t);
                    assert_eq!((ux, uy), (x, y), "roundtrip failed for transform {t}");
                }
            }

            // Collision sub-rect (1, 2, 2, 3) must match bounding box of transformed points
            let (cx, cy, cw, ch) = (1, 2, 2, 3);
            let mut min_x = i32::MAX;
            let mut min_y = i32::MAX;
            let mut max_x = i32::MIN;
            let mut max_y = i32::MIN;
            for y in cy..cy + ch {
                for x in cx..cx + cw {
                    let (tx, ty) = ref_pixel_displacement(x, y, fw, fh, t);
                    min_x = min_x.min(tx);
                    min_y = min_y.min(ty);
                    max_x = max_x.max(tx);
                    max_y = max_y.max(ty);
                }
            }
            let rect = transform_collision_rect(cx, cy, cw, ch, fw, fh, t);
            assert_eq!(
                rect,
                (min_x, min_y, max_x - min_x + 1, max_y - min_y + 1),
                "collision rect mismatch for transform {t}"
            );
        }
    }
}
