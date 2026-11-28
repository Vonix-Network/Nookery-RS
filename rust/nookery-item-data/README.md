# nookery-item-data

The complete portable `src/data/item/` data plane: **12** price tables and
**58** item-list declarations from all 18 checked-in sources.

## Price tables

| Source | Symbol | Entries |
|---|---|---|
| `md_price.c` | `md_price_table` | 56 |
| `plant_price.c` | `plant_price_table` | 12 |
| `insect_price.c` | `insect_price_table` | 46 |
| `fish_price.c` | `fish_price_table` | 41 |
| `food_price.c` | `food_price_table` | 9 |
| `binsen_price.c` | `binsen_price_table` | 65 |
| `carpet_price.c` | `carpet_price_table` | 68 |
| `cloth_price.c` | `cloth_price_table` | 256 |
| `diary_price.c` | `diary_price_table` | 17 |
| `ftr_price.c` | `ftr_price_table` | 1267 |
| `tool_price.c` | `tool_price_table` | 93 |
| `wall_price.c` | `wall_price_table` | 68 |

**1,998** elements, each compared one at a time. The generated `u16` slices keep
every value and duplicate in source order; each C `-1` sentinel is represented as
`65535` (`0xFFFF`). No C wrapping or production FFI is used.

## Item lists

The five list sources (`binsen_list.c`, `carpet_list.c`, `cloth_list.c`,
`ftr_list.c`, `wall_list.c`) hold **58** declarations and **1,148** entries. Their
`mActor_name_t` entries mix bare hex ids, `FTR_START(...)` macro calls and the
`EMPTY_NO` sentinel, so they are emitted as source-order **token** slices
(`&[&str]`) that keep each entry's exact spelling.

A macro call is deliberately not expanded. Expansion needs the real name table,
and substituting a number this crate did not derive from it would turn a symbol
identity into a fabricated value.

The one declaration whose every entry is a plain integer
(`u8 cloth_season_cnt[] = { 32, 10, 11, 9, 9 }`) is emitted as `&[u8]` and compared
as *integers*. Emitting it as text would have changed its type, and skipping it
because it is "not a token list" would have left its values unchecked while the
crate still reported green — which is exactly what the negative control caught.

## Not in this crate

`item_name.c` is the only file under `src/data/item/` that is not portable: all 18
of its declarations are `#include "assets/*.inc"` payloads that `configure.py`
generates from the disc image. It is counted as `GENERATED_FROM_DISC`.

## Gates

```text
python3 tools/generate_item_prices.py --check                  # generated files current
python3 tools/test_item_prices_mutation.py                    # fixed-oracle slice can fail
python3 rust/nookery-item-data/tools/test_full_scope_mutation.py   # full scope can fail
cargo fmt    --manifest-path rust/Cargo.toml -p nookery-item-data -- --check
cargo test   --manifest-path rust/Cargo.toml -p nookery-item-data
cargo clippy --manifest-path rust/Cargo.toml -p nookery-item-data --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --manifest-path rust/Cargo.toml -p nookery-item-data --no-deps
```

Two test binaries:

- `tests/parity.rs` pins the original five-table slice against a hand-written
  fixed oracle, so a hand-edited generated value fails even if the manifest
  metadata is edited to match.
- `tests/full_scope.rs` is a **second, independent reader**. It re-parses every C
  file with its own tokenizer and compares all 1,998 price elements and all 1,148
  list entries element by element. It does not share the generator's parser,
  because a parser that agrees with itself proves nothing.

`tools/test_full_scope_mutation.py` plants five mutations — a mid-table price
element, a whole small table, a `FTR_START(...)` macro entry, a hex list entry and
the numeric season counts — and requires the gate to fail for each and pass again
after the byte is restored.

## Regenerate

```text
python3 tools/generate_item_prices.py
```
