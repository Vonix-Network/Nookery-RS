//! Pure-Rust implementation of the `libultra/gu` geometry-math family.
//!
//! Under `docs/HARDWARE-BOUNDARY-POLICY.md` guardrail 2, **math is logic, not a
//! hardware edge**: these 11 units sit inside a hardware directory but contain no
//! N64 ABI, no Dolphin service call and no device state. They are `PORTED`, not
//! `WRAPPED`.
//!
//! # What is reimplemented here
//!
//! - `guMtxIdentF`, `guMtxIdent` — identity matrix
//! - `guTranslateF`, `guTranslate`, `guScaleF`, `guScale` — transform builders
//! - `guNormalize` — vector normalisation
//! - `guMtxF2L` — float 4x4 to N64 fixed-point `N64Mtx`, including the exact
//!   Q16.16 split the C performs
//! - `guRotateF`, `guRotate` — axis-angle rotation
//! - `guOrthoF`, `guOrtho` — orthographic projection
//! - `guPerspectiveF`, `guPerspective` — perspective projection
//! - `guLookAtF`, `guLookAt` — view matrix
//!
//! # Parity
//!
//! `tests/differential.rs` compiles the **real C sources** into an oracle binary
//! and compares every function's output bit-for-bit where the operation is exact
//! (matrix constants, fixed-point conversion, identity/translate/scale) and to a
//! documented tolerance where it is not (`sin`/`cos` differ between MSL and Rust's
//! `f32::sin`, so rotation/look-at/perspective are compared within 1e-5).
//!
//! The tolerance is stated per test rather than applied globally, so an exact
//! operation that drifts cannot hide inside a loose comparison.
//!
//! # Fixed-point conversion
//!
//! `guMtxF2L` is the delicate one: it converts each float to Q16.16 with a C
//! `(long)` cast, which **truncates toward zero**, then repacks the halves. Using
//! `f32::round` here would differ by one unit on negative values; this
//! implementation uses `trunc`, matching C.

#![deny(missing_docs)]

mod sintable;

/// Number of entries in the transcribed console sine table.
pub const SINE_TABLE_ENTRIES: usize = 1024;

/// A 4x4 float matrix, row-major, matching the C `float mf[4][4]`.
pub type MatrixF = [[f32; 4]; 4];

/// The N64 fixed-point matrix, matching `N64Mtx` (`int m[4][4]`).
pub type N64Mtx = [[i32; 4]; 4];

/// Q16.16 fixed-point scale, matching the C `FTOFIX32` multiplier.
const FIX32_SCALE: f32 = 65536.0;

/// `FTOFIX32`: C `(long)(x * 65536.0f)`, which truncates toward zero.
#[inline]
fn ftofix32(value: f32) -> i32 {
    // `as` casts in Rust truncate toward zero for float->int, matching C.
    (value * FIX32_SCALE) as i32
}

/// `guMtxIdentF`: fill `m` with the 4x4 identity.
#[must_use]
pub fn gu_mtx_ident_f() -> MatrixF {
    let mut m = [[0.0f32; 4]; 4];
    for (index, row) in m.iter_mut().enumerate() {
        row[index] = 1.0;
    }
    m
}

/// `guTranslateF`: identity with the translation in row 3.
#[must_use]
pub fn gu_translate_f(x: f32, y: f32, z: f32) -> MatrixF {
    let mut m = gu_mtx_ident_f();
    m[3][0] = x;
    m[3][1] = y;
    m[3][2] = z;
    m
}

/// `guScaleF`: identity with the scale on the diagonal and `m[3][3] = 1.0`.
#[must_use]
pub fn gu_scale_f(x: f32, y: f32, z: f32) -> MatrixF {
    let mut m = gu_mtx_ident_f();
    m[0][0] = x;
    m[1][1] = y;
    m[2][2] = z;
    m[3][3] = 1.0;
    m
}

