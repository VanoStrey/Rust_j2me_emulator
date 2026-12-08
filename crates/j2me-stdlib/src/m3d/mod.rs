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
#[derive(Debug, Clone, Copy)]
pub struct FogParams {
    pub mode: i32, // 80 = EXPONENTIAL, 81 = LINEAR
    pub color: u32, // RGBA8888
    pub near: f32,
    pub far: f32,
    pub density: f32,
}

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
    pub fog: Option<FogParams>,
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
            fog: None,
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
}

#[derive(Debug, Clone, Copy)]
struct ClipVertex {
    clip: [f32; 4],
    uv: [f32; 2],
    rgba: [f32; 4],
}

impl ClipVertex {
    #[inline]
    fn lerp(a: &Self, b: &Self, t: f32) -> Self {
        Self {
            clip: [
                a.clip[0] + (b.clip[0] - a.clip[0]) * t,
                a.clip[1] + (b.clip[1] - a.clip[1]) * t,
                a.clip[2] + (b.clip[2] - a.clip[2]) * t,
                a.clip[3] + (b.clip[3] - a.clip[3]) * t,
            ],
            uv: [
                a.uv[0] + (b.uv[0] - a.uv[0]) * t,
                a.uv[1] + (b.uv[1] - a.uv[1]) * t,
            ],
            rgba: [
                a.rgba[0] + (b.rgba[0] - a.rgba[0]) * t,
                a.rgba[1] + (b.rgba[1] - a.rgba[1]) * t,
                a.rgba[2] + (b.rgba[2] - a.rgba[2]) * t,
                a.rgba[3] + (b.rgba[3] - a.rgba[3]) * t,
            ],
        }
    }
}

/// Sutherland-Hodgman near-plane clipper in homogeneous clip space (`z >= -w`).
/// Produces 0, 3, or 4 vertices (0, 1, or 2 triangles) with zero heap allocations.
fn clip_triangle_near(
    v0: ClipVertex,
    v1: ClipVertex,
    v2: ClipVertex,
) -> ([ClipVertex; 4], usize) {
    let input = [v0, v1, v2];
    let mut out = [v0; 4];
    let mut count = 0usize;

    for i in 0..3 {
        let cur = input[i];
        let next = input[(i + 1) % 3];
        let cur_d = cur.clip[2] + cur.clip[3];
        let next_d = next.clip[2] + next.clip[3];
        let cur_in = cur_d >= 0.0 && cur.clip[3] > 1e-6;
        let next_in = next_d >= 0.0 && next.clip[3] > 1e-6;

        if cur_in && count < 4 {
            out[count] = cur;
            count += 1;
        }
        if cur_in != next_in && count < 4 {
            let denom = cur_d - next_d;
            if denom.abs() > 1e-8 {
                let t = (cur_d / denom).clamp(0.0, 1.0);
                out[count] = ClipVertex::lerp(&cur, &next, t);
                count += 1;
            }
        }
    }

    (out, count)
}

