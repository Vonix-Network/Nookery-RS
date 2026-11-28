# Hardware-boundary policy

**Owner decision, 2026-11-24 (Pargon).** Recorded here on 2026-11-28 at the owner's
direction; this document records a decision that was already made, it does not make
a new one. If any wording below conflicts with the owner's, the owner's wins.

## The decision

**Thin Rust wrappers over N64 hardware-boundary C count as ported, for now.**

For a source unit whose observable behaviour is defined by the N64 target ABI,
Dolphin hardware/services, debugger transport, or shared audio/render device state:

- the original C stays **untouched**;
- a Rust wrapper is written over it, so the rest of the tree calls Rust;
- everything around the hardware edge is ported to Rust properly.

The owner knows the emulator/N64 edge remains C underneath and accepts it as the
only practical route at present.

## Guardrails

The loophole is wide, so the boundary is stated explicitly. Every item below is a
requirement, not guidance.

### 1. A wrapper must call the real C

A Rust function that returns a plausible constant where the C did hardware work is
**a fake, not a wrapper**. The distinction is testable, and must be tested:

> A wrapper can be differentially tested against calling the C directly, because
> the symbol still exists with the same contract. A stub cannot.

A "wrapper" with no differential test against the retained C symbol is treated as
an unported stub and does not count.

### 2. It covers the hardware edge only

Logic, data tables, math and state machines still have to be **genuinely
reimplemented**. The boundary is the N64 ABI / Dolphin services / debugger
transport / shared device state — not "this file was inconvenient".

A unit that contains both a hardware edge and ordinary game logic is split: the
edge is wrapped, the logic is ported. Wrapping the whole file to avoid the logic is
a policy violation, not an application of it.

### 3. It does not make the production gate pass

`tools/pure-rust-production-gate.py` **must still fail** while
`${GAME_C_SOURCES}` is compiled. This policy is not a route to a green production
gate, and must never be used as one. The gate records the ledger row; the boundary
decision does not close it.

### 4. Every unit is classified three ways

Without this split a wave cannot tell a wrapper from a stub by reading its own
reports, and "ported" degrades into "has a Rust file with that name". Every unit a
lane touches must be reported as exactly one of:

| Class | Meaning | Evidence required |
|---|---|---|
| `PORTED` | Genuinely reimplemented in Rust. | Parity/differential gate against the C oracle. |
| `WRAPPED` | Rust wrapper over retained C. | Names the C symbol; differential test proving the wrapper calls it. |
| `GENERATED_FROM_DISC` | Payload produced from the disc image by `configure.py`, not checked in. | Recorded as such in the crate manifest. |

## Where the boundary actually falls

Expected `WRAPPED` territory, stated up front so a wave cannot quietly expand it:

- `src/static` — the clearest case. Measured at wave 17: **176 of 178** portable
  files sit in hardware/shim families (MSL_C 38, libultra 33, TRK_MINNOW_DOLPHIN 22,
  jaudio_NES 61, libc64 7, libforest 5, libu64 4, Runtime.PPCEABI.H 5, GBA2 1).
  Only **2** top-level files are game code and belong to `PORTED` territory.
- `src/static/jaudio_NES` — DSP interfaces (61 files).
- The `libultra` hardware interfaces (33 files).
- OS threading and alarm primitives.

Everything else — `src/actor`, `src/game`, `src/effect`, `src/data/*` logic,
`src/system` non-device state machines, and the host `pc/` layer — is `PORTED`
territory. Data tables under `src/data/*` are `PORTED` as data when they carry no
behaviour, and are already complete as of wave 17.

The measured 176 is deliberately recorded instead of an earlier estimate of ~165:
the boundary is the larger set, and stating a smaller number would understate how
much C remains underneath.

## Relationship to the cleanup ledger

This policy changes **what counts as ported for accounting purposes**. It does
**not** change `docs/PORT_CLEANUP_LEDGER.md`, which governs actual **deletion** of C.

The two are deliberately separate:

- A `WRAPPED` unit is counted as ported, but its C **stays in the tree** — that is
  the whole point of wrapping. It is never eligible for deletion while it is the
  wrapped edge.
- A `PORTED` unit becomes deletion-eligible only when all six conditions in
  `PORT_CLEANUP_LEDGER.md` pass for that exact unit and every production caller.
- Deleting the retained C under a wrapper would destroy the wrapper's own
  behaviour. That is never correct.

## Honest scope

Applying this policy does not make `src/` pure Rust in the strict sense, and no
record in this repository should claim that it does. The accurate statement after
this policy is applied is:

> Every unit under `src/` is either genuinely reimplemented in Rust (`PORTED`), a
> verified wrapper over retained N64 hardware C (`WRAPPED`), or disc-generated
> payload. The N64 hardware boundary itself remains C by owner decision.

The production gate continues to fail while that boundary exists, and that failure
remains the honest ledger row.

## What the policy implies for the remaining work

Measured at wave 17, of the **730** portable units still in C:

| Territory | Units | Route |
|---|---|---|
| Hardware edge | **155** | `WRAPPED` — a verified wrapper over each, differential-tested |
| Game and host logic | **564** | `PORTED` — genuinely reimplemented, then the deletion ledger applies |
| `libultra/gu` geometry math | **11** | `PORTED` — math is logic, not a hardware edge |

The `WRAPPED` set: jaudio_NES 54, MSL_C 36, TRK_MINNOW_DOLPHIN 22, libultra 22,
libc64 7, Runtime.PPCEABI.H 5, libforest 5, libu64 3, GBA2 1.

`libultra/gu` is called out separately because it sits inside a hardware family but
is geometry math (`guScale`, `guTranslate`, matrix composition). Guardrail 2 applies:
math is reimplemented, not wrapped. Folding those 11 into the wrapper bucket because
of their directory would be exactly the kind of boundary-widening this policy exists
to prevent.

The `PORTED` set is concentrated in `src/actor` (146), `src/game` (136),
`src/effect` (130), `src/actor/npc` (84), `src/actor/tool` (26), plus ~40
single-file units.

Neither route closes the production gate on its own: the gate fails while
`${GAME_C_SOURCES}` compiles, and wrapped C stays in the tree by definition. Only
the `PORTED` units become deletion-eligible, and only under the six ledger
conditions.
