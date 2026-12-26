//! 4x4 column-major matrix algebra & projection helpers for M3G / MascotCapsule 3D.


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

    pub fn rotation_axis_angle(angle_deg: f32, ax: f32, ay: f32, az: f32) -> Option<Self> {
        let len_sq = ax * ax + ay * ay + az * az;
        if len_sq <= 1e-12 {
            return None;
        }
        let inv_len = 1.0 / len_sq.sqrt();
        let x = ax * inv_len;
        let y = ay * inv_len;
        let z = az * inv_len;
        let rad = angle_deg.to_radians();
        let (s, c) = rad.sin_cos();
        let omc = 1.0 - c;
        Some(Self {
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
        })
    }

    pub fn post_rotate(&mut self, angle_deg: f32, ax: f32, ay: f32, az: f32) {
        if let Some(r) = Self::rotation_axis_angle(angle_deg, ax, ay, az) {
            *self = self.mul(&r);
        }
    }

    pub fn pre_rotate(&mut self, angle_deg: f32, ax: f32, ay: f32, az: f32) {
        if let Some(r) = Self::rotation_axis_angle(angle_deg, ax, ay, az) {
            *self = r.mul(self);
        }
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

/// Converts an axis-angle rotation `(angle_deg, ax, ay, az)` into a unit quaternion `[qx, qy, qz, qw]`.
#[inline]
pub fn axis_angle_to_quat(angle_deg: f32, ax: f32, ay: f32, az: f32) -> [f32; 4] {
    let len_sq = ax * ax + ay * ay + az * az;
    if len_sq <= 1e-12 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv_len = 1.0 / len_sq.sqrt();
    let half = (angle_deg * 0.5).to_radians();
    let (s, c) = half.sin_cos();
    [ax * inv_len * s, ay * inv_len * s, az * inv_len * s, c]
}

/// Multiplies two quaternions `a * b` in `[qx, qy, qz, qw]` layout and renormalizes.
#[inline]
pub fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    let q = [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ];
    let norm = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if norm > 1e-12 {
        [q[0] / norm, q[1] / norm, q[2] / norm, q[3] / norm]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    }
}

/// Converts a quaternion `[qx, qy, qz, qw]` into JSR-184 `[angle_deg, ax, ay, az]`.
#[inline]
pub fn quat_to_axis_angle(q: [f32; 4]) -> [f32; 4] {
    let [qx, qy, qz, qw] = q;
    let norm = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt();
    if norm <= 1e-12 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let x = qx / norm;
    let y = qy / norm;
    let z = qz / norm;
    let w = (qw / norm).clamp(-1.0, 1.0);
    let sin_half = (x * x + y * y + z * z).sqrt();
    if sin_half <= 1e-6 {
        [0.0, 0.0, 0.0, 1.0]
    } else {
        let angle_deg = (2.0 * sin_half.atan2(w)).to_degrees();
        [angle_deg, x / sin_half, y / sin_half, z / sin_half]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_rotate_and_post_rotate_multiply_on_opposite_sides() {
        let mut post = Mat4::identity();
        post.post_rotate(90.0, 1.0, 0.0, 0.0);
        post.post_rotate(90.0, 0.0, 1.0, 0.0);

        let mut pre = Mat4::identity();
        pre.post_rotate(90.0, 1.0, 0.0, 0.0);
        pre.pre_rotate(90.0, 0.0, 1.0, 0.0);

        let v_post = post.transform_vec4([1.0, 0.0, 0.0, 1.0]);
        let v_pre = pre.transform_vec4([1.0, 0.0, 0.0, 1.0]);

        // R_x(90) * R_y(90) * (1,0,0) = R_x(90) * (0,0,-1) = (0,1,0)
        assert!(v_post[0].abs() < 1e-5);
        assert!((v_post[1] - 1.0).abs() < 1e-5);
        assert!(v_post[2].abs() < 1e-5);

        // R_y(90) * R_x(90) * (1,0,0) = R_y(90) * (1,0,0) = (0,0,-1)
        assert!(v_pre[0].abs() < 1e-5);
        assert!(v_pre[1].abs() < 1e-5);
        assert!((v_pre[2] + 1.0).abs() < 1e-5);
    }

    #[test]
    fn quat_mul_matches_matrix_post_and_pre_rotate() {
        let qx = axis_angle_to_quat(90.0, 1.0, 0.0, 0.0);
        let qy = axis_angle_to_quat(90.0, 0.0, 1.0, 0.0);

        let mut m_post = Mat4::identity();
        let q_post = quat_mul(qx, qy);
        m_post.post_rotate_quat(q_post[0], q_post[1], q_post[2], q_post[3]);
        let v_post = m_post.transform_vec4([1.0, 0.0, 0.0, 1.0]);
        assert!((v_post[1] - 1.0).abs() < 1e-5);

        let mut m_pre = Mat4::identity();
        let q_pre = quat_mul(qy, qx);
        m_pre.post_rotate_quat(q_pre[0], q_pre[1], q_pre[2], q_pre[3]);
        let v_pre = m_pre.transform_vec4([1.0, 0.0, 0.0, 1.0]);
        assert!((v_pre[2] + 1.0).abs() < 1e-5);
    }
}