/// 4-tap bilinear texture sampler with configurable WRAP_CLAMP (240) / WRAP_REPEAT (241)
/// addressing and alpha-weighted RGB interpolation (prevents transparent texel RGB bleed).
#[inline]
fn sample_texture_bilinear(
    tex: &Image,
    u: f32,
    v: f32,
    wrap_s: i32,
    wrap_t: i32,
) -> (u8, u8, u8, u8) {
    let w = tex.width;
    let h = tex.height;
    if w <= 0 || h <= 0 || tex.pixels.is_empty() {
        return (255, 255, 255, 255);
    }
    let wf = w as f32;
    let hf = h as f32;
    let clamp_s = wrap_s == 240;
    let clamp_t = wrap_t == 240;

    let su = if clamp_s {
        u.clamp(0.0, 1.0)
    } else {
        u.rem_euclid(1.0)
    };
    let sv = if clamp_t {
        v.clamp(0.0, 1.0)
    } else {
        v.rem_euclid(1.0)
    };

    let fx = su * wf - 0.5;
    let fy = sv * hf - 0.5;

    let fx_floor = fx.floor();
    let fy_floor = fy.floor();
    let (x0, x1) = if clamp_s {
        let i0 = (fx_floor as i32).clamp(0, w - 1);
        let i1 = (i0 + 1).clamp(0, w - 1);
        (i0, i1)
    } else {
        let i0 = (fx_floor as i32).rem_euclid(w);
        (i0, (i0 + 1) % w)
    };
    let (y0, y1) = if clamp_t {
        let j0 = (fy_floor as i32).clamp(0, h - 1);
        let j1 = (j0 + 1).clamp(0, h - 1);
        (j0, j1)
    } else {
        let j0 = (fy_floor as i32).rem_euclid(h);
        (j0, (j0 + 1) % h)
    };

    let tx = (fx - fx_floor).clamp(0.0, 1.0);
    let ty = (fy - fy_floor).clamp(0.0, 1.0);

    let p00 = tex.pixels.get((y0 * w + x0) as usize).copied().unwrap_or(0xFFFF_FFFF);
    let p10 = tex.pixels.get((y0 * w + x1) as usize).copied().unwrap_or(0xFFFF_FFFF);
    let p01 = tex.pixels.get((y1 * w + x0) as usize).copied().unwrap_or(0xFFFF_FFFF);
    let p11 = tex.pixels.get((y1 * w + x1) as usize).copied().unwrap_or(0xFFFF_FFFF);

    let (r00, g00, b00, a00) = unpack_rgba(p00);
    let (r10, g10, b10, a10) = unpack_rgba(p10);
    let (r01, g01, b01, a01) = unpack_rgba(p01);
    let (r11, g11, b11, a11) = unpack_rgba(p11);

    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;

    let wa00 = w00 * (a00 as f32);
    let wa10 = w10 * (a10 as f32);
    let wa01 = w01 * (a01 as f32);
    let wa11 = w11 * (a11 as f32);
    let wa_sum = wa00 + wa10 + wa01 + wa11;
    let a = wa_sum.round().clamp(0.0, 255.0) as u8;
    if wa_sum <= 1e-3 {
        return (0, 0, 0, 0);
    }
    let inv_wa = 1.0 / wa_sum;
    let r = ((r00 as f32 * wa00 + r10 as f32 * wa10 + r01 as f32 * wa01 + r11 as f32 * wa11)
        * inv_wa)
        .round()
        .clamp(0.0, 255.0) as u8;
    let g = ((g00 as f32 * wa00 + g10 as f32 * wa10 + g01 as f32 * wa01 + g11 as f32 * wa11)
        * inv_wa)
        .round()
        .clamp(0.0, 255.0) as u8;
    let b = ((b00 as f32 * wa00 + b10 as f32 * wa10 + b01 as f32 * wa01 + b11 as f32 * wa11)
        * inv_wa)
        .round()
        .clamp(0.0, 255.0) as u8;
    (r, g, b, a)
}

