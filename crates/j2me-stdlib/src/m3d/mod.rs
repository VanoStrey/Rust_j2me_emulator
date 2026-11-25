// Software 3D Engine for J2ME: JSR-184 (Mobile 3D Graphics / M3G) & MascotCapsule Micro3D v3
// Pure Rust software pipeline with 4x4 matrix math, fixed-point 12-bit math (MascotCapsule 4096),
// 32-bit Z-buffer, perspective-correct barycentric triangle rasterization, texture mapping,
// vertex color shading, and alpha blending.

use crate::midp::lcdui::image::{make_rgba, unpack_rgba, Image};

/// 4x4 homogeneous column-major or row-major transformation matrix (M3G uses 16 floats row-major).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Mat4 {
    pub m: [f32; 16],
}

impl Default for Mat4 {
    fn default() -> Self {
        Self::identity()
    }
}

impl Mat4 {
    #[inline]
    pub const fn identity() -> Self {
        Self {
            m: [
                1.0, 0.0, 0.0, 0.0, // row 0
                0.0, 1.0, 0.0, 0.0, // row 1
                0.0, 0.0, 1.0, 0.0, // row 2
                0.0, 0.0, 0.0, 1.0, // row 3
            ],
        }
    }

    #[inline]
    pub fn from_slice(src: &[f32]) -> Self {
        let mut mat = Self::identity();
        let n = src.len().min(16);
        mat.m[..n].copy_from_slice(&src[..n]);
        mat
    }

    #[inline]
    pub fn mul(&self, rhs: &Self) -> Self {
        let a = &self.m;
        let b = &rhs.m;
        let mut out = [0.0f32; 16];
        for r in 0..4 {
            let r4 = r * 4;
            let a0 = a[r4];
            let a1 = a[r4 + 1];
            let a2 = a[r4 + 2];
            let a3 = a[r4 + 3];
            out[r4] = a0 * b[0] + a1 * b[4] + a2 * b[8] + a3 * b[12];
            out[r4 + 1] = a0 * b[1] + a1 * b[5] + a2 * b[9] + a3 * b[13];
            out[r4 + 2] = a0 * b[2] + a1 * b[6] + a2 * b[10] + a3 * b[14];
            out[r4 + 3] = a0 * b[3] + a1 * b[7] + a2 * b[11] + a3 * b[15];
        }
        Self { m: out }
    }

    #[inline]
    pub fn post_translate(&mut self, tx: f32, ty: f32, tz: f32) {
        let t = Self {
            m: [
                1.0, 0.0, 0.0, tx, 0.0, 1.0, 0.0, ty, 0.0, 0.0, 1.0, tz, 0.0, 0.0, 0.0, 1.0,
            ],
        };
        *self = self.mul(&t);
    }

    #[inline]
    pub fn post_scale(&mut self, sx: f32, sy: f32, sz: f32) {
        let s = Self {
            m: [
                sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, sz, 0.0, 0.0, 0.0, 0.0, 1.0,
            ],
        };
        *self = self.mul(&s);
    }

    pub fn post_rotate(&mut self, angle_deg: f32, ax: f32, ay: f32, az: f32) {
        let len_sq = ax * ax + ay * ay + az * az;
        if len_sq <= 1e-12 {
            return;
        }
        let inv_len = 1.0 / len_sq.sqrt();
        let x = ax * inv_len;
        let y = ay * inv_len;
        let z = az * inv_len;
        let rad = angle_deg.to_radians();
        let (s, c) = rad.sin_cos();
        let omc = 1.0 - c;
        let r = Self {
            m: [
                x * x * omc + c,
                x * y * omc - z * s,
                x * z * omc + y * s,
                0.0,
                y * x * omc + z * s,
                y * y * omc + c,
                y * z * omc - x * s,
                0.0,
                z * x * omc - y * s,
                z * y * omc + x * s,
                z * z * omc + c,
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
            ],
        };
        *self = self.mul(&r);
    }

