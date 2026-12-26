use super::font::FontSpec;
use super::image::{make_rgba, unpack_rgba, Image};

// MIDP 2.0 Anchor points
pub const HCENTER: i32 = 1;
pub const VCENTER: i32 = 2;
pub const LEFT: i32 = 4;
pub const RIGHT: i32 = 8;
pub const TOP: i32 = 16;
pub const BOTTOM: i32 = 32;
pub const BASELINE: i32 = 64;

/// Fast opaque RGBA8888 span fill: uses WASM SIMD128 (`v128_store`, 4 px/iter) when compiled
/// with `+simd128` on `wasm32`, falling back to auto-vectorized slice fill everywhere else.
#[inline]
pub fn fill_span_u32(dst: &mut [u32], color: u32) {
    #[cfg(all(target_arch = "wasm32", target_feature = "simd128"))]
    {
        use core::arch::wasm32::{u32x4_splat, v128, v128_store};
        let splat = u32x4_splat(color);
        let mut chunks = dst.chunks_exact_mut(4);
        for chunk in &mut chunks {
            // SAFETY: `chunk` is a valid, writable slice of 4 `u32` (16 bytes).
            unsafe {
                v128_store(chunk.as_mut_ptr() as *mut v128, splat);
            }
        }
        chunks.into_remainder().fill(color);
    }
    #[cfg(not(all(target_arch = "wasm32", target_feature = "simd128")))]
    {
        dst.fill(color);
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Graphics {
    pub width: i32,
    pub height: i32,
    pub trans_x: i32,
    pub trans_y: i32,
    pub clip_x: i32,
    pub clip_y: i32,
    pub clip_w: i32,
    pub clip_h: i32,
    pub current_color: u32, // RGBA8888
    pub font: FontSpec,
    #[serde(default)]
    pub stroke_style: i32,
}

impl Graphics {
    pub fn new(width: i32, height: i32) -> Self {
        Self {
            width,
            height,
            trans_x: 0,
            trans_y: 0,
            clip_x: 0,
            clip_y: 0,
            clip_w: width,
            clip_h: height,
            current_color: make_rgba(0, 0, 0, 255), // Default black
            font: FontSpec::default(),
            stroke_style: 0,
        }
    }

    pub fn reset_clip(&mut self) {
        self.clip_x = 0;
        self.clip_y = 0;
        self.clip_w = self.width;
        self.clip_h = self.height;
    }

    pub fn reset_state(&mut self, width: i32, height: i32) {
        self.width = width;
        self.height = height;
        self.trans_x = 0;
        self.trans_y = 0;
        self.clip_x = 0;
        self.clip_y = 0;
        self.clip_w = width;
        self.clip_h = height;
        self.current_color = make_rgba(0, 0, 0, 255);
        self.stroke_style = 0;
    }

    pub fn translate(&mut self, x: i32, y: i32) {
        self.trans_x += x;
        self.trans_y += y;
    }

    pub fn set_clip(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let abs_x = x + self.trans_x;
        let abs_y = y + self.trans_y;

        let max_w = self.width.max(0);
        let max_h = self.height.max(0);
        let cx1 = abs_x.clamp(0, max_w);
        let cy1 = abs_y.clamp(0, max_h);
        let cx2 = (abs_x + w.max(0)).clamp(0, max_w);
        let cy2 = (abs_y + h.max(0)).clamp(0, max_h);

        self.clip_x = cx1;
        self.clip_y = cy1;
        self.clip_w = cx2 - cx1;
        self.clip_h = cy2 - cy1;
    }

    pub fn clip_rect(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let abs_x = x + self.trans_x;
        let abs_y = y + self.trans_y;

        let new_x1 = self.clip_x.max(abs_x);
        let new_y1 = self.clip_y.max(abs_y);
        let new_x2 = (self.clip_x + self.clip_w).min(abs_x + w.max(0));
        let new_y2 = (self.clip_y + self.clip_h).min(abs_y + h.max(0));

        if new_x2 > new_x1 && new_y2 > new_y1 {
            self.clip_x = new_x1;
            self.clip_y = new_y1;
            self.clip_w = new_x2 - new_x1;
            self.clip_h = new_y2 - new_y1;
        } else {
            self.clip_w = 0;
            self.clip_h = 0;
        }
    }

    pub fn set_color_rgb(&mut self, rgb: i32) {
        let r = ((rgb >> 16) & 0xFF) as u8;
        let g = ((rgb >> 8) & 0xFF) as u8;
        let b = (rgb & 0xFF) as u8;
        self.current_color = make_rgba(r, g, b, 255);
    }

    pub fn set_color_argb(&mut self, argb: i32) {
        let a = ((argb >> 24) & 0xFF) as u8;
        let r = ((argb >> 16) & 0xFF) as u8;
        let g = ((argb >> 8) & 0xFF) as u8;
        let b = (argb & 0xFF) as u8;
        self.current_color = make_rgba(r, g, b, a);
    }

    pub fn fill_rect(&self, pixels: &mut [u32], x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 || self.width <= 0 || self.height <= 0 {
            return;
        }
        let abs_x = x + self.trans_x;
        let abs_y = y + self.trans_y;

        let x1 = abs_x.max(self.clip_x).max(0);
        let y1 = abs_y.max(self.clip_y).max(0);
        let x2 = (abs_x + w).min(self.clip_x + self.clip_w).min(self.width);
        let y2 = (abs_y + h).min(self.clip_y + self.clip_h).min(self.height);
        if x1 >= x2 || y1 >= y2 {
            return;
        }

        let color = self.current_color;
        let (_, _, _, a) = unpack_rgba(color);
        if a == 0 {
            return;
        }

        let stride = self.width as usize;
        let x1_u = x1 as usize;
        let x2_u = x2 as usize;

        if a == 255 {
            for py in y1 as usize..y2 as usize {
                let row_start = py * stride;
                let end = (row_start + x2_u).min(pixels.len());
                let start = (row_start + x1_u).min(end);
                fill_span_u32(&mut pixels[start..end], color);
            }
        } else {
            for py in y1 as usize..y2 as usize {
                let row_start = py * stride;
                let end = (row_start + x2_u).min(pixels.len());
                let start = (row_start + x1_u).min(end);
                for dst in &mut pixels[start..end] {
                    *dst = blend_pixels(*dst, color);
                }
            }
        }
    }

    pub fn draw_rect(&self, pixels: &mut [u32], x: i32, y: i32, w: i32, h: i32) {
        if w < 0 || h < 0 {
            return;
        }
        let x0 = x as i64;
        let y0 = y as i64;
        let x1 = x0 + w as i64;
        let y1 = y0 + h as i64;
        if w == 0 {
            self.draw_line_i64(pixels, x0, y0, x0, y1);
            return;
        }
        if h == 0 {
            self.draw_line_i64(pixels, x0, y0, x1, y0);
            return;
        }
        // Top and bottom horizontal edges cover all 4 corners once
        self.draw_line_i64(pixels, x0, y0, x1, y0);
        self.draw_line_i64(pixels, x0, y1, x1, y1);
        // Left and right vertical edges exclude the corners so translucent strokes never double-blend
        if h >= 2 {
            self.draw_line_i64(pixels, x0, y0 + 1, x0, y1 - 1);
            self.draw_line_i64(pixels, x1, y0 + 1, x1, y1 - 1);
        }
    }

    pub fn draw_line(&self, pixels: &mut [u32], x1: i32, y1: i32, x2: i32, y2: i32) {
        self.draw_line_i64(pixels, x1 as i64, y1 as i64, x2 as i64, y2 as i64);
    }

    fn draw_line_i64(&self, pixels: &mut [u32], x1: i64, y1: i64, x2: i64, y2: i64) {
        if self.width <= 0 || self.height <= 0 || self.clip_w <= 0 || self.clip_h <= 0 {
            return;
        }
        let color = self.current_color;
        let (_, _, _, a) = unpack_rgba(color);
        if a == 0 {
            return;
        }

        let xmin = self.clip_x.max(0) as i64;
        let ymin = self.clip_y.max(0) as i64;
        let xmax_excl = (self.clip_x as i64 + self.clip_w as i64).min(self.width as i64);
        let ymax_excl = (self.clip_y as i64 + self.clip_h as i64).min(self.height as i64);
        if xmin >= xmax_excl || ymin >= ymax_excl {
            return;
        }

        let ax1 = x1 + self.trans_x as i64;
        let ay1 = y1 + self.trans_y as i64;
        let ax2 = x2 + self.trans_x as i64;
        let ay2 = y2 + self.trans_y as i64;

        let Some((mut x, mut y, x_end, y_end)) = clip_line_liang_barsky(
            ax1,
            ay1,
            ax2,
            ay2,
            xmin,
            ymin,
            xmax_excl - 1,
            ymax_excl - 1,
        ) else {
            return;
        };

        let dx = (x_end - x).abs();
        let dy = -(y_end - y).abs();
        let sx: i64 = if x < x_end { 1 } else { -1 };
        let sy: i64 = if y < y_end { 1 } else { -1 };
        let mut err = dx + dy;

        let dotted = self.stroke_style == 1;
        let mut step = ((x - ax1).abs().max((y - ay1).abs()) as u64 & 1) as usize;
        let fb_w = self.width as usize;

        loop {
            if (!dotted || (step & 1) == 0)
                && x >= xmin
                && x < xmax_excl
                && y >= ymin
                && y < ymax_excl
            {
                let idx = (y as usize) * fb_w + (x as usize);
                if let Some(slot) = pixels.get_mut(idx) {
                    *slot = if a == 255 {
                        color
                    } else {
                        blend_pixels(*slot, color)
                    };
                }
            }
            step = step.wrapping_add(1);
            if x == x_end && y == y_end {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_round_rect(
        &self,
        pixels: &mut [u32],
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        arc_w: i32,
        arc_h: i32,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        if w <= 1 || h <= 1 || arc_w <= 0 || arc_h <= 0 {
            self.fill_rect(pixels, x, y, w, h);
            return;
        }
        let max_rx = (w / 2).max(1);
        let max_ry = (h / 2).max(1);
        let rx = (arc_w / 2).clamp(1, max_rx);
        let ry = (arc_h / 2).clamp(1, max_ry);

        let abs_x = x + self.trans_x;
        let abs_y = y + self.trans_y;

        let x1 = abs_x.max(self.clip_x);
        let y1 = abs_y.max(self.clip_y);
        let x2 = (abs_x + w).min(self.clip_x + self.clip_w);
        let y2 = (abs_y + h).min(self.clip_y + self.clip_h);

        let color = self.current_color;
        let (_, _, _, a) = unpack_rgba(color);

        let rx_sq = (rx * rx) as f32;
        let ry_sq = (ry * ry) as f32;

        for py in y1..y2 {
            let dy = if py < abs_y + ry {
                (abs_y + ry) - py
            } else if py >= abs_y + h - ry {
                py - (abs_y + h - ry - 1)
            } else {
                0
            };

            let row_start = (py * self.width) as usize;
            for px in x1..x2 {
                let dx = if px < abs_x + rx {
                    (abs_x + rx) - px
                } else if px >= abs_x + w - rx {
                    px - (abs_x + w - rx - 1)
                } else {
                    0
                };

                if dx > 0 && dy > 0 {
                    let ex = (dx * dx) as f32 / rx_sq;
                    let ey = (dy * dy) as f32 / ry_sq;
                    if ex + ey > 1.0 {
                        continue;
                    }
                }

                let idx = row_start + px as usize;
                if idx < pixels.len() {
                    if a == 255 {
                        pixels[idx] = color;
                    } else if a > 0 {
                        pixels[idx] = blend_pixels(pixels[idx], color);
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_round_rect(
        &self,
        pixels: &mut [u32],
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        arc_w: i32,
        arc_h: i32,
    ) {
        if w <= 0 || h <= 0 {
            return;
        }
        if w <= 1 || h <= 1 || arc_w <= 0 || arc_h <= 0 {
            self.draw_rect(pixels, x, y, w, h);
            return;
        }
        let max_rx = (w / 2).max(1);
        let max_ry = (h / 2).max(1);
        let rx = (arc_w / 2).clamp(1, max_rx);
        let ry = (arc_h / 2).clamp(1, max_ry);

        self.draw_line(pixels, x + rx, y, x + w - rx, y);
        self.draw_line(pixels, x + rx, y + h, x + w - rx, y + h);
        self.draw_line(pixels, x, y + ry, x, y + h - ry);
        self.draw_line(pixels, x + w, y + ry, x + w, y + h - ry);

        self.draw_arc(pixels, x, y, rx * 2, ry * 2, 90, 90);
        self.draw_arc(pixels, x + w - rx * 2, y, rx * 2, ry * 2, 0, 90);
        self.draw_arc(pixels, x + w - rx * 2, y + h - ry * 2, rx * 2, ry * 2, 270, 90);
        self.draw_arc(pixels, x, y + h - ry * 2, rx * 2, ry * 2, 180, 90);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_arc(
        &self,
        pixels: &mut [u32],
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        start_angle: i32,
        arc_angle: i32,
    ) {
        if w <= 0 || h <= 0 || arc_angle == 0 {
            return;
        }
        let cx = x + self.trans_x + w / 2;
        let cy = y + self.trans_y + h / 2;
        let rx = (w as f32) / 2.0;
        let ry = (h as f32) / 2.0;

        let steps = (w.max(h) * 2).clamp(16, 360);
        let color = self.current_color;
        let (_, _, _, a) = unpack_rgba(color);

        let start_rad = (start_angle as f32).to_radians();
        let sweep_rad = (arc_angle as f32).to_radians();

        for i in 0..=steps {
            let theta = start_rad + sweep_rad * (i as f32 / steps as f32);
            let px = (cx as f32 + rx * theta.cos()).round() as i32;
            let py = (cy as f32 - ry * theta.sin()).round() as i32;

            if px >= self.clip_x
                && px < self.clip_x + self.clip_w
                && py >= self.clip_y
                && py < self.clip_y + self.clip_h
            {
                let idx = (py * self.width + px) as usize;
                if idx < pixels.len() {
                    pixels[idx] = if a == 255 {
                        color
                    } else {
                        blend_pixels(pixels[idx], color)
                    };
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_arc(
        &self,
        pixels: &mut [u32],
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        start_angle: i32,
        arc_angle: i32,
    ) {
        if w <= 0 || h <= 0 || arc_angle == 0 || self.width <= 0 || self.height <= 0 {
            return;
        }
        let cx = x + self.trans_x + w / 2;
        let cy = y + self.trans_y + h / 2;
        let rx = (w as f32) / 2.0;
        let ry = (h as f32) / 2.0;
        let rx_sq = rx * rx;
        let ry_sq = ry * ry;

        let abs_x = x + self.trans_x;
        let abs_y = y + self.trans_y;

        let x1 = abs_x.max(self.clip_x).max(0);
        let y1 = abs_y.max(self.clip_y).max(0);
        let x2 = (abs_x + w).min(self.clip_x + self.clip_w).min(self.width);
        let y2 = (abs_y + h).min(self.clip_y + self.clip_h).min(self.height);

        let color = self.current_color;
        let (_, _, _, a) = unpack_rgba(color);
        if a == 0 {
            return;
        }

        let (eff_start, eff_sweep) = if arc_angle < 0 {
            (start_angle + arc_angle, -arc_angle)
        } else {
            (start_angle, arc_angle)
        };
        let norm_start = eff_start.rem_euclid(360);
        let norm_end = norm_start + eff_sweep;

        for py in y1..y2 {
            let dy = (cy - py) as f32;
            let dy_term = (dy * dy) / ry_sq;
            if dy_term > 1.0 {
                continue;
            }

            let row_start = (py * self.width) as usize;
            for px in x1..x2 {
                let dx = (px - cx) as f32;
                if (dx * dx) / rx_sq + dy_term <= 1.0 {
                    let angle_deg = dy.atan2(dx).to_degrees();
                    let deg = (angle_deg.round() as i32).rem_euclid(360);
                    if eff_sweep < 360 {
                        if norm_end <= 360 {
                            if deg < norm_start || deg > norm_end {
                                continue;
                            }
                        } else if deg < norm_start && deg > (norm_end % 360) {
                            continue;
                        }
                    }

                    let idx = row_start + px as usize;
                    if idx < pixels.len() {
                        if a == 255 {
                            pixels[idx] = color;
                        } else {
                            pixels[idx] = blend_pixels(pixels[idx], color);
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_triangle(
        &self,
        pixels: &mut [u32],
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        x3: i32,
        y3: i32,
    ) {
        self.draw_line(pixels, x1, y1, x2, y2);
        self.draw_line(pixels, x2, y2, x3, y3);
        self.draw_line(pixels, x3, y3, x1, y1);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_triangle(
        &self,
        pixels: &mut [u32],
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        x3: i32,
        y3: i32,
    ) {
        let mut pts = [(x1, y1), (x2, y2), (x3, y3)];
        pts.sort_by_key(|p| p.1);
        let (p1, p2, p3) = (pts[0], pts[1], pts[2]);

        let interpolate = |y: i32, pa: (i32, i32), pb: (i32, i32)| -> i32 {
            if pb.1 == pa.1 {
                pa.0
            } else {
                pa.0 + (pb.0 - pa.0) * (y - pa.1) / (pb.1 - pa.1)
            }
        };

        for y in p1.1..=p3.1 {
            let xa = interpolate(y, p1, p3);
            let xb = if y < p2.1 {
                interpolate(y, p1, p2)
            } else {
                interpolate(y, p2, p3)
            };
            let (start_x, end_x) = if xa < xb { (xa, xb) } else { (xb, xa) };
            self.fill_rect(pixels, start_x, y, (end_x - start_x) + 1, 1);
        }
    }

    pub fn draw_image(&self, pixels: &mut [u32], img: &Image, x: i32, y: i32, anchor: i32) {
        self.draw_region(pixels, img, 0, 0, img.width, img.height, 0, x, y, anchor);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_region(
        &self,
        pixels: &mut [u32],
        img: &Image,
        src_x: i32,
        src_y: i32,
        src_w: i32,
        src_h: i32,
        transform: i32,
        dst_x: i32,
        dst_y: i32,
        anchor: i32,
    ) {
        if src_w <= 0 || src_h <= 0 || self.width <= 0 || self.height <= 0 || img.width <= 0 || img.height <= 0 {
            return;
        }

        let (target_w, target_h) = match transform {
            4..=7 => (src_h, src_w),
            _ => (src_w, src_h),
        };

        // Anchor adjustment
        let mut draw_x = dst_x + self.trans_x;
        let mut draw_y = dst_y + self.trans_y;

        if anchor & HCENTER != 0 {
            draw_x -= target_w / 2;
        } else if anchor & RIGHT != 0 {
            draw_x -= target_w;
        }

        if anchor & VCENTER != 0 {
            draw_y -= target_h / 2;
        } else if anchor & BOTTOM != 0 {
            draw_y -= target_h;
        }

        // Pre-clip destination bounding box against clip rect and framebuffer dimensions
        let cx1 = self.clip_x.max(0);
        let cy1 = self.clip_y.max(0);
        let cx2 = (self.clip_x + self.clip_w).min(self.width);
        let cy2 = (self.clip_y + self.clip_h).min(self.height);

        let vis_x1 = draw_x.max(cx1);
        let vis_y1 = draw_y.max(cy1);
        let vis_x2 = (draw_x + target_w).min(cx2);
        let vis_y2 = (draw_y + target_h).min(cy2);
        if vis_x1 >= vis_x2 || vis_y1 >= vis_y2 {
            return;
        }

        let src_slice = img.pixels.as_slice();
        let img_w = img.width;
        let fb_w = self.width;

        if transform == 0 {
            // Fast path for TRANS_NONE: pre-clip source & destination bounds once outside the loops
            // so inner scanlines run with zero bounds checks and opaque images use memory.copy.
            let x_start = vis_x1.max(draw_x - src_x);
            let x_end = vis_x2.min(draw_x + (img_w - src_x));
            let y_start = vis_y1.max(draw_y - src_y);
            let y_end = vis_y2.min(draw_y + (img.height - src_y));
            if x_start >= x_end || y_start >= y_end {
                return;
            }
            let span_len = (x_end - x_start) as usize;
            let src_x_base = (src_x + (x_start - draw_x)) as usize;
            let dst_x_base = x_start as usize;
            let img_w_u = img_w as usize;
            let fb_w_u = fb_w as usize;
            let src_len = src_slice.len();
            let dst_len = pixels.len();

            if img.is_opaque {
                for screen_y in y_start..y_end {
                    let sy = (src_y + (screen_y - draw_y)) as usize;
                    let s0 = sy * img_w_u + src_x_base;
                    let d0 = (screen_y as usize) * fb_w_u + dst_x_base;
                    if s0 + span_len <= src_len && d0 + span_len <= dst_len {
                        pixels[d0..d0 + span_len].copy_from_slice(&src_slice[s0..s0 + span_len]);
                    }
                }
            } else {
                for screen_y in y_start..y_end {
                    let sy = (src_y + (screen_y - draw_y)) as usize;
                    let s0 = sy * img_w_u + src_x_base;
                    let d0 = (screen_y as usize) * fb_w_u + dst_x_base;
                    if s0 + span_len <= src_len && d0 + span_len <= dst_len {
                        let src_row = &src_slice[s0..s0 + span_len];
                        let dst_row = &mut pixels[d0..d0 + span_len];
                        for (&src_color, dst_px) in src_row.iter().zip(dst_row.iter_mut()) {
                            if src_color >= 0xFF00_0000 {
                                *dst_px = src_color;
                            } else if src_color >= 0x0100_0000 {
                                *dst_px = blend_pixels(*dst_px, src_color);
                            }
                        }
                    }
                }
            }
            return;
        }

        if transform == 2 {
            // Fast path for TRANS_MIRROR (horizontal flip, heavily used for character sprites):
            // sx = src_x + (target_w - 1 - (screen_x - draw_x)) = (src_x + target_w - 1 + draw_x) - screen_x
            let mirror_base = src_x + target_w - 1 + draw_x;
            // Require 0 <= mirror_base - screen_x < img_w  =>  mirror_base - (img_w - 1) <= screen_x <= mirror_base
            let x_start = vis_x1.max(mirror_base - (img_w - 1));
            let x_end = vis_x2.min(mirror_base + 1);
            let y_start = vis_y1.max(draw_y - src_y);
            let y_end = vis_y2.min(draw_y + (img.height - src_y));
            if x_start >= x_end || y_start >= y_end {
                return;
            }
            let span_len = (x_end - x_start) as usize;
            // As screen_x goes from x_start..x_end, sx goes descending from (mirror_base - x_start) down to (mirror_base - (x_end - 1))
            let src_x_lo = (mirror_base - (x_end - 1)) as usize;
            let dst_x_base = x_start as usize;
            let img_w_u = img_w as usize;
            let fb_w_u = fb_w as usize;
            let src_len = src_slice.len();
            let dst_len = pixels.len();

            if img.is_opaque {
                for screen_y in y_start..y_end {
                    let sy = (src_y + (screen_y - draw_y)) as usize;
                    let s0 = sy * img_w_u + src_x_lo;
                    let d0 = (screen_y as usize) * fb_w_u + dst_x_base;
                    if s0 + span_len <= src_len && d0 + span_len <= dst_len {
                        let src_row = &src_slice[s0..s0 + span_len];
                        let dst_row = &mut pixels[d0..d0 + span_len];
                        for (&src_color, dst_px) in src_row.iter().rev().zip(dst_row.iter_mut()) {
                            *dst_px = src_color;
                        }
                    }
                }
            } else {
                for screen_y in y_start..y_end {
                    let sy = (src_y + (screen_y - draw_y)) as usize;
                    let s0 = sy * img_w_u + src_x_lo;
                    let d0 = (screen_y as usize) * fb_w_u + dst_x_base;
                    if s0 + span_len <= src_len && d0 + span_len <= dst_len {
                        let src_row = &src_slice[s0..s0 + span_len];
                        let dst_row = &mut pixels[d0..d0 + span_len];
                        for (&src_color, dst_px) in src_row.iter().rev().zip(dst_row.iter_mut()) {
                            if src_color >= 0xFF00_0000 {
                                *dst_px = src_color;
                            } else if src_color >= 0x0100_0000 {
                                *dst_px = blend_pixels(*dst_px, src_color);
                            }
                        }
                    }
                }
            }
            return;
        }

        // General path for transformed sprites, iterating only over pre-clipped visible destination pixels
        for screen_y in vis_y1..vis_y2 {
            let dst_row = screen_y - draw_y;
            let dst_row_base = (screen_y * fb_w) as usize;
            for screen_x in vis_x1..vis_x2 {
                let dst_col = screen_x - draw_x;
                let (col, row) = match transform {
                    1 => (dst_col, target_h - 1 - dst_row),                // TRANS_MIRROR_ROT180 (FLIP_Y)
                    2 => (target_w - 1 - dst_col, dst_row),                // TRANS_MIRROR (FLIP_X)
                    3 => (target_w - 1 - dst_col, target_h - 1 - dst_row), // TRANS_ROT180
                    4 => (dst_row, dst_col),                               // TRANS_MIRROR_ROT270 (Transpose)
                    5 => (dst_row, src_h - 1 - dst_col),                   // TRANS_ROT90 (90 deg CW)
                    6 => (src_w - 1 - dst_row, dst_col),                   // TRANS_ROT270 (270 deg CW)
                    7 => (src_w - 1 - dst_row, src_h - 1 - dst_col),       // TRANS_MIRROR_ROT90 (Anti-transpose)
                    _ => (dst_col, dst_row),
                };
                let sx = src_x + col;
                let sy = src_y + row;
                if sx >= 0 && sx < img_w && sy >= 0 && sy < img.height {
                    let src_idx = (sy * img_w + sx) as usize;
                    let dst_idx = dst_row_base + screen_x as usize;
                    if let (Some(&src_color), Some(dst_px)) =
                        (src_slice.get(src_idx), pixels.get_mut(dst_idx))
                    {
                        let a = (src_color >> 24) as u8;
                        if a == 255 {
                            *dst_px = src_color;
                        } else if a > 0 {
                            *dst_px = blend_pixels(*dst_px, src_color);
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_rgb(
        &self,
        pixels: &mut [u32],
        rgb_data: &[i32],
        offset: usize,
        scanlength: usize,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        process_alpha: bool,
    ) {
        self.draw_rgb_signed(
            pixels,
            rgb_data,
            offset as i32,
            scanlength as i32,
            x,
            y,
            width,
            height,
            process_alpha,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_rgb_signed(
        &self,
        pixels: &mut [u32],
        rgb_data: &[i32],
        offset: i32,
        scanlength: i32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        process_alpha: bool,
    ) {
        if width <= 0 || height <= 0 || self.width <= 0 || self.height <= 0 {
            return;
        }
        let abs_x = x + self.trans_x;
        let abs_y = y + self.trans_y;

        let cx1 = self.clip_x.max(0);
        let cy1 = self.clip_y.max(0);
        let cx2 = (self.clip_x + self.clip_w).min(self.width);
        let cy2 = (self.clip_y + self.clip_h).min(self.height);

        let vis_x1 = abs_x.max(cx1);
        let vis_y1 = abs_y.max(cy1);
        let vis_x2 = (abs_x + width).min(cx2);
        let vis_y2 = (abs_y + height).min(cy2);
        if vis_x1 >= vis_x2 || vis_y1 >= vis_y2 {
            return;
        }

        let rgb_len = rgb_data.len() as i64;
        let dst_len = pixels.len();
        let fb_w_u = self.width as usize;

        if process_alpha {
            for screen_y in vis_y1..vis_y2 {
                let row = screen_y - abs_y;
                let row_offset = (offset as i64) + (row as i64) * (scanlength as i64);
                let col_start = (vis_x1 - abs_x) as i64;
                let col_end = (vis_x2 - abs_x) as i64;
                let s_lo = (row_offset + col_start).max(0);
                let s_hi = (row_offset + col_end).min(rgb_len);
                if s_lo >= s_hi {
                    continue;
                }
                let skip = (s_lo - (row_offset + col_start)) as usize;
                let span = (s_hi - s_lo) as usize;
                let d0 = (screen_y as usize) * fb_w_u + (vis_x1 as usize) + skip;
                if d0 + span > dst_len {
                    continue;
                }
                let src_row = &rgb_data[s_lo as usize..s_hi as usize];
                let dst_row = &mut pixels[d0..d0 + span];
                for (&argb_i32, dst_px) in src_row.iter().zip(dst_row.iter_mut()) {
                    let argb = argb_i32 as u32;
                    let a = argb >> 24;
                    if a == 255 {
                        *dst_px = (argb & 0xFF00_FF00)
                            | ((argb & 0x00FF_0000) >> 16)
                            | ((argb & 0x0000_00FF) << 16);
                    } else if a > 0 {
                        let color = (argb & 0xFF00_FF00)
                            | ((argb & 0x00FF_0000) >> 16)
                            | ((argb & 0x0000_00FF) << 16);
                        *dst_px = blend_pixels(*dst_px, color);
                    }
                }
            }
        } else {
            for screen_y in vis_y1..vis_y2 {
                let row = screen_y - abs_y;
                let row_offset = (offset as i64) + (row as i64) * (scanlength as i64);
                let col_start = (vis_x1 - abs_x) as i64;
                let col_end = (vis_x2 - abs_x) as i64;
                let s_lo = (row_offset + col_start).max(0);
                let s_hi = (row_offset + col_end).min(rgb_len);
                if s_lo >= s_hi {
                    continue;
                }
                let skip = (s_lo - (row_offset + col_start)) as usize;
                let span = (s_hi - s_lo) as usize;
                let d0 = (screen_y as usize) * fb_w_u + (vis_x1 as usize) + skip;
                if d0 + span > dst_len {
                    continue;
                }
                let src_row = &rgb_data[s_lo as usize..s_hi as usize];
                let dst_row = &mut pixels[d0..d0 + span];
                for (&argb_i32, dst_px) in src_row.iter().zip(dst_row.iter_mut()) {
                    let argb = argb_i32 as u32;
                    *dst_px = 0xFF00_0000
                        | (argb & 0x0000_FF00)
                        | ((argb & 0x00FF_0000) >> 16)
                        | ((argb & 0x0000_00FF) << 16);
                }
            }
        }
    }

    pub fn draw_string(&self, pixels: &mut [u32], text: &str, x: i32, y: i32, anchor: i32) {
        let mut draw_x = x + self.trans_x;
        let mut draw_y = y + self.trans_y;

        let str_w = self.font.string_width(text);
        let str_h = self.font.get_height();

        if anchor & HCENTER != 0 {
            draw_x -= str_w / 2;
        } else if anchor & RIGHT != 0 {
            draw_x -= str_w;
        }

        if anchor & VCENTER != 0 {
            draw_y -= str_h / 2;
        } else if anchor & BOTTOM != 0 {
            draw_y -= str_h;
        } else if anchor & BASELINE != 0 {
            draw_y -= self.font.get_baseline_position();
        }

        self.font.render_string(
            pixels,
            self.width,
            self.height,
            (self.clip_x, self.clip_y, self.clip_w, self.clip_h),
            text,
            draw_x,
            draw_y,
            self.current_color,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn copy_area(
        &self,
        pixels: &mut [u32],
        x_src: i32,
        y_src: i32,
        width: i32,
        height: i32,
        x_dest: i32,
        y_dest: i32,
        anchor: i32,
    ) {
        if width <= 0 || height <= 0 {
            return;
        }

        let mut draw_x = x_dest + self.trans_x;
        let mut draw_y = y_dest + self.trans_y;

        if anchor & HCENTER != 0 {
            draw_x -= width / 2;
        } else if anchor & RIGHT != 0 {
            draw_x -= width;
        }

        if anchor & VCENTER != 0 {
            draw_y -= height / 2;
        } else if anchor & BOTTOM != 0 {
            draw_y -= height;
        }

        let abs_src_x = x_src + self.trans_x;
        let abs_src_y = y_src + self.trans_y;

        if self.width <= 0 || self.height <= 0 {
            return;
        }
        let cx1 = self.clip_x.max(0);
        let cy1 = self.clip_y.max(0);
        let cx2 = (self.clip_x + self.clip_w).min(self.width);
        let cy2 = (self.clip_y + self.clip_h).min(self.height);

        let vis_x1 = draw_x.max(cx1);
        let vis_y1 = draw_y.max(cy1);
        let vis_x2 = (draw_x + width).min(cx2);
        let vis_y2 = (draw_y + height).min(cy2);
        if vis_x1 >= vis_x2 || vis_y1 >= vis_y2 {
            return;
        }

        let fb_w = self.width as usize;
        let dst_len = pixels.len();
        let copy_bottom_up = draw_y > abs_src_y;

        // Zero-allocation in-place row copy using copy_within (handles horizontal & vertical overlap safely)
        let row_count = vis_y2 - vis_y1;
        for step in 0..row_count {
            let dy = if copy_bottom_up {
                vis_y2 - 1 - step
            } else {
                vis_y1 + step
            };
            let sy = abs_src_y + (dy - draw_y);
            let dst_row_base = (dy as usize) * fb_w;
            if sy < 0 || sy >= self.height {
                let d0 = (dst_row_base + vis_x1 as usize).min(dst_len);
                let d1 = (dst_row_base + vis_x2 as usize).min(dst_len);
                pixels[d0..d1].fill(0);
                continue;
            }
            let src_row_base = (sy as usize) * fb_w;
            // Split visible destination span into [left OOB, in-bounds copy, right OOB].
            // Copy in-bounds span FIRST so same-row overlapping OOB fills never clobber source pixels.
            let in_x1 = vis_x1.max(draw_x - abs_src_x);
            let in_x2 = vis_x2.min(draw_x + (self.width - abs_src_x));
            if in_x1 < in_x2 {
                let span = (in_x2 - in_x1) as usize;
                let s0 = src_row_base + (abs_src_x + (in_x1 - draw_x)) as usize;
                let d0 = dst_row_base + in_x1 as usize;
                if s0 + span <= dst_len && d0 + span <= dst_len {
                    pixels.copy_within(s0..s0 + span, d0);
                }
            }
            if in_x1 > vis_x1 {
                let d0 = (dst_row_base + vis_x1 as usize).min(dst_len);
                let d1 = (dst_row_base + in_x1.min(vis_x2) as usize).min(dst_len);
                pixels[d0..d1].fill(0);
            }
            if in_x2 < vis_x2 {
                let d0 = (dst_row_base + in_x2.max(vis_x1) as usize).min(dst_len);
                let d1 = (dst_row_base + vis_x2 as usize).min(dst_len);
                pixels[d0..d1].fill(0);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn clip_line_liang_barsky(
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
    xmin: i64,
    ymin: i64,
    xmax: i64,
    ymax: i64,
) -> Option<(i64, i64, i64, i64)> {
    if x0 >= xmin
        && x0 <= xmax
        && y0 >= ymin
        && y0 <= ymax
        && x1 >= xmin
        && x1 <= xmax
        && y1 >= ymin
        && y1 <= ymax
    {
        return Some((x0, y0, x1, y1));
    }

    // Expand clipping window by 0.5px so Bresenham steps rounding onto the clip edge are never dropped
    let b_xmin = xmin as f64 - 0.5;
    let b_xmax = xmax as f64 + 0.5;
    let b_ymin = ymin as f64 - 0.5;
    let b_ymax = ymax as f64 + 0.5;

    let fx0 = x0 as f64;
    let fy0 = y0 as f64;
    let dx = (x1 - x0) as f64;
    let dy = (y1 - y0) as f64;

    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;

    let edges = [
        (-dx, fx0 - b_xmin),
        (dx, b_xmax - fx0),
        (-dy, fy0 - b_ymin),
        (dy, b_ymax - fy0),
    ];
    for (p, q) in edges {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }

    let cx0 = if t0 == 0.0 {
        x0
    } else {
        (fx0 + t0 * dx).round() as i64
    };
    let cy0 = if t0 == 0.0 {
        y0
    } else {
        (fy0 + t0 * dy).round() as i64
    };
    let cx1 = if t1 == 1.0 {
        x1
    } else {
        (fx0 + t1 * dx).round() as i64
    };
    let cy1 = if t1 == 1.0 {
        y1
    } else {
        (fy0 + t1 * dy).round() as i64
    };
    Some((cx0, cy0, cx1, cy1))
}

#[inline(always)]
fn div255_fast(x: u32) -> u8 {
    ((x + 1 + (x >> 8)) >> 8) as u8
}

#[inline(always)]
pub(crate) fn blend_pixels(bg: u32, fg: u32) -> u32 {
    let alpha = fg >> 24;
    let inv_alpha = 255 - alpha;

    // SWAR: blend R (bits 0..8) and B (bits 16..24) simultaneously in one u32 without channel carry
    let rb_sum = (fg & 0x00FF_00FF) * alpha + (bg & 0x00FF_00FF) * inv_alpha + 0x0001_0001;
    let rb = ((rb_sum + ((rb_sum >> 8) & 0x00FF_00FF)) >> 8) & 0x00FF_00FF;

    let fg_g = (fg >> 8) & 0xFF;
    let bg_g = (bg >> 8) & 0xFF;
    let g = div255_fast(fg_g * alpha + bg_g * inv_alpha) as u32;

    let out_a = alpha.max(bg >> 24);
    (out_a << 24) | rb | (g << 8)
}

#[cfg(test)]
mod perf_tests {
    use super::*;

    fn blend_reference(bg: u32, fg: u32) -> u32 {
        let (br, bg_g, bb, ba) = unpack_rgba(bg);
        let (fr, fg_g, fb, fa) = unpack_rgba(fg);
        let alpha = fa as u32;
        let inv_alpha = 255 - alpha;
        let r = div255_fast(fr as u32 * alpha + br as u32 * inv_alpha);
        let g = div255_fast(fg_g as u32 * alpha + bg_g as u32 * inv_alpha);
        let b = div255_fast(fb as u32 * alpha + bb as u32 * inv_alpha);
        make_rgba(r, g, b, fa.max(ba))
    }

    #[test]
    fn swar_blend_matches_reference_exact() {
        let samples = [0u8, 1, 17, 64, 127, 128, 200, 254, 255];
        for &ba in &[0u8, 128, 255] {
            for &fa in &samples {
                for &br in &[0u8, 77, 255] {
                    for &fr in &[0u8, 199, 255] {
                        let bg = make_rgba(br, 255 - br, br.wrapping_mul(3), ba);
                        let fg = make_rgba(fr, fr.wrapping_add(40), 255 - fr, fa);
                        assert_eq!(blend_pixels(bg, fg), blend_reference(bg, fg));
                    }
                }
            }
        }
    }

    #[test]
    fn draw_region_opaque_and_mirror_and_copy_area_overlap() {
        let g = Graphics::new(8, 4);
        let mut fb = vec![0xFF00_0000u32; 8 * 4];
        let p0 = make_rgba(10, 20, 30, 255);
        let p1 = make_rgba(40, 50, 60, 255);
        let p2 = make_rgba(70, 80, 90, 255);
        let img = Image::new_immutable(3, 1, vec![p0, p1, p2]);
        assert!(img.is_opaque);

        g.draw_region(&mut fb, &img, 0, 0, 3, 1, 0, 1, 0, LEFT | TOP);
        assert_eq!(&fb[1..4], &[p0, p1, p2]);

        g.draw_region(&mut fb, &img, 0, 0, 3, 1, 2, 1, 1, LEFT | TOP);
        assert_eq!(&fb[8 + 1..8 + 4], &[p2, p1, p0]);

        // Overlapping same-row copy_area with left OOB source (-1 -> 0, width 4)
        g.copy_area(&mut fb, -1, 0, 4, 1, 0, 0, LEFT | TOP);
        assert_eq!(fb[0], 0);
        assert_eq!(fb[1], 0xFF00_0000);
        assert_eq!(fb[2], p0);
        assert_eq!(fb[3], p1);
    }

    #[test]
    fn draw_line_liang_barsky_clips_extreme_coords_and_draw_rect_avoids_double_corners() {
        let mut g = Graphics::new(16, 16);
        let bg = make_rgba(10, 20, 30, 255);
        let mut fb = vec![bg; 16 * 16];

        // Extreme diagonal must pre-clip via Liang-Barsky and finish instantaneously
        let red = make_rgba(255, 0, 0, 255);
        g.current_color = red;
        g.draw_line(&mut fb, i32::MIN, i32::MIN, i32::MAX, i32::MAX);
        for i in 0..16 {
            assert_eq!(fb[i * 16 + i], red, "diagonal pixel ({i},{i}) must be drawn");
        }
        // Completely offscreen extreme line must draw nothing
        let mut fb_off = vec![bg; 16 * 16];
        g.draw_line(&mut fb_off, -1_000_000_000, -100, 1_000_000_000, -100);
        assert!(fb_off.iter().all(|&p| p == bg));

        // draw_rect with negative width/height must draw nothing
        g.draw_rect(&mut fb_off, 2, 2, -5, 4);
        g.draw_rect(&mut fb_off, 2, 2, 4, -5);
        assert!(fb_off.iter().all(|&p| p == bg));

        // Translucent draw_rect must blend corners exactly once (same value as edge pixels)
        let mut fb_rect = vec![bg; 16 * 16];
        let semi = make_rgba(200, 100, 50, 128);
        let expected = blend_pixels(bg, semi);
        g.current_color = semi;
        g.draw_rect(&mut fb_rect, 2, 3, 5, 4);
        // Perimeter covers x in 2..=7, y in 3..=7 -> 2*(6) + 2*(3) = 18 pixels
        let mut drawn = 0usize;
        for y in 0..16 {
            for x in 0..16 {
                let on_border = (y == 3 || y == 7) && (2..=7).contains(&x)
                    || (x == 2 || x == 7) && (3..=7).contains(&y);
                let px = fb_rect[y * 16 + x];
                if on_border {
                    assert_eq!(px, expected, "border pixel ({x},{y}) must be blended exactly once");
                    drawn += 1;
                } else {
                    assert_eq!(px, bg, "interior/exterior pixel ({x},{y}) must stay unchanged");
                }
            }
        }
        assert_eq!(drawn, 18);
    }
}