impl SoftwareRenderer3D {
    /// Rasterizes a single 3D triangle with MVP transformation, Sutherland-Hodgman near-plane
    /// clipping, perspective-correct UV and color interpolation, depth test, and bilinear texture sampling.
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
        self.draw_triangle_ex(
            framebuffer,
            v0,
            v1,
            v2,
            mvp,
            texture,
            depth_test,
            depth_write,
            cull_mode,
            if alpha_blend { 64 } else { 68 },
            0.0,
            241,
            241,
            227,
        );
    }

    /// Extended M3G triangle rasterizer supporting full CompositingMode blending
    /// (`64=ALPHA`, `65=ALPHA_ADD`, `66=MODULATE`, `67=MODULATE_X2`, `68=REPLACE`),
    /// `alpha_threshold` cutout testing, per-axis `WRAP_CLAMP`/`WRAP_REPEAT`,
    /// and `Texture2D` blending modes (`224=ADD`, `226=DECAL`, `227=MODULATE`, `228=REPLACE`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_triangle_ex(
        &mut self,
        framebuffer: &mut [u32],
        v0: &Vertex3D,
        v1: &Vertex3D,
        v2: &Vertex3D,
        mvp: &Mat4,
        texture: Option<&Image>,
        depth_test: bool,
        depth_write: bool,
        cull_mode: i32,
        blending: i32,
        alpha_threshold: f32,
        wrap_s: i32,
        wrap_t: i32,
        tex_blending: i32,
    ) {
        let (r0, g0, b0, a0) = unpack_rgba(v0.color);
        let (r1, g1, b1, a1) = unpack_rgba(v1.color);
        let (r2, g2, b2, a2) = unpack_rgba(v2.color);

        let cv0 = ClipVertex {
            clip: mvp.transform_vec4([v0.pos[0], v0.pos[1], v0.pos[2], 1.0]),
            uv: v0.uv,
            rgba: [r0 as f32, g0 as f32, b0 as f32, a0 as f32],
        };
        let cv1 = ClipVertex {
            clip: mvp.transform_vec4([v1.pos[0], v1.pos[1], v1.pos[2], 1.0]),
            uv: v1.uv,
            rgba: [r1 as f32, g1 as f32, b1 as f32, a1 as f32],
        };
        let cv2 = ClipVertex {
            clip: mvp.transform_vec4([v2.pos[0], v2.pos[1], v2.pos[2], 1.0]),
            uv: v2.uv,
            rgba: [r2 as f32, g2 as f32, b2 as f32, a2 as f32],
        };

        let (clipped, count) = clip_triangle_near(cv0, cv1, cv2);
        if count < 3 {
            return;
        }

        self.rasterize_clipped_triangle(
            framebuffer,
            &clipped[0],
            &clipped[1],
            &clipped[2],
            texture,
            depth_test,
            depth_write,
            cull_mode,
            blending,
            alpha_threshold,
            wrap_s,
            wrap_t,
            tex_blending,
        );
        if count == 4 {
            self.rasterize_clipped_triangle(
                framebuffer,
                &clipped[0],
                &clipped[2],
                &clipped[3],
                texture,
                depth_test,
                depth_write,
                cull_mode,
                blending,
                alpha_threshold,
                wrap_s,
                wrap_t,
                tex_blending,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn rasterize_clipped_triangle(
        &mut self,
        framebuffer: &mut [u32],
        v0: &ClipVertex,
        v1: &ClipVertex,
        v2: &ClipVertex,
        texture: Option<&Image>,
        depth_test: bool,
        depth_write: bool,
        cull_mode: i32,
        blending: i32,
        alpha_threshold: f32,
        wrap_s: i32,
        wrap_t: i32,
        tex_blending: i32,
    ) {
        let c0 = v0.clip;
        let c1 = v1.clip;
        let c2 = v2.clip;

        if c0[3] <= 1e-6 || c1[3] <= 1e-6 || c2[3] <= 1e-6 {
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
                if depth_test && !(0.0..=1.0).contains(&z) {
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

                let mut vr = (w0 * v0.rgba[0] + w1 * v1.rgba[0] + w2 * v2.rgba[0])
                    .clamp(0.0, 255.0) as u8;
                let mut vg = (w0 * v0.rgba[1] + w1 * v1.rgba[1] + w2 * v2.rgba[1])
                    .clamp(0.0, 255.0) as u8;
                let mut vb = (w0 * v0.rgba[2] + w1 * v1.rgba[2] + w2 * v2.rgba[2])
                    .clamp(0.0, 255.0) as u8;
                let mut va = (w0 * v0.rgba[3] + w1 * v1.rgba[3] + w2 * v2.rgba[3])
                    .clamp(0.0, 255.0) as u8;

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
                        let (tr, tg, tb, ta) =
                            sample_texture_bilinear(tex, u, v, wrap_s, wrap_t);
                        match tex_blending {
                            228 => {
                                // FUNC_REPLACE: C = Ct, A = At
                                vr = tr;
                                vg = tg;
                                vb = tb;
                                va = ta;
                            }
                            226 => {
                                // FUNC_DECAL: C = Cf * (1 - At) + Ct * At, A = Af
                                let a = ta as u32;
                                let ia = 255 - a;
                                vr = ((vr as u32 * ia + tr as u32 * a + 128) / 255) as u8;
                                vg = ((vg as u32 * ia + tg as u32 * a + 128) / 255) as u8;
                                vb = ((vb as u32 * ia + tb as u32 * a + 128) / 255) as u8;
                            }
                            224 => {
                                // FUNC_ADD: C = min(Cf + Ct, 1), A = Af * At
                                vr = vr.saturating_add(tr);
                                vg = vg.saturating_add(tg);
                                vb = vb.saturating_add(tb);
                                va = ((va as u32 * ta as u32 + 128) / 255) as u8;
                            }
                            _ => {
                                // FUNC_MODULATE (227) & FUNC_BLEND (225)
                                vr = ((vr as u32 * tr as u32 + 128) / 255) as u8;
                                vg = ((vg as u32 * tg as u32 + 128) / 255) as u8;
                                vb = ((vb as u32 * tb as u32 + 128) / 255) as u8;
                                va = ((va as u32 * ta as u32 + 128) / 255) as u8;
                            }
                        }
                    }
                }

                let thresh_u8 = if alpha_threshold > 0.0 {
                    (alpha_threshold.clamp(0.0, 1.0) * 255.0).round() as u8
                } else if blending == 68 {
                    128
                } else {
                    0
                };
                if va == 0 || (thresh_u8 > 0 && va < thresh_u8) {
                    continue;
                }

                if let Some(fog) = self.fog {
                    let f = if fog.mode == 80 {
                        // EXPONENTIAL: f = exp(-density * z)
                        (-fog.density.max(0.0) * z).exp().clamp(0.0, 1.0)
                    } else {
                        // LINEAR: f = (far - z) / (far - near)
                        let span = (fog.far - fog.near).max(1e-5);
                        ((fog.far - z) / span).clamp(0.0, 1.0)
                    };
                    let (fr, fg, fb_c, _) = unpack_rgba(fog.color);
                    let inv_f = 1.0 - f;
                    vr = (vr as f32 * f + fr as f32 * inv_f).round().clamp(0.0, 255.0) as u8;
                    vg = (vg as f32 * f + fg as f32 * inv_f).round().clamp(0.0, 255.0) as u8;
                    vb = (vb as f32 * f + fb_c as f32 * inv_f).round().clamp(0.0, 255.0) as u8;
                }

                if depth_write {
                    self.depth_buffer[idx] = z;
                }

                match blending {
                    64 if va < 255 => {
                        // ALPHA
                        let bg = framebuffer[idx];
                        let (br, bg_g, bb, ba) = unpack_rgba(bg);
                        let a = va as u32;
                        let ia = 255 - a;
                        let r = ((vr as u32 * a + br as u32 * ia + 128) / 255) as u8;
                        let g = ((vg as u32 * a + bg_g as u32 * ia + 128) / 255) as u8;
                        let b = ((vb as u32 * a + bb as u32 * ia + 128) / 255) as u8;
                        framebuffer[idx] = make_rgba(r, g, b, va.max(ba));
                    }
                    65 => {
                        // ALPHA_ADD: dst + src * a
                        let bg = framebuffer[idx];
                        let (br, bg_g, bb, ba) = unpack_rgba(bg);
                        let a = va as u32;
                        let r = (br as u32 + (vr as u32 * a + 128) / 255).min(255) as u8;
                        let g = (bg_g as u32 + (vg as u32 * a + 128) / 255).min(255) as u8;
                        let b = (bb as u32 + (vb as u32 * a + 128) / 255).min(255) as u8;
                        framebuffer[idx] = make_rgba(r, g, b, ba.max(va));
                    }
                    66 => {
                        // MODULATE: dst * src
                        let bg = framebuffer[idx];
                        let (br, bg_g, bb, ba) = unpack_rgba(bg);
                        let r = ((br as u32 * vr as u32 + 128) / 255) as u8;
                        let g = ((bg_g as u32 * vg as u32 + 128) / 255) as u8;
                        let b = ((bb as u32 * vb as u32 + 128) / 255) as u8;
                        framebuffer[idx] = make_rgba(r, g, b, ba);
                    }
                    67 => {
                        // MODULATE_X2: 2 * dst * src
                        let bg = framebuffer[idx];
                        let (br, bg_g, bb, ba) = unpack_rgba(bg);
                        let r = ((br as u32 * vr as u32 * 2 + 128) / 255).min(255) as u8;
                        let g = ((bg_g as u32 * vg as u32 * 2 + 128) / 255).min(255) as u8;
                        let b = ((bb as u32 * vb as u32 * 2 + 128) / 255).min(255) as u8;
                        framebuffer[idx] = make_rgba(r, g, b, ba);
                    }
                    _ => {
                        framebuffer[idx] = make_rgba(vr, vg, vb, 255);
                    }
                }
            }
        }
    }

    /// Blits a JSR-184 `Background` `Image2D` across the active viewport with optional
    /// crop rectangle and `BORDER (32)` / `REPEAT (33)` tiling modes.
    #[allow(clippy::too_many_arguments)]
    pub fn blit_background_image(
        &self,
        framebuffer: &mut [u32],
        img: &Image,
        crop_x: i32,
        crop_y: i32,
        crop_w: i32,
        crop_h: i32,
        mode_x: i32,
        mode_y: i32,
    ) {
        if img.width <= 0 || img.height <= 0 || img.pixels.is_empty() {
            return;
        }
        let cw = if crop_w > 0 { crop_w } else { img.width };
        let ch = if crop_h > 0 { crop_h } else { img.height };
        let vx0 = self.viewport_x.max(0);
        let vy0 = self.viewport_y.max(0);
        let vx1 = (self.viewport_x + self.viewport_w).min(self.width);
        let vy1 = (self.viewport_y + self.viewport_h).min(self.height);
        let vw = (vx1 - vx0).max(1) as f32;
        let vh = (vy1 - vy0).max(1) as f32;

        for py in vy0..vy1 {
            let fy = ((py - vy0) as f32 + 0.5) / vh;
            let sy_raw = crop_y + (fy * ch as f32).floor() as i32;
            let sy = if mode_y == 33 {
                sy_raw.rem_euclid(img.height)
            } else if sy_raw < 0 || sy_raw >= img.height {
                continue;
            } else {
                sy_raw
            };
            let dst_row = (py * self.width) as usize;
            let src_row = (sy * img.width) as usize;
            for px in vx0..vx1 {
                let fx = ((px - vx0) as f32 + 0.5) / vw;
                let sx_raw = crop_x + (fx * cw as f32).floor() as i32;
                let sx = if mode_x == 33 {
                    sx_raw.rem_euclid(img.width)
                } else if sx_raw < 0 || sx_raw >= img.width {
                    continue;
                } else {
                    sx_raw
                };
                if let Some(&src_px) = img.pixels.get(src_row + sx as usize) {
                    let dst_idx = dst_row + px as usize;
                    if dst_idx < framebuffer.len() {
                        let (sr, sg, sb, sa) = unpack_rgba(src_px);
                        if sa == 255 {
                            framebuffer[dst_idx] = src_px;
                        } else if sa > 0 {
                            let (br, bg, bb, ba) = unpack_rgba(framebuffer[dst_idx]);
                            let a = sa as u32;
                            let ia = 255 - a;
                            let r = ((sr as u32 * a + br as u32 * ia + 128) / 255) as u8;
                            let g = ((sg as u32 * a + bg as u32 * ia + 128) / 255) as u8;
                            let b = ((sb as u32 * a + bb as u32 * ia + 128) / 255) as u8;
                            framebuffer[dst_idx] = make_rgba(r, g, b, sa.max(ba));
                        }
                    }
                }
            }
        }
    }

    /// Renders a JSR-184 `Sprite3D` billboard quad (scaled or unscaled) with depth test/write
    /// and CompositingMode blending.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_sprite3d(
        &mut self,
        framebuffer: &mut [u32],
        img: &Image,
        model_mat: &Mat4,
        scaled: bool,
        crop_x: i32,
        crop_y: i32,
        crop_w: i32,
        crop_h: i32,
        depth_test: bool,
        depth_write: bool,
        blending: i32,
        alpha_threshold: f32,
    ) {
        if img.width <= 0 || img.height <= 0 || img.pixels.is_empty() {
            return;
        }
        let mv = self.camera_view.mul(model_mat);
        let center_view = mv.transform_vec4([0.0, 0.0, 0.0, 1.0]);
        let center_clip = self.camera_proj.transform_vec4(center_view);
        if center_clip[3] <= 1e-4 || center_clip[2] + center_clip[3] < 0.0 {
            return;
        }
        let inv_w = 1.0 / center_clip[3];
        let ndc_x = center_clip[0] * inv_w;
        let ndc_y = center_clip[1] * inv_w;
        let sz = (center_clip[2] * inv_w) * 0.5 + 0.5;
        if depth_test && !(0.0..=1.0).contains(&sz) {
            return;
        }

        let vw = self.viewport_w as f32;
        let vh = self.viewport_h as f32;
        let cx = self.viewport_x as f32 + (ndc_x * 0.5 + 0.5) * vw;
        let cy = self.viewport_y as f32 + (0.5 - ndc_y * 0.5) * vh;

        let src_w = if crop_w != 0 { crop_w.abs() } else { img.width };
        let src_h = if crop_h != 0 { crop_h.abs() } else { img.height };
        let flip_x = crop_w < 0;
        let flip_y = crop_h < 0;

        let (draw_w, draw_h) = if scaled {
            // Project unit X/Y vectors from model space to compute billboard screen extent
            let rx = mv.transform_vec4([0.5, 0.0, 0.0, 1.0]);
            let ry = mv.transform_vec4([0.0, 0.5, 0.0, 1.0]);
            let dx = (rx[0] - center_view[0]).hypot(rx[1] - center_view[1]).hypot(rx[2] - center_view[2]);
            let dy = (ry[0] - center_view[0]).hypot(ry[1] - center_view[1]).hypot(ry[2] - center_view[2]);
            let px_half = self.camera_proj.transform_vec4([center_view[0] + dx, center_view[1], center_view[2], 1.0]);
            let py_half = self.camera_proj.transform_vec4([center_view[0], center_view[1] + dy, center_view[2], 1.0]);
            let w_px = ((px_half[0] / px_half[3].max(1e-4) - ndc_x).abs() * vw).max(1.0);
            let h_px = ((py_half[1] / py_half[3].max(1e-4) - ndc_y).abs() * vh).max(1.0);
            (w_px, h_px)
        } else {
            (src_w as f32, src_h as f32)
        };

        let x0 = (cx - draw_w * 0.5).floor() as i32;
        let y0 = (cy - draw_h * 0.5).floor() as i32;
        let x1 = (cx + draw_w * 0.5).ceil() as i32;
        let y1 = (cy + draw_h * 0.5).ceil() as i32;

        let min_x = x0.max(self.viewport_x).max(0);
        let max_x = (x1 - 1).min(self.viewport_x + self.viewport_w - 1).min(self.width - 1);
        let min_y = y0.max(self.viewport_y).max(0);
        let max_y = (y1 - 1).min(self.viewport_y + self.viewport_h - 1).min(self.height - 1);
        if min_x > max_x || min_y > max_y {
            return;
        }

        let thresh_u8 = if alpha_threshold > 0.0 {
            (alpha_threshold.clamp(0.0, 1.0) * 255.0).round() as u8
        } else if blending == 68 {
            128
        } else {
            0
        };

        for py in min_y..=max_y {
            let mut v = ((py as f32 + 0.5) - (cy - draw_h * 0.5)) / draw_h.max(1.0);
            if flip_y {
                v = 1.0 - v;
            }
            let sy = (crop_y + (v * src_h as f32).floor() as i32).clamp(0, img.height - 1);
            let dst_row = (py * self.width) as usize;
            let src_row = (sy * img.width) as usize;
            for px in min_x..=max_x {
                let mut u = ((px as f32 + 0.5) - (cx - draw_w * 0.5)) / draw_w.max(1.0);
                if flip_x {
                    u = 1.0 - u;
                }
                let sx = (crop_x + (u * src_w as f32).floor() as i32).clamp(0, img.width - 1);
                let idx = dst_row + px as usize;
                if idx >= framebuffer.len() || idx >= self.depth_buffer.len() {
                    continue;
                }
                if depth_test && sz >= self.depth_buffer[idx] {
                    continue;
                }
                let src_px = img.pixels.get(src_row + sx as usize).copied().unwrap_or(0);
                let (vr, vg, vb, va) = unpack_rgba(src_px);
                if va == 0 || (thresh_u8 > 0 && va < thresh_u8) {
                    continue;
                }
                if depth_write {
                    self.depth_buffer[idx] = sz;
                }
                match blending {
                    64 if va < 255 => {
                        let (br, bg, bb, ba) = unpack_rgba(framebuffer[idx]);
                        let a = va as u32;
                        let ia = 255 - a;
                        let r = ((vr as u32 * a + br as u32 * ia + 128) / 255) as u8;
                        let g = ((vg as u32 * a + bg as u32 * ia + 128) / 255) as u8;
                        let b = ((vb as u32 * a + bb as u32 * ia + 128) / 255) as u8;
                        framebuffer[idx] = make_rgba(r, g, b, va.max(ba));
                    }
                    65 => {
                        let (br, bg, bb, ba) = unpack_rgba(framebuffer[idx]);
                        let a = va as u32;
                        let r = (br as u32 + (vr as u32 * a + 128) / 255).min(255) as u8;
                        let g = (bg as u32 + (vg as u32 * a + 128) / 255).min(255) as u8;
                        let b = (bb as u32 + (vb as u32 * a + 128) / 255).min(255) as u8;
                        framebuffer[idx] = make_rgba(r, g, b, ba.max(va));
                    }
                    66 => {
                        let (br, bg, bb, ba) = unpack_rgba(framebuffer[idx]);
                        let r = ((br as u32 * vr as u32 + 128) / 255) as u8;
                        let g = ((bg as u32 * vg as u32 + 128) / 255) as u8;
                        let b = ((bb as u32 * vb as u32 + 128) / 255) as u8;
                        framebuffer[idx] = make_rgba(r, g, b, ba);
                    }
                    67 => {
                        let (br, bg, bb, ba) = unpack_rgba(framebuffer[idx]);
                        let r = ((br as u32 * vr as u32 * 2 + 128) / 255).min(255) as u8;
                        let g = ((bg as u32 * vg as u32 * 2 + 128) / 255).min(255) as u8;
                        let b = ((bb as u32 * vb as u32 * 2 + 128) / 255).min(255) as u8;
                        framebuffer[idx] = make_rgba(r, g, b, ba);
                    }
                    _ => {
                        framebuffer[idx] = make_rgba(vr, vg, vb, 255);
                    }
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