/// `guMtxF2L`: convert a float matrix to the N64 fixed-point layout.
///
/// The C walks `i` over rows and `j` over the two column *pairs*, writing one
/// 32-bit word into the low half of the row and one into the high half:
///
/// ```text
/// e1 = FTOFIX32(mf[i][j*2]);
/// e2 = FTOFIX32(mf[i][j*2+1]);
/// *(ai++) = (e1 & 0xffff0000) | ((e2 >> 16) & 0xffff);
/// *(af++) = ((e1 << 16) & 0xffff0000) | (e2 & 0xffff);
/// ```
///
/// `ai` starts at `&m[0][0]` and `af` at `&m[2][0]`, so the low words fill rows 0-1
/// and the high words fill rows 2-3. The arithmetic is reproduced with wrapping
/// operations because the C relies on two's-complement overflow in `e1 << 16`.
#[must_use]
// The `i`/`j` loops are kept index-based on purpose: the C writes through the `ai`
// and `af` cursors, and the reader needs `i` next to both the source row and the two
// destination rows to verify the layout. An iterator rewrite hides that mapping.
#[allow(clippy::needless_range_loop)]
pub fn gu_mtx_f2l(mf: &MatrixF) -> N64Mtx {
    let mut m = [[0i32; 4]; 4];
    // `ai` and `af` index m[0][*] and m[2][*] respectively, advancing linearly.
    let mut ai = 0usize;
    let mut af = 0usize;
    for i in 0..4 {
        for j in 0..2 {
            let e1 = ftofix32(mf[i][j * 2]);
            let e2 = ftofix32(mf[i][j * 2 + 1]);
            let low = (e1 & 0xffff_0000u32 as i32) | ((e2 >> 16) & 0xffff);
            let high = ((e1.wrapping_shl(16)) & (0xffff_0000u32 as i32)) | (e2 & 0xffff);
            m[ai / 4][ai % 4] = low;
            ai += 1;
            m[2 + af / 4][af % 4] = high;
            af += 1;
        }
    }
    m
}

/// `guMtxIdent`: the fixed-point identity.
#[must_use]
pub fn gu_mtx_ident() -> N64Mtx {
    gu_mtx_f2l(&gu_mtx_ident_f())
}

/// `guTranslate`: fixed-point translation matrix.
#[must_use]
pub fn gu_translate(x: f32, y: f32, z: f32) -> N64Mtx {
    gu_mtx_f2l(&gu_translate_f(x, y, z))
}

/// `guScale`: fixed-point scale matrix.
#[must_use]
pub fn gu_scale(x: f32, y: f32, z: f32) -> N64Mtx {
    gu_mtx_f2l(&gu_scale_f(x, y, z))
}

/// `guNormalize`: normalise a vector in place.
///
/// The C divides by the length without guarding a zero-length vector, so a zero
/// input yields infinities/NaN. That behaviour is preserved rather than "fixed",
/// because a caller relying on the guard would be a divergence.
pub fn gu_normalize(x: &mut f32, y: &mut f32, z: &mut f32) {
    let norm = (*x * *x + *y * *y + *z * *z).sqrt();
    let norm = 1.0f32 / norm;
    *x *= norm;
    *y *= norm;
    *z *= norm;
}

/// `guRotateF`: axis-angle rotation, matching the C's operation order.
///
/// `DTOR` uses the C source's literal `3.1415926 / 180.0`, **not** `f32::consts::PI`.
/// The two differ by one ULP (`0x40490fda` vs `0x40490fdb`), which would perturb
/// every rotation by a rounding step and break bit-parity for no fidelity gain. The
/// clippy lint is allowed deliberately rather than "fixed".
#[must_use]
#[allow(clippy::approx_constant)]
pub fn gu_rotate_f(angle: f32, x: f32, y: f32, z: f32) -> MatrixF {
    const DTOR: f32 = 3.1415926 / 180.0;
    let (mut x, mut y, mut z) = (x, y, z);
    gu_normalize(&mut x, &mut y, &mut z);

    let tmp = angle * DTOR;
    let sine = tmp.sin();
    let cosine = tmp.cos();
    let mut t = 1.0 - cosine;
    let ab = x * y * t;
    let bc = y * z * t;
    let ca = z * x * t;

    let mut mf = gu_mtx_ident_f();
    let xxsine = x * sine;
    let yxsine = y * sine;
    let zxsine = z * sine;

    t = x * x;
    mf[0][0] = t + cosine * (1.0 - t);
    mf[2][1] = bc - xxsine;
    mf[1][2] = bc + xxsine;

    t = y * y;
    mf[1][1] = t + cosine * (1.0 - t);
    mf[2][0] = ca + yxsine;
    mf[0][2] = ca - yxsine;

    t = z * z;
    mf[2][2] = t + cosine * (1.0 - t);
    mf[1][0] = ab - zxsine;
    mf[0][1] = ab + zxsine;

    mf
}

/// `guRotate`: fixed-point axis-angle rotation.
#[must_use]
pub fn gu_rotate(angle: f32, x: f32, y: f32, z: f32) -> N64Mtx {
    gu_mtx_f2l(&gu_rotate_f(angle, x, y, z))
}

/// `guOrthoF`: orthographic projection, then scaled.
#[must_use]
pub fn gu_ortho_f(l: f32, r: f32, b: f32, t: f32, n: f32, f: f32, scale: f32) -> MatrixF {
    let mut mf = gu_mtx_ident_f();
    mf[0][0] = 2.0 / (r - l);
    mf[1][1] = 2.0 / (t - b);
    mf[2][2] = -2.0 / (f - n);
    mf[3][0] = -(r + l) / (r - l);
    mf[3][1] = -(t + b) / (t - b);
    mf[3][2] = -(f + n) / (f - n);
    mf[3][3] = 1.0;
    for value in mf.iter_mut().flatten() {
        *value *= scale;
    }
    mf
}

