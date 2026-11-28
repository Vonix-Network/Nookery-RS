# Wave 17 — portable data plane complete

Status: **CANDIDATE_ONLY**. No acceptance, deployment, publication, release or
service change is implied by this record.

## Lineage

| Item | Value |
|---|---|
| Canonical repo | `Vonix-Network/Nookery-RS` (fork of `flyngmt/Nookery`, ACGC PC port decomp) |
| Base | `f68ca4cb` (`master`) |
| Integration base | `252175ec` (`pure-rust/wave15-field-data`) |
| This wave | `pure-rust/wave17-data` |
| Commits | `279aaad9`, `a89c2b47`, `8db362b2`, `80321b90` |

## What this wave decided

The brief listed four data crates. Measurement showed the right shape was
different, and the measurement is recorded here rather than the plan:

- `nookery-field-data` was **already landed** at `252175ec`; the generator's
  trailing-blank-line fix (`rstrip("\n") + "\n"`) is in it and a regeneration
  produces zero diff. Nothing was left to do in step 1.
- `nookery-scene-data` was named for scene data but contained **no** scene files —
  only the furniture third. The 51-file scene port existed on the unmerged
  `pure-rust/wave16-scene-data` and was integrated here rather than duplicated.
- The "remaining data crates" were not three uniform families. After field, model,
  npc, item, scene and furniture were accounted for, the portable data remainder
  was **28 units across eight owning directories**, which became one crate
  (`nookery-data-tables`) with four distinct declaration shapes.
- `HARDWARE-BOUNDARY-POLICY.md`, named in the brief for step 5, did not exist in
  the tree or anywhere in git history. It records an owner decision from
  2026-11-24 that had never been written down; it is now committed at
  `docs/HARDWARE-BOUNDARY-POLICY.md` and steps 4-6 are unblocked. It is a policy
  document, not a source file to port, and it sits alongside (not above)
  `docs/PORT_CLEANUP_LEDGER.md`, which still governs deletion.

## Crates landed

| Commit | Crate | Scope |
|---|---|---|
| `279aaad9` | `nookery-npc-data` | 248 sources, 1,464 symbols |
| `a89c2b47` | `nookery-item-data` | 12 price tables (1,998 elements) + 58 lists (1,148 entries) |
| `8db362b2` | `nookery-scene-data` | + 51 scene files: 204 tables, 380 scene words, 99 actor rows, 582 scalars |
| `80321b90` | `nookery-data-tables` | 28 units: 88 declarations, 351 fragment rows |

## True source disposition (measured, not estimated)

All `.c` under `src/`: **4,670**

| Class | Count |
|---|---|
| Disc-derived payload (`#include "assets/*.inc"`) | 2,540 |
| Portable | 2,130 |
| — represented in Rust data crates | **1,400** |
| — still C, contains behaviour | 730 |
| — still C, data-only | **0** |

Plus 54 `.cpp`/`.cc` host files, unchanged by this wave.

**Every portable data-only translation unit under `src/` now has a Rust
representation.** What remains is behaviour: 730 portable C units and the host
C++ layer.

## Defects found by gates, not inspection

Ten, each of which would have shipped a green artifact with missing or wrong data:

| # | Defect | How it surfaced |
|---|---|---|
| 1 | Scalar declarations (no `[...]`) silently dropped — 244 `aNPC_Animation_c` lost | independent-reader coverage comparison |
| 2 | Lazy type capture split `static u8` into type `static`/name `u8`, dropping 31 sound-check tables | same |
| 3 | `u8 cloth_season_cnt[]` emitted as `&[&str]`, changing its type | clippy + parity |
| 4 | Numeric-list path `continue`d after a count check; mutating `9`→`10` passed | **mutation control** |
| 5 | Generator output not rustfmt-clean, so `--check` and `cargo fmt` contradicted each other | fmt gate |
| 6 | Mutation fixture copied `target/`, so `env!(CARGO_MANIFEST_DIR)` made the gate read the real repo and pass | the control failing to fail |
| 7 | Scene crate contained zero scene files despite its name | manifest path audit |
| 8 | Two generators competed for `src/generated.rs` and `SOURCE_MANIFEST.toml` | regeneration check |
| 9 | `#include "../src/..."` resolved file-relative points at `src/<dir>/src/...`, so payloads expanded to nothing and the crate compiled with no data | payload-presence check |
| 10 | With payloads actually expanded, 6 units measured as "data-only" contain real functions | re-measurement |

Defect 9 is the one worth carrying forward as a rule: **a payload include that
resolves to nothing produces a crate that compiles and whose tests all pass while
containing no data.** The generator now aborts on an unresolvable payload instead
of skipping it.

