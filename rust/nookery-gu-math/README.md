# nookery-gu-math

Pure-Rust port of the `src/static/libultra/gu` geometry-math family — **11 units**,
`PORTED` rather than `WRAPPED`.

## Why PORTED and not WRAPPED

These files live under a hardware directory, but `docs/HARDWARE-BOUNDARY-POLICY.md`
guardrail 2 is explicit: **math is logic, not a hardware edge**. They contain no N64
ABI, no Dolphin service call and no device state — only arithmetic. Classifying them
as `WRAPPED` because of their directory would be exactly the boundary-widening the
policy exists to prevent.

## Coverage

| C unit | Rust |
|---|---|
| `mtxutil.c` | `gu_mtx_ident_f`, `gu_mtx_f2l`, `gu_mtx_ident` |
| `translate.c` / `gu.h` inline | `gu_translate_f`, `gu_translate` |
| `scale.c` / `gu.h` inline | `gu_scale_f`, `gu_scale` |
| `normalize.c` | `gu_normalize` |
| `rotate.c` | `gu_rotate_f`, `gu_rotate` |
| `ortho.c` | `gu_ortho_f`, `gu_ortho` |
| `perspective.c` | `gu_perspective_f`, `gu_perspective` |
| `lookat.c` | `gu_look_at_f`, `gu_look_at` |
| `sins.c` | `sins` — 1024-entry table transcribed by `tools/generate_sintable.py` |
| `coss.c` | `coss` — C defines it as `sins(x + 0x4000)`, reproduced exactly |
| `lookathil.c` | see *Not ported* below |

## Two divergences that had to be avoided deliberately

### 1. The `3.1415926` literal is not `f32::consts::PI`

Both `guRotateF` and `guPerspectiveF` use the C source's literal `3.1415926 / 180.0`.
That literal is **one ULP different** from `f32::consts::PI`:

```text
3.1415926 as f32 → 0x40490fda
f32::consts::PI  → 0x40490fdb
```

Substituting `PI` compiles, reads better and perturbs every rotation and perspective
by a rounding step. The C literal is kept and `clippy::approx_constant` is allowed
at those two functions, with the reason in a comment.

### 2. `guMtxF2L` truncates; it does not round

`FTOFIX32(x)` is a C `(long)` cast, which **truncates toward zero**. `f32::round`
differs by one unit on negative values, and on any value whose scaled magnitude falls
between integers. The oracle's `fixedge` case pins this: `-1.5` must become `131069`,
not `131072`.

`perspNorm` is likewise **not** derived from the matrix — it comes from
`(2.0*65536.0)/(near+far)`, with `0xFFFF` for `near+far <= 2.0` and a `1` floor.

## Parity gate

`tests/differential.rs` compiles `parity/oracle.c` — which contains the shipped C
bodies **verbatim**, including the `ai`/`af` cursor arithmetic — and compares against
it. A port checked only against hand-written expectations is checked against itself.

Tolerance is per-test, not global:

- **Bit-exact**: identity, translate, scale, ortho, `guMtxF2L` (including the
  truncation edges), `gu_normalize`.
- **Within `1e-6`**: rotate, perspective, look-at — these call `sin`/`cos`/`sqrtf`,
  where last-bit agreement between the MSL and host libm is an implementation
  detail, not a contract.

The oracle **skips loudly** when no C compiler is present, so a bare `cargo test`
stays green without implying the comparison ran. A compile *failure* of the oracle is
a gate failure, not a skip.

`parity/test_mutation.py` plants five mutations — fixed-point offset, weakened
identity, translate to the wrong row, look-at negation removed, perspective branch
inverted — and requires the differential to reject each and recover after restoring.

## Gates

```text
python3 rust/nookery-gu-math/parity/test_mutation.py   # the gate can fail
cargo test   --manifest-path rust/nookery-gu-math/Cargo.toml
cargo fmt    --manifest-path rust/nookery-gu-math/Cargo.toml -- --check
cargo clippy --manifest-path rust/nookery-gu-math/Cargo.toml --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --manifest-path rust/nookery-gu-math/Cargo.toml --no-deps
```

## `sins` / `coss`

`sins` reads a 1024-entry `s16` table with three quadrant behaviours that must all be
kept: a right-shift by 4 to form the index, a **backwards** read
(`0x3FF - (x & 0x3FF)`) in the second quadrant, and negation in the third and fourth
rather than a separate table. `coss` is `sins(x + 0x4000)` by definition.

The table is generated from the C by `tools/generate_sintable.py`, which records the
source SHA-256 and formats through rustfmt so `--check` and `cargo fmt --check` agree.

The differential compares **all 65536 inputs** for both functions: the oracle emits
the total sum across the domain (a single divergent entry changes it) plus spot values
pinning each quadrant. Both sums are exactly `0`, which is a real symmetry property of
the console table, not a coincidence being relied on.

## Not ported

`lookathil.c` — the `LookAt`/`Hilite` lighting variant. It depends on the `LookAt` and
`Hilite` struct layouts from `PR/gbi.h` and is a larger unit than the rest of the
family. It is recorded here as remaining rather than silently omitted, and this crate
does not claim it.

So: **10 of the 11 `gu` units are ported**, and `lookathil.c` is the one still open.