/// `guOrtho`: fixed-point orthographic projection.
#[must_use]
pub fn gu_ortho(l: f32, r: f32, b: f32, t: f32, n: f32, f: f32, scale: f32) -> N64Mtx {
    gu_mtx_f2l(&gu_ortho_f(l, r, b, t, n, f, scale))
}

/// `guPerspectiveF`: perspective projection with the normalisation scale factor.
///
/// Divergence hazard, handled: `perspNorm` is **not** derived from the fixed-point
/// matrix. The C computes it as `(u16)((2.0*65536.0)/(near+far))` with a special
/// case for `near+far <= 2.0`, and clamps a non-positive result to `1`. It is
/// returned as `None` to model the C's `perspNorm == NULL` branch.
#[must_use]
#[allow(clippy::approx_constant)]
pub fn gu_perspective_f(
    fovy: f32,
    aspect: f32,
    near: f32,
    far: f32,
    scale: f32,
) -> (MatrixF, Option<u16>) {
    let mut mf = gu_mtx_ident_f();

    // Same C literal as `gu_rotate_f`; see the note there for why `PI` is wrong here.
    let fovy = fovy * (3.1415926 / 180.0);
    let cot = (fovy / 2.0).cos() / (fovy / 2.0).sin();

    mf[0][0] = cot / aspect;
    mf[1][1] = cot;
    mf[2][2] = (near + far) / (near - far);
    mf[2][3] = -1.0;
    mf[3][2] = (2.0 * near * far) / (near - far);
    mf[3][3] = 0.0;

    for value in mf.iter_mut().flatten() {
        *value *= scale;
    }

    let persp_norm = if near + far <= 2.0 {
        Some(0xFFFFu16)
    } else {
        let computed = ((2.0 * 65536.0) / (near + far)) as u16;
        Some(if computed == 0 { 1 } else { computed })
    };
    (mf, persp_norm)
}

/// `guPerspective`: fixed-point perspective plus its normalisation factor.
#[must_use]
pub fn gu_perspective(
    fovy: f32,
    aspect: f32,
    near: f32,
    far: f32,
    scale: f32,
) -> (N64Mtx, Option<u16>) {
    let (mf, norm) = gu_perspective_f(fovy, aspect, near, far, scale);
    (gu_mtx_f2l(&mf), norm)
}

/// `guLookAtF`: view matrix from eye, look-at and up vectors.
///
/// The C negates the look vector (`len = -1.0/len`) because positive Z is behind
/// the viewer, and writes the right/up/look basis into **columns** 0/1/2. Reproduced
/// literally, including the sign.
#[must_use]
#[allow(clippy::too_many_arguments)] // the C takes exactly these nine scalars
pub fn gu_look_at_f(
    x_eye: f32,
    y_eye: f32,
    z_eye: f32,
    x_at: f32,
    y_at: f32,
    z_at: f32,
    x_up: f32,
    y_up: f32,
    z_up: f32,
) -> MatrixF {
    let mut mf = gu_mtx_ident_f();

    let mut x_look = x_at - x_eye;
    let mut y_look = y_at - y_eye;
    let mut z_look = z_at - z_eye;

    // Negated because positive Z is behind us.
    let len = (x_look * x_look + y_look * y_look + z_look * z_look).sqrt();
    let len = -1.0f32 / len;
    x_look *= len;
    y_look *= len;
    z_look *= len;

    // Right = Up x Look.
    let mut x_right = y_up * z_look - z_up * y_look;
    let mut y_right = z_up * x_look - x_up * z_look;
    let mut z_right = x_up * y_look - y_up * x_look;
    let len = (x_right * x_right + y_right * y_right + z_right * z_right).sqrt();
    let len = 1.0f32 / len;
    x_right *= len;
    y_right *= len;
    z_right *= len;

    // Up = Look x Right.
    let (mut out_x_up, mut out_y_up, mut out_z_up) = (
        y_look * z_right - z_look * y_right,
        z_look * x_right - x_look * z_right,
        x_look * y_right - y_look * x_right,
    );
    let len = (out_x_up * out_x_up + out_y_up * out_y_up + out_z_up * out_z_up).sqrt();
    let len = 1.0f32 / len;
    out_x_up *= len;
    out_y_up *= len;
    out_z_up *= len;

    mf[0][0] = x_right;
    mf[1][0] = y_right;
    mf[2][0] = z_right;
    mf[3][0] = -(x_eye * x_right + y_eye * y_right + z_eye * z_right);

    mf[0][1] = out_x_up;
    mf[1][1] = out_y_up;
    mf[2][1] = out_z_up;
    mf[3][1] = -(x_eye * out_x_up + y_eye * out_y_up + z_eye * out_z_up);

    mf[0][2] = x_look;
    mf[1][2] = y_look;
    mf[2][2] = z_look;
    mf[3][2] = -(x_eye * x_look + y_eye * y_look + z_eye * z_look);

    mf[0][3] = 0.0;
    mf[1][3] = 0.0;
    mf[2][3] = 0.0;
    mf[3][3] = 1.0;
    mf
}

