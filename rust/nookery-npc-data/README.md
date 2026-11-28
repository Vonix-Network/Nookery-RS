# nookery-npc-data

Source-grounded Rust data plane for the portable `src/data/npc/*.c`
translation units.

## Scope

The crate covers all **248** C files directly under `src/data/npc/`. Every one
of them is free of the `assets/*.inc` payload those files would otherwise need
from the disc image. Together they declare **1,464** top-level symbols, all
transcribed here in source order:

| Declarations | C type | What it is |
|---|---|---|
| 716 | `s16[]` | keyframe distance tables (`cKF_ds_*`) |
| 390 | `u8[]` | keyframe flag / texture-index tables |
| 244 | `aNPC_Animation_c` | villager animation descriptors |
| 31 + 4 + 1 | `int[]` / `s8[]` / `int[]` | sound-check pattern tables |
| 22 | `aNPC_se_data_table_c[]` | per-villager sound-effect routing |
| 21 + 12 | `aNPC_se_data_c[]`, `aNPC_other_se_data_c[]` | sound-effect entries |
| 5 + 1 | `aNPC_feel_effect_c[]` | feel-effect tables |
| 6 | `u32[]` | feel-effect limb sets |
| 1 each | `mNpc_Default_Data_c[]`, `mNpc_NpcHouseData_c[]`, `mNpc_Grow` | villager lists |
| 1 | `aNPC_draw_data_c[]` | the villager draw table |

`src/data/npc/model/` (348 files) is **excluded**, not stubbed: its `.inc`
payloads are generated from the disc image by `configure.py` and are not
checked in. Those files are counted as `GENERATED_FROM_DISC`.

## Representation

Each declaration is a [`Value`] tree:

- `Value::Integer(i128)` — an integer literal, not truncated to a host width the
  N64 target does not share.
- `Value::Float(&str)` — the literal text (`"1.0f"`), so a value that would round
  through `f32` stays visible.
- `Value::Token(&str)` — a C identifier or macro expression recorded exactly as
  written. This is a **symbol identity**, not a host pointer, which is what keeps
  the relocatable pointer fields (`&cKF_bs_r_*`, `npc_1_a11_tex_index`) — and the
  `NULL` sentinels — representable without an unsafe pointer claim.
- `Value::List(&[Value])` — a nested initializer.

This is the data plane, not a runtime port. The C oracle stays the build's source
of truth; the crate makes the tables available to Rust behind a checked parity
gate. No C is compiled into, wrapped by, or linked from this crate.

## Gates

```text
python3 rust/nookery-npc-data/tools/generate.py --check     # generated files current
python3 rust/nookery-npc-data/tools/test_parity_mutation.py # the gate can fail
cargo fmt   --manifest-path rust/nookery-npc-data/Cargo.toml -- --check
cargo test  --manifest-path rust/nookery-npc-data/Cargo.toml
cargo clippy --manifest-path rust/nookery-npc-data/Cargo.toml --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --manifest-path rust/nookery-npc-data/Cargo.toml --no-deps
```

The crate is standalone (it declares its own empty `[workspace]`), so it stays
out of the root workspace and must be gated from its own directory.

`tests/parity.rs` is a **second, independent reader**: it re-parses every C file
with its own tokenizer and compares values element by element against what the
crate emitted. It deliberately does not share the generator's parser, because a
parser that agrees with itself proves nothing. `test_parity_mutation.py` then
plants three mutations (a scalar frame count, one element of a 363-element
keyframe table, and a list identifier) in a disposable copy and requires the gate
to fail for each and recover after the byte is restored.

One trap that control caught during development, recorded so it is not repeated:
a prebuilt test binary has `CARGO_MANIFEST_DIR` baked in by `env!()`, so copying
a `target/` directory into the mutation fixture makes the gate read the *real*
repository and pass no matter what the copy contains. The fixture must be built
fresh with an isolated `CARGO_TARGET_DIR`.

## Regenerate

```text
python3 rust/nookery-npc-data/tools/generate.py
```

The generator aborts rather than skipping. An unrecognised form raises, and the
portable/disc-derived source counts are asserted (248 / 348), so a silently
narrowed family cannot produce a green crate with missing data.