    pub fn post_rotate_quat(&mut self, qx: f32, qy: f32, qz: f32, qw: f32) {
        let norm = qx * qx + qy * qy + qz * qz + qw * qw;
        if norm <= 1e-12 {
            return;
        }
        let s = 2.0 / norm;
        let xx = qx * qx * s;
        let yy = qy * qy * s;
        let zz = qz * qz * s;
        let xy = qx * qy * s;
        let xz = qx * qz * s;
        let yz = qy * qz * s;
        let wx = qw * qx * s;
        let wy = qw * qy * s;
        let wz = qw * qz * s;
        let r = Self {
            m: [
                1.0 - (yy + zz),
                xy - wz,
                xz + wy,
                0.0,
                xy + wz,
                1.0 - (xx + zz),
                yz - wx,
                0.0,
                xz - wy,
                yz + wx,
                1.0 - (xx + yy),
                0.0,
                0.0,
                0.0,
                0.0,
                1.0,
            ],
        };
        *self = self.mul(&r);
    }

    pub fn transpose(&mut self) {
        let m = self.m;
        self.m = [
            m[0], m[4], m[8], m[12], m[1], m[5], m[9], m[13], m[2], m[6], m[10], m[14], m[3],
            m[7], m[11], m[15],
        ];
    }

    pub fn invert(&mut self) -> bool {
        let m = &self.m;
        let mut inv = [0.0f32; 16];

        inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15]
            + m[9] * m[7] * m[14]
            + m[13] * m[6] * m[11]
            - m[13] * m[7] * m[10];
        inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15]
            - m[8] * m[7] * m[14]
            - m[12] * m[6] * m[11]
            + m[12] * m[7] * m[10];
        inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15]
            + m[8] * m[7] * m[13]
            + m[12] * m[5] * m[11]
            - m[12] * m[7] * m[9];
        inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14]
            - m[8] * m[6] * m[13]
            - m[12] * m[5] * m[10]
            + m[12] * m[6] * m[9];
        inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15]
            - m[9] * m[3] * m[14]
            - m[13] * m[2] * m[11]
            + m[13] * m[3] * m[10];
        inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15]
            + m[8] * m[3] * m[14]
            + m[12] * m[2] * m[11]
            - m[12] * m[3] * m[10];
        inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15]
            - m[8] * m[3] * m[13]
            - m[12] * m[1] * m[11]
            + m[12] * m[3] * m[9];
        inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14]
            + m[8] * m[2] * m[13]
            + m[12] * m[1] * m[10]
            - m[12] * m[2] * m[9];
        inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15]
            + m[5] * m[3] * m[14]
            + m[13] * m[2] * m[7]
            - m[13] * m[3] * m[6];
        inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15]
            - m[4] * m[3] * m[14]
            - m[12] * m[2] * m[7]
            + m[12] * m[3] * m[6];
        inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15]
            + m[4] * m[3] * m[13]
            + m[12] * m[1] * m[7]
            - m[12] * m[3] * m[5];
        inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14]
            - m[4] * m[2] * m[13]
            - m[12] * m[1] * m[6]
            + m[12] * m[2] * m[5];
        inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11]
            - m[5] * m[3] * m[10]
            - m[9] * m[2] * m[7]
            + m[9] * m[3] * m[6];
        inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11]
            + m[4] * m[3] * m[10]
            + m[8] * m[2] * m[7]
            - m[8] * m[3] * m[6];
        inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11]
            - m[4] * m[3] * m[9]
            - m[8] * m[1] * m[7]
            + m[8] * m[3] * m[5];
        inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10]
            + m[4] * m[2] * m[9]
            + m[8] * m[1] * m[6]
            - m[8] * m[2] * m[5];

        let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
        if det.abs() <= 1e-12 {
            return false;
        }
        let inv_det = 1.0 / det;
        for (dst, &val) in self.m.iter_mut().zip(inv.iter()) {
            *dst = val * inv_det;
        }
        true
    }

    #[inline]
    pub fn transform_vec4(&self, v: [f32; 4]) -> [f32; 4] {
        let m = &self.m;
        [
            m[0] * v[0] + m[1] * v[1] + m[2] * v[2] + m[3] * v[3],
            m[4] * v[0] + m[5] * v[1] + m[6] * v[2] + m[7] * v[3],
            m[8] * v[0] + m[9] * v[1] + m[10] * v[2] + m[11] * v[3],
            m[12] * v[0] + m[13] * v[1] + m[14] * v[2] + m[15] * v[3],
        ]
    }

    pub fn perspective(fovy_deg: f32, aspect: f32, near: f32, far: f32) -> Self {
        let fovy = fovy_deg.clamp(1.0, 179.0).to_radians();
        let f = 1.0 / (fovy * 0.5).tan();
        let a = if aspect.abs() > 1e-5 { aspect } else { 1.0 };
        let nf = (near - far).min(-1e-4);
        Self {
            m: [
                f / a,
                0.0,
                0.0,
                0.0,
                0.0,
                f,
                0.0,
                0.0,
                0.0,
                0.0,
                (far + near) / nf,
                (2.0 * far * near) / nf,
                0.0,
                0.0,
                -1.0,
                0.0,
            ],
        }
    }

    pub fn parallel(height: f32, aspect: f32, near: f32, far: f32) -> Self {
        let h = if height.abs() > 1e-5 { height } else { 1.0 };
        let w = h * if aspect.abs() > 1e-5 { aspect } else { 1.0 };
        let nf = (near - far).min(-1e-4);
        Self {
            m: [
                2.0 / w,
                0.0,
                0.0,
                0.0,
                0.0,
                2.0 / h,
                0.0,
                0.0,
                0.0,
                0.0,
                2.0 / nf,
                (far + near) / nf,
                0.0,
                0.0,
                0.0,
                1.0,
            ],
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Vertex3D {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: u32, // RGBA8888 (internal format matching Image/Graphics)
}

/// Software Z-buffer and triangle rasterizer shared by M3G and MascotCapsule v3.
#[derive(Debug, Clone)]
pub struct SoftwareRenderer3D {
    pub width: i32,
    pub height: i32,
    pub viewport_x: i32,
    pub viewport_y: i32,
    pub viewport_w: i32,
    pub viewport_h: i32,
    pub depth_buffer: Vec<f32>,
    pub camera_proj: Mat4,
    pub camera_view: Mat4,
}

impl Default for SoftwareRenderer3D {
    fn default() -> Self {
        Self::new(240, 320)
    }
}

impl SoftwareRenderer3D {
    pub fn new(width: i32, height: i32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        Self {
            width: w,
            height: h,
            viewport_x: 0,
            viewport_y: 0,
            viewport_w: w,
            viewport_h: h,
            depth_buffer: vec![1.0; (w * h) as usize],
            camera_proj: Mat4::perspective(60.0, w as f32 / h as f32, 0.1, 1000.0),
            camera_view: Mat4::identity(),
        }
    }

    pub fn resize(&mut self, width: i32, height: i32) {
        let w = width.max(1);
        let h = height.max(1);
        if self.width != w || self.height != h {
            self.width = w;
            self.height = h;
            self.viewport_x = 0;
            self.viewport_y = 0;
            self.viewport_w = w;
            self.viewport_h = h;
            self.depth_buffer.resize((w * h) as usize, 1.0);
        }
    }

    pub fn set_viewport(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.viewport_x = x.clamp(0, self.width);
        self.viewport_y = y.clamp(0, self.height);
        self.viewport_w = w.clamp(1, (self.width - self.viewport_x).max(1));
        self.viewport_h = h.clamp(1, (self.height - self.viewport_y).max(1));
    }

    pub fn clear_depth(&mut self) {
        self.depth_buffer.fill(1.0);
    }

    pub fn clear_color(&self, framebuffer: &mut [u32], rgba_color: u32) {
        let x0 = self.viewport_x.max(0);
        let y0 = self.viewport_y.max(0);
        let x1 = (self.viewport_x + self.viewport_w).min(self.width);
        let y1 = (self.viewport_y + self.viewport_h).min(self.height);
        if x0 == 0 && y0 == 0 && x1 == self.width && y1 == self.height {
            framebuffer.fill(rgba_color);
            return;
        }
        for y in y0..y1 {
            let start = (y * self.width + x0) as usize;
            let end = (y * self.width + x1) as usize;
            if end <= framebuffer.len() {
                framebuffer[start..end].fill(rgba_color);
            }
        }
    }

    /// Rasterizes a single 3D triangle with MVP transformation, near-plane check,
    /// perspective-correct UV and color interpolation, depth test, and optional texture.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_triangle(
        &mut self,
        framebuffer: &mut [u32],
        v0: &Vertex3D,
        v1: &Vertex3D,
        v2: &Vertex3D,
        mvp: &Mat4,
        texture: Option<&Image>,
        depth_test: bool,
        depth_write: bool,
        cull_mode: i32, // 160=CULL_BACK, 161=CULL_FRONT, 162=CULL_NONE
        alpha_blend: bool,
    ) {
        let c0 = mvp.transform_vec4([v0.pos[0], v0.pos[1], v0.pos[2], 1.0]);
        let c1 = mvp.transform_vec4([v1.pos[0], v1.pos[1], v1.pos[2], 1.0]);
        let c2 = mvp.transform_vec4([v2.pos[0], v2.pos[1], v2.pos[2], 1.0]);

        // Reject triangles behind near plane
        if c0[3] <= 0.001 || c1[3] <= 0.001 || c2[3] <= 0.001 {
            return;
        }

        let inv_w0 = 1.0 / c0[3];
        let inv_w1 = 1.0 / c1[3];
        let inv_w2 = 1.0 / c2[3];

        let ndc0 = [c0[0] * inv_w0, c0[1] * inv_w0, c0[2] * inv_w0];
        let ndc1 = [c1[0] * inv_w1, c1[1] * inv_w1, c1[2] * inv_w1];
        let ndc2 = [c2[0] * inv_w2, c2[1] * inv_w2, c2[2] * inv_w2];

        let vx = self.viewport_x as f32;
        let vy = self.viewport_y as f32;
        let vw = self.viewport_w as f32;
        let vh = self.viewport_h as f32;

        let sx0 = vx + (ndc0[0] * 0.5 + 0.5) * vw;
        let sy0 = vy + (0.5 - ndc0[1] * 0.5) * vh;
        let sz0 = ndc0[2] * 0.5 + 0.5;

        let sx1 = vx + (ndc1[0] * 0.5 + 0.5) * vw;
        let sy1 = vy + (0.5 - ndc1[1] * 0.5) * vh;
        let sz1 = ndc1[2] * 0.5 + 0.5;

        let sx2 = vx + (ndc2[0] * 0.5 + 0.5) * vw;
        let sy2 = vy + (0.5 - ndc2[1] * 0.5) * vh;
        let sz2 = ndc2[2] * 0.5 + 0.5;

        let area = (sx1 - sx0) * (sy2 - sy0) - (sy1 - sy0) * (sx2 - sx0);
        if area.abs() < 1e-4 {
            return;
        }
        // In screen coords (Y down), CCW in 3D maps to area < 0
        if cull_mode == 160 && area > 0.0 {
            return;
        }
        if cull_mode == 161 && area < 0.0 {
            return;
        }

        let min_x = sx0
            .min(sx1)
            .min(sx2)
            .floor()
            .max(self.viewport_x as f32)
            .max(0.0) as i32;
        let max_x = sx0
            .max(sx1)
            .max(sx2)
            .ceil()
            .min((self.viewport_x + self.viewport_w - 1) as f32)
            .min((self.width - 1) as f32) as i32;
        let min_y = sy0
            .min(sy1)
            .min(sy2)
            .floor()
            .max(self.viewport_y as f32)
            .max(0.0) as i32;
        let max_y = sy0
            .max(sy1)
            .max(sy2)
            .ceil()
            .min((self.viewport_y + self.viewport_h - 1) as f32)
            .min((self.height - 1) as f32) as i32;

        if min_x > max_x || min_y > max_y {
            return;
        }

        let inv_area = 1.0 / area;
        let (r0, g0, b0, a0) = unpack_rgba(v0.color);
        let (r1, g1, b1, a1) = unpack_rgba(v1.color);
        let (r2, g2, b2, a2) = unpack_rgba(v2.color);

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            let row_offset = (py * self.width) as usize;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;

                let w0 = ((sx1 - fx) * (sy2 - fy) - (sy1 - fy) * (sx2 - fx)) * inv_area;
                let w1 = ((sx2 - fx) * (sy0 - fy) - (sy2 - fy) * (sx0 - fx)) * inv_area;
                let w2 = 1.0 - w0 - w1;

                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }

                let z = w0 * sz0 + w1 * sz1 + w2 * sz2;
                if !(0.0..=1.0).contains(&z) {
                    continue;
                }

                let idx = row_offset + (px as usize);
                if idx >= framebuffer.len() || idx >= self.depth_buffer.len() {
                    continue;
                }

                if depth_test && z >= self.depth_buffer[idx] {
                    continue;
                }

                let interp_inv_w = w0 * inv_w0 + w1 * inv_w1 + w2 * inv_w2;
                let persp_w = if interp_inv_w.abs() > 1e-8 {
                    1.0 / interp_inv_w
                } else {
                    1.0
                };

                let mut vr = ((w0 * (r0 as f32) + w1 * (r1 as f32) + w2 * (r2 as f32))
                    .clamp(0.0, 255.0)) as u8;
                let mut vg = ((w0 * (g0 as f32) + w1 * (g1 as f32) + w2 * (g2 as f32))
                    .clamp(0.0, 255.0)) as u8;
                let mut vb = ((w0 * (b0 as f32) + w1 * (b1 as f32) + w2 * (b2 as f32))
                    .clamp(0.0, 255.0)) as u8;
                let mut va = ((w0 * (a0 as f32) + w1 * (a1 as f32) + w2 * (a2 as f32))
                    .clamp(0.0, 255.0)) as u8;

                if let Some(tex) = texture {
                    if tex.width > 0 && tex.height > 0 {
                        let u = (w0 * v0.uv[0] * inv_w0
                            + w1 * v1.uv[0] * inv_w1
                            + w2 * v2.uv[0] * inv_w2)
                            * persp_w;
                        let v = (w0 * v0.uv[1] * inv_w0
                            + w1 * v1.uv[1] * inv_w1
                            + w2 * v2.uv[1] * inv_w2)
                            * persp_w;
                        let tu = (u.rem_euclid(1.0) * (tex.width as f32)) as i32;
                        let tv = (v.rem_euclid(1.0) * (tex.height as f32)) as i32;
                        let tx = tu.clamp(0, tex.width - 1);
                        let ty = tv.clamp(0, tex.height - 1);
                        let tex_px = tex.pixels[(ty * tex.width + tx) as usize];
                        let (tr, tg, tb, ta) = unpack_rgba(tex_px);
                        vr = ((vr as u32 * tr as u32 + 128) / 255) as u8;
                        vg = ((vg as u32 * tg as u32 + 128) / 255) as u8;
                        vb = ((vb as u32 * tb as u32 + 128) / 255) as u8;
                        va = ((va as u32 * ta as u32 + 128) / 255) as u8;
                    }
                }

                if va == 0 {
                    continue;
                }

                if depth_write {
                    self.depth_buffer[idx] = z;
                }

                if alpha_blend && va < 255 {
                    let bg = framebuffer[idx];
                    let (br, bg_g, bb, ba) = unpack_rgba(bg);
                    let a = va as u32;
                    let ia = 255 - a;
                    let r = ((vr as u32 * a + br as u32 * ia + 128) / 255) as u8;
                    let g = ((vg as u32 * a + bg_g as u32 * ia + 128) / 255) as u8;
                    let b = ((vb as u32 * a + bb as u32 * ia + 128) / 255) as u8;
                    framebuffer[idx] = make_rgba(r, g, b, va.max(ba));
                } else {
                    framebuffer[idx] = make_rgba(vr, vg, vb, 255);
                }
            }
        }
    }
}

/// MascotCapsule Micro3D v3 fixed-point math utilities (1 full circle = 4096 units, 1.0 = 4096).
pub struct MascotUtil3D;

impl MascotUtil3D {
    #[inline]
    pub fn sin(angle: i32) -> i32 {
        let rad = (angle as f64) * std::f64::consts::TAU / 4096.0;
        (rad.sin() * 4096.0).round() as i32
    }

    #[inline]
    pub fn cos(angle: i32) -> i32 {
        let rad = (angle as f64) * std::f64::consts::TAU / 4096.0;
        (rad.cos() * 4096.0).round() as i32
    }

    #[inline]
    pub fn sqrt(x: i32) -> i32 {
        if x <= 0 {
            0
        } else {
            (x as f64).sqrt().floor() as i32
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct MascotFigure {
    pub id: i32,
    pub pattern: i32,
}

#[derive(Debug, Clone, Default)]
pub struct MascotActionTable {
    pub id: i32,
    pub num_actions: i32,
}

#[derive(Debug, Clone, Default)]
pub struct MascotGraphics3D {
    pub width: i32,
    pub height: i32,
}

impl MascotGraphics3D {
    pub fn new(width: i32, height: i32) -> Self {
        Self { width, height }
    }
}