## Gates on these exact bytes

Workspace (`rust/`, isolated `CARGO_TARGET_DIR`):

| Gate | Result |
|---|---|
| `cargo fmt --all -- --check` | 0 |
| `cargo test --workspace --all-targets` | 0 — **74 test binaries, 684 tests** |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 |
| `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` | 0 |

Standalone crates (own `[workspace]`, gated from their own directories):

| Crate | fmt | test | clippy | doc |
|---|---|---|---|---|
| `nookery-field-data` | 0 | 0 | 0 | 0 |
| `nookery-model-data` | 0 | 0 | 0 | 0 |
| `nookery-scene-data` | 0 | 0 | 0 | 0 |
| `nookery-npc-data` | 0 | 0 | 0 | 0 |
| `nookery-data-tables` | 0 | 0 | 0 | 0 |

20 tests across the standalone crates.

Every crate's parity gate has a mutation control that proves it can fail:

| Control | Mutations caught |
|---|---|
| `nookery-npc-data/tools/test_parity_mutation.py` | 3 |
| `nookery-item-data/tools/test_full_scope_mutation.py` | 5 |
| `nookery-item-data/tools/test_item_prices_mutation.py` | 1 |
| `nookery-scene-data/tools/test_scene_parity_mutation.py` | 1 |
| `nookery-data-tables/tools/test_parity_mutation.py` | 5 |

## What these gates do not prove

- **No game display evidence.** The host needs a video device; this environment
  reaches `No available video device` before any frame is presented.
- **No disc image in this tree.** Booting past window creation needs one supplied
  from outside the repository.
- **No runtime activation.** These are data planes. They make tables available to
  Rust behind checked parity gates; the C oracle is still the build's source of
  truth and `${GAME_C_SOURCES}` is still compiled.
- **The production gate is unchanged and still fails** on `${GAME_C_SOURCES}` in
  `CMakeLists.txt`. That failure is the honest ledger row.
- **`tools/pure-rust-production-gate.py` is not in the tree.** The wave-15 record
  reports its verdict; the script itself was never committed. Any re-run needs it
  rewritten from its documented contract, not quoted from memory.

## Effects

None. Nothing was deployed, published, released, restarted, messaged or migrated.
`master` was not advanced; the work is four commits on `pure-rust/wave17-data`,
pushed and read back at `80321b90`.

---

## Wave 18 (same branch): first PORTED slice under the boundary policy

`docs/HARDWARE-BOUNDARY-POLICY.md` landed, which unblocked steps 4-6. The policy was
then applied to the tree, and its first application exposed an error in the policy's
own wording that had to be fixed before any code was written: classifying everything
under a shim directory as `WRAPPED` swept `libultra/gu` in, but those 11 units are
geometry math. Guardrail 2 says math is logic, so they are `PORTED`.

Corrected split of the 730 portable units still in C:

| Territory | Units | Route |
|---|---|---|
| Hardware edge | 155 | `WRAPPED` |
| Game/host logic | 564 | `PORTED` |
| `libultra/gu` math | 11 | `PORTED` |

### Delivered

`rust/nookery-gu-math` — 10 of the 11 `gu` units: identity, translate, scale,
normalize, `guMtxF2L`, rotate, ortho, perspective, look-at, `sins`, `coss`.
`lookathil.c` remains and is stated as remaining in the crate README and the commit.

### Evidence

The parity gate compiles the shipped C bodies **verbatim** into an oracle and compares
against them: bit-exact for identity/translate/scale/ortho/fixed-point/normalize,
within `1e-6` for the transcendental functions. `sins`/`coss` are compared over **all
65536 inputs**. Five mutations (fixed-point offset, weakened identity, translate to the
wrong row, look-at negation removed, perspective branch inverted) each fail the gate
and recover.

Two divergences were avoided deliberately rather than by luck:

- `3.1415926` is one ULP from `f32::consts::PI` (`0x40490fda` vs `0x40490fdb`).
  Substituting `PI` compiles and perturbs every rotation.
- `FTOFIX32` truncates toward zero; `round` differs by one unit on negatives
  (`-1.5` → `131069`, not `131072`).

### Workspace gate after wave 18

| Gate | Result |
|---|---|
| `cargo fmt --all -- --check` | 0 |
| `cargo test --workspace --all-targets` | 0 — **76 binaries, 700 tests** |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 |
| `cargo doc --workspace --no-deps -D warnings` | 0 |

The production gate is still expected to FAIL: 155 units remain `WRAPPED` territory
and 564 remain `PORTED` territory, and wrapped C stays compiled by definition.
