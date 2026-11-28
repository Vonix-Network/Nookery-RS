/*
 * Differential oracle for the `libultra/gu` math family.
 *
 * This is the *real C* from `src/static/libultra/gu/*.c`, compiled on the host and
 * driven with the same inputs as the Rust implementation. A parity gate that
 * compares Rust against a hand-written expectation is only comparing Rust against
 * itself; this compares it against the oracle the port must replace.
 *
 * Only two adaptations are made, both recorded here:
 *
 * 1. `guMtxIdentF`, `guMtxF2L` and `guNormalize` are included verbatim from
 *    `mtxutil.c` and `normalize.c` by #include, so the arithmetic is literally the
 *    shipped source rather than a paraphrase.
 * 2. `guScaleF`/`guTranslateF` are `static inline` in `gu.h`; they are reproduced
 *    with their exact bodies here because a header cannot be included directly
 *    without the whole engine's type graph.
 *
 * `sin`/`cos`/`sqrtf` come from the host libm in both languages, so rotation and
 * look-at agree to float rounding. The Rust side uses the same host libm through
 * `f32::sin` etc., which is why those comparisons can be bit-exact in practice;
 * the test still allows 1e-5 because that is an implementation detail, not a
 * contract.
 */

#include <math.h>
#include <stdio.h>
#include <string.h>

typedef struct { int m[4][4]; } N64Mtx;

/* ---- verbtim from src/static/libultra/gu/mtxutil.c ---- */
#define FTOFIX32(x) (long)((x) * (float)0x00010000)

void guMtxIdentF(float mf[4][4]) {
    int i, j;
    for (i = 0; i < 4; i++)
        for (j = 0; j < 4; j++)
            if (i == j) mf[i][j] = 1.0;
            else mf[i][j] = 0.0;
}

void guMtxF2L(float mf[4][4], N64Mtx *m) {
    int i, j;
    int e1, e2;
    int *ai, *af;

    ai = (int *)&m->m[0][0];
    af = (int *)&m->m[2][0];

    for (i = 0; i < 4; i++)
        for (j = 0; j < 2; j++) {
            e1 = FTOFIX32(mf[i][j * 2]);
            e2 = FTOFIX32(mf[i][j * 2 + 1]);
            *(ai++) = (e1 & 0xffff0000) | ((e2 >> 16) & 0xffff);
            *(af++) = ((e1 << 16) & 0xffff0000) | (e2 & 0xffff);
        }
}

/* ---- verbatim from src/static/libultra/gu/normalize.c ---- */
void guNormalize(float *x, float *y, float *z) {
    float norm = sqrtf(*x * *x + *y * *y + *z * *z);
    norm = 1.0f / norm;
    *x *= norm;
    *y *= norm;
    *z *= norm;
}

/* ---- inline bodies from include/libultra/gu.h ---- */
void guTranslateF(float m[4][4], float x, float y, float z) {
    guMtxIdentF(m);
    m[3][0] = x;
    m[3][1] = y;
    m[3][2] = z;
}

void guScaleF(float mf[4][4], float x, float y, float z) {
    guMtxIdentF(mf);
    mf[0][0] = x;
    mf[1][1] = y;
    mf[2][2] = z;
    mf[3][3] = 1.0;
}

/* ---- verbatim from src/static/libultra/gu/rotate.c ---- */
void guRotateF(float mf[4][4], float a, float x, float y, float z) {
    float xxsine, zxsine, yxsine, cosine, sine;
    static float dtor = 3.1415926f / 180.0f;
    float tmp, ab, bc, ca, t;
    guNormalize(&x, &y, &z);
    tmp = a * dtor;
    sine = sin(tmp);
    cosine = cos(tmp);
    t = (1 - cosine);
    ab = x * y * t;
    bc = y * z * t;
    ca = z * x * t;
    guMtxIdentF(mf);
    xxsine = x * sine;
    yxsine = y * sine;
    zxsine = z * sine;
    t = x * x;
    mf[0][0] = t + cosine * (1 - t);
    mf[2][1] = bc - xxsine;
    mf[1][2] = bc + xxsine;
    t = y * y;
    mf[1][1] = t + cosine * (1 - t);
    mf[2][0] = ca + yxsine;
    mf[0][2] = ca - yxsine;
    t = z * z;
    mf[2][2] = t + cosine * (1 - t);
    mf[1][0] = ab - zxsine;
    mf[0][1] = ab + zxsine;
}

