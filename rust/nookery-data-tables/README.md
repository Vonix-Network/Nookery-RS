# nookery-data-tables

Source-grounded Rust tables for the last **28** portable `src/**/*.c` units that
hold data but no behaviour — 23 translation units and 5 fragment files.

These are what remained after the field, model, npc, item, scene and furniture
families were ported. They span several owning directories rather than one family:

| Area | Units | What it is |
|---|---|---|
| `src/data/titledemo` | 5 | demo `head`/`key_data` tables |
| `src/data/combi`, `src/data/player` | 2 | town combination table, player joint data |
| `src/actor`, `src/actor/npc`, `src/bg_item` | 1 + 5 + 0 | weather profile aggregate, NPC anime fragments |
| `src/game` | 3 | texture buffers, display-list and scene-status tables |
| `src/static/jaudio_NES` | 7 | audio constants, code books, mix-rate data |
| `src/static/MSL_C…`, `src/static/libu64` | 3 | libc/libultra data |
| `src/system` | 2 | stack and dynamic-layout buffers |

## Four data shapes, all preserved

The units do not share one declaration form, and flattening them would have lost
data. Each shape is represented explicitly:

1. **Initializer lists** — arrays and struct rows, 53 declarations, transcribed in
   source order as [`Value`] trees.
2. **Scalar constants** — `f32 JAC_DAC_RATE = 32028.5f;` — kept as a one-element
   list so a scalar and a single-row aggregate read the same way.
3. **Uninitialised storage** — `u8 black_win_tex[0x11000];` — recorded with
   `values: None`. C zero-fills these, so inventing values would be wrong. 35
   symbols across 5 units.
4. **Fragments** — the five `src/actor/npc/*_anime.c` files carry bare
   `{ ... },` rows and no declaration head at all; CMake excludes them because
   they are `#include`d inside another file's initializer. They are recorded in
   `FRAGMENT_FILES` as **351 rows** rather than assigned an invented symbol name
   the C never declares.

## Payload includes are checked in, not disc-generated

Six units are thin `.c` wrappers over `.c_inc` payloads. Those are part of the
tree, so the generator expands them — and records a `source_sha256` over every
payload file, so changing an include changes the hash.

**Include paths must be resolved against the include root, not the file.** These
units write `#include "../src/.../name.c_inc"`. Resolving relative to the including
file points at `src/<dir>/src/...` and silently finds nothing; the crate then
compiles with no data and every test still passes. The generator tries file-relative
and repo-root-relative candidates and **aborts** when a payload cannot be found.

That fix also corrected the scope measurement: four units that had looked
data-only (`ac_fallS`, `ac_fallSESW`, `ac_npc`, `ac_npc2`, `bg_police_item`,
`game64`) contain real functions once their payloads expand. They are excluded here
and belong to a code wave, not a data crate.

## Gates

```text
python3 rust/nookery-data-tables/tools/generate.py --check            # generated files current
python3 rust/nookery-data-tables/tools/test_parity_mutation.py        # gate can fail
cargo fmt    --manifest-path rust/nookery-data-tables/Cargo.toml -- --check
cargo test   --manifest-path rust/nookery-data-tables/Cargo.toml
cargo clippy --manifest-path rust/nookery-data-tables/Cargo.toml --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --manifest-path rust/nookery-data-tables/Cargo.toml --no-deps
```

`tests/parity.rs` is a second, independent reader: it expands payload includes
itself with its own tokenizer and compares every class element by element —
53 list/aggregate declarations, the scalar constants, the storage name set, and
all 351 fragment rows.

`tools/test_parity_mutation.py` plants one mutation per class (a list element, a
float scalar, an integer scalar, a fragment boolean, and an aggregate member) and
requires the gate to fail for each and pass again after the byte is restored.

The crate is standalone (its own empty `[workspace]`), so gate it from its own
directory.