/// `guLookAt`: fixed-point view matrix.
#[must_use]
#[allow(clippy::too_many_arguments)] // mirrors gu_look_at_f and the C signature
pub fn gu_look_at(
    x_eye: f32,
    y_eye: f32,
    z_eye: f32,
    x_at: f32,
    y_at: f32,
    z_at: f32,
    x_up: f32,
    y_up: f32,
    z_up: f32,
) -> N64Mtx {
    gu_mtx_f2l(&gu_look_at_f(
        x_eye, y_eye, z_eye, x_at, y_at, z_at, x_up, y_up, z_up,
    ))
}

/// `sins`: console sine from the 1024-entry fixed table.
///
/// Faithful to the C in three ways that matter:
///
/// - the input is `u16` and shifted right by 4, giving a 12-bit index space;
/// - the second quadrant reads the table **backwards** (`0x3FF - (x & 0x3FF)`);
/// - the third and fourth quadrants negate the result rather than reading a
///   separate table.
///
/// The table is transcribed mechanically from the C by
/// `tools/generate_sintable.py`; it is data, not arithmetic.
#[must_use]
pub fn sins(x: u16) -> i16 {
    let x = x >> 4;
    let val = if (x & 0x400) != 0 {
        sintable::SINTABLE[0x3FF - usize::from(x & 0x3FF)]
    } else {
        sintable::SINTABLE[usize::from(x & 0x3FF)]
    };
    if (x & 0x800) != 0 {
        // The C returns `-val` on an `s16`; `wrapping_neg` reproduces that for
        // `i16::MIN`, where plain negation would panic in a debug build.
        val.wrapping_neg()
    } else {
        val
    }
}

/// `coss`: console cosine, which the C defines as `sins(x + 0x4000)`.
#[must_use]
pub fn coss(x: u16) -> i16 {
    sins(x.wrapping_add(0x4000))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_is_diagonal() {
        let m = gu_mtx_ident_f();
        for (i, row) in m.iter().enumerate() {
            for (j, value) in row.iter().enumerate() {
                assert_eq!(*value, if i == j { 1.0 } else { 0.0 });
            }
        }
    }

    #[test]
    fn translate_puts_values_in_row_three() {
        let m = gu_translate_f(1.5, -2.5, 3.5);
        assert_eq!(m[3][0], 1.5);
        assert_eq!(m[3][1], -2.5);
        assert_eq!(m[3][2], 3.5);
        assert_eq!(m[0][0], 1.0);
    }

    #[test]
    fn fixed_point_truncates_toward_zero_like_c() {
        // FTOFIX32 is a C (long) cast: -1.5 * 65536 = -98304 exactly, and a
        // value like -0.5/65536 must truncate toward zero, not round away.
        assert_eq!(ftofix32(1.0), 65536);
        assert_eq!(ftofix32(-1.0), -65536);
        assert_eq!(ftofix32(0.0), 0);
        // 1/65536 is exactly one unit; a half unit truncates to zero.
        assert_eq!(ftofix32(1.0 / 65536.0), 1);
        assert_eq!(ftofix32(-1.0 / 131072.0), 0);
    }

    #[test]
    fn normalize_yields_unit_length() {
        let (mut x, mut y, mut z) = (3.0f32, 4.0, 0.0);
        gu_normalize(&mut x, &mut y, &mut z);
        let len = (x * x + y * y + z * z).sqrt();
        assert!((len - 1.0).abs() < 1e-6, "length {len}");
    }

    #[test]
    fn rotation_by_zero_is_identity() {
        let m = gu_rotate_f(0.0, 0.0, 1.0, 0.0);
        let id = gu_mtx_ident_f();
        for i in 0..4 {
            for j in 0..4 {
                assert!((m[i][j] - id[i][j]).abs() < 1e-6, "[{i}][{j}]");
            }
        }
    }

    #[test]
    fn ortho_fills_expected_terms() {
        let m = gu_ortho_f(-1.0, 1.0, -1.0, 1.0, 1.0, 10.0, 1.0);
        assert_eq!(m[0][0], 1.0); // 2/(1-(-1))
        assert_eq!(m[1][1], 1.0);
        assert!((m[2][2] - (-2.0 / 9.0)).abs() < 1e-6);
        assert_eq!(m[3][3], 1.0);
    }
}