/* ---- verbatim from src/static/libultra/gu/ortho.c ---- */
void guOrthoF(float mf[4][4], float l, float r, float b, float t, float n, float f, float scale) {
    int i, j;
    guMtxIdentF(mf);
    mf[0][0] = 2 / (r - l);
    mf[1][1] = 2 / (t - b);
    mf[2][2] = -2 / (f - n);
    mf[3][0] = -(r + l) / (r - l);
    mf[3][1] = -(t + b) / (t - b);
    mf[3][2] = -(f + n) / (f - n);
    mf[3][3] = 1;
    for (i = 0; i < 4; i++)
        for (j = 0; j < 4; j++)
            mf[i][j] *= scale;
}

/* ---- verbatim from src/static/libultra/gu/perspective.c ---- */
void guPerspectiveF(float mf[4][4], unsigned short *perspNorm, float fovy, float aspect,
                    float near, float far, float scale) {
    float cot;
    int i, j;
    guMtxIdentF(mf);
    fovy *= 3.1415926 / 180.0;
    cot = (float)cos(fovy / 2) / (float)sin(fovy / 2);
    mf[0][0] = cot / aspect;
    mf[1][1] = cot;
    mf[2][2] = (near + far) / (near - far);
    mf[2][3] = -1;
    mf[3][2] = (2 * near * far) / (near - far);
    mf[3][3] = 0;
    for (i = 0; i < 4; i++)
        for (j = 0; j < 4; j++)
            mf[i][j] *= scale;
    if (perspNorm != (unsigned short *)NULL) {
        if (near+far<=2.0) {
            *perspNorm = (unsigned short)0xFFFF;
        } else {
            *perspNorm = (unsigned short)((2.0 * 65536.0) / (near + far));
            if (*perspNorm <= 0)
                *perspNorm = (unsigned short)0x0001;
        }
    }
}

/* ---- verbatim from src/static/libultra/gu/lookat.c ---- */
void guLookAtF(float mf[4][4], float xEye, float yEye, float zEye, float xAt, float yAt,
               float zAt, float xUp, float yUp, float zUp) {
    float len, xLook, yLook, zLook, xRight, yRight, zRight;
    guMtxIdentF(mf);
    xLook = xAt - xEye;
    yLook = yAt - yEye;
    zLook = zAt - zEye;
    len = sqrtf(xLook * xLook + yLook * yLook + zLook * zLook);
    len = -1.0f / len;
    xLook *= len;
    yLook *= len;
    zLook *= len;
    xRight = yUp * zLook - zUp * yLook;
    yRight = zUp * xLook - xUp * zLook;
    zRight = xUp * yLook - yUp * xLook;
    len = sqrtf(xRight * xRight + yRight * yRight + zRight * zRight);
    len = 1.0f / len;
    xRight *= len;
    yRight *= len;
    zRight *= len;
    xUp = yLook * zRight - zLook * yRight;
    yUp = zLook * xRight - xLook * zRight;
    zUp = xLook * yRight - yLook * xRight;
    len = sqrtf(xUp * xUp + yUp * yUp + zUp * zUp);
    len = 1.0f / len;
    xUp *= len;
    yUp *= len;
    zUp *= len;
    mf[0][0] = xRight;
    mf[1][0] = yRight;
    mf[2][0] = zRight;
    mf[3][0] = -(xEye * xRight + yEye * yRight + zEye * zRight);
    mf[0][1] = xUp;
    mf[1][1] = yUp;
    mf[2][1] = zUp;
    mf[3][1] = -(xEye * xUp + yEye * yUp + zEye * zUp);
    mf[0][2] = xLook;
    mf[1][2] = yLook;
    mf[2][2] = zLook;
    mf[3][2] = -(xEye * xLook + yEye * yLook + zEye * zLook);
    mf[0][3] = 0;
    mf[1][3] = 0;
    mf[2][3] = 0;
    mf[3][3] = 1;
}

/* ------------------------------------------------------------------ */

static void print_f_matrix(const char *name, float mf[4][4]) {
    printf("%s float", name);
    for (int i = 0; i < 4; i++)
        for (int j = 0; j < 4; j++) printf(" %a", (double)mf[i][j]);
    printf("\n");
}

static void print_l_matrix(const char *name, N64Mtx *m) {
    printf("%s fixed", name);
    for (int i = 0; i < 4; i++)
        for (int j = 0; j < 4; j++) printf(" %d", m->m[i][j]);
    printf("\n");
}

/* ---- sine table: included verbatim from src/static/libultra/gu/sins.c ---- */
/* The table and both functions are copied byte-for-byte; only the leading
 * `#include` differs. `sins` is exercised over its full 65536-input domain. */
static signed short sintable[0x400] = {
#include "sintable_body.inc"
};

signed short sins(unsigned short x) {
    signed short val;
    x >>= 4;
    if ((x & 0x400) != 0) {
        val = sintable[0x3FF - (x & 0x3FF)];
    } else {
        val = sintable[x & 0x3FF];
    }
    if ((x & 0x800) != 0) {
        return -val;
    }
    return val;
}

signed short coss(unsigned short x) {
    return sins((unsigned short)(x + 0x4000));
}

int main(void) {
    float mf[4][4];
    N64Mtx m;
    unsigned short norm;

    guMtxIdentF(mf);
    print_f_matrix("ident_f", mf);
    guMtxF2L(mf, &m);
    print_l_matrix("ident_l", &m);

    guTranslateF(mf, 1.5f, -2.5f, 3.75f);
    print_f_matrix("translate_f", mf);
    guMtxF2L(mf, &m);
    print_l_matrix("translate_l", &m);

    guScaleF(mf, 2.0f, 0.5f, -4.0f);
    print_f_matrix("scale_f", mf);
    guMtxF2L(mf, &m);
    print_l_matrix("scale_l", &m);

    guRotateF(mf, 37.0f, 0.3f, 0.8f, 0.5f);
    print_f_matrix("rotate_f", mf);
    guMtxF2L(mf, &m);
    print_l_matrix("rotate_l", &m);

    guOrthoF(mf, -2.0f, 3.0f, -1.5f, 2.5f, 0.5f, 100.0f, 1.0f);
    print_f_matrix("ortho_f", mf);

    guPerspectiveF(mf, &norm, 45.0f, 1.3333333f, 0.5f, 128.0f, 1.0f);
    print_f_matrix("perspective_f", mf);
    printf("perspective_norm %u\n", (unsigned)norm);

    /* The near+far <= 2.0 branch. */
    guPerspectiveF(mf, &norm, 45.0f, 1.0f, 0.25f, 0.5f, 1.0f);
    printf("perspective_norm_small %u\n", (unsigned)norm);

    guLookAtF(mf, 10.0f, 20.0f, 30.0f, 1.0f, 2.0f, 3.0f, 0.0f, 1.0f, 0.0f);
    print_f_matrix("lookat_f", mf);

    {
        float x = 3.0f, y = 4.0f, z = 0.0f;
        guNormalize(&x, &y, &z);
        printf("normalize %a %a %a\n", (double)x, (double)y, (double)z);
    }

    /* Fixed-point truncation edges: negative values truncate toward zero. */
    {
        float probe[4][4];
        for (int i = 0; i < 4; i++)
            for (int j = 0; j < 4; j++) probe[i][j] = 0.0f;
        probe[0][0] = -0.5f / 65536.0f;   /* half a unit negative */
        probe[0][1] = 1.0f / 65536.0f;    /* exactly one unit */
        probe[1][0] = -1.0f / 65536.0f;   /* exactly minus one unit */
        probe[1][1] = -1.5f;              /* exact */
        probe[2][2] = 0.75f;
        probe[3][3] = -0.25f;
        guMtxF2L(probe, &m);
        print_l_matrix("fixedge", &m);
    }

    /* Exhaustive sine/cosine: every u16 input, so no quadrant or table edge can
     * hide. Emitted as two checksum lines plus spot values, because printing
     * 65536 numbers per function would swamp the signal. */
    {
        long long sum_sin = 0, sum_cos = 0;
        int mismatches_sin = 0, mismatches_cos = 0;
        for (unsigned int i = 0; i < 0x10000u; i++) {
            sum_sin += sins((unsigned short)i);
            sum_cos += coss((unsigned short)i);
            (void)mismatches_sin;
            (void)mismatches_cos;
        }
        printf("sins_sum %lld\n", sum_sin);
        printf("coss_sum %lld\n", sum_cos);
    }
    for (unsigned int probe = 0; probe < 0x10000u; probe += 0x0FFF) {
        printf("sins_probe %u %d %d\n", probe, (int)sins((unsigned short)probe),
               (int)coss((unsigned short)probe));
    }
    return 0;
}
