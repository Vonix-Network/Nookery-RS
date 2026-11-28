#!/usr/bin/env python3
"""Negative control for the data-tables parity gate.

`tests/parity.rs` claims to compare initializer lists, scalar constants, storage
declarations and fragment rows against the C. This control plants one mutation per
class in a disposable copy and requires the gate to fail for each, then restores
the byte and requires a pass.

Traps avoided, each of which would make the control vacuous:

- `target/` is not copied: a prebuilt test binary bakes `CARGO_MANIFEST_DIR` in
  via `env!()` and would read the real repository regardless of the copy.
- An isolated `CARGO_TARGET_DIR` forces a fresh compile.
- A minimal workspace root is written, because the crate inherits
  `edition`/`license` and the real root references absent siblings.
- Every anchor is asserted to appear exactly once before the write.

Run from the repository root:

    python3 rust/nookery-data-tables/tools/test_parity_mutation.py
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
CRATE = ROOT / "rust/nookery-data-tables"

# (description, relative source, old text, new text)
MUTATIONS = [
    (
        "an initializer-list element (titledemo pact0 key data)",
        "src/data/titledemo/pact0.c",
        "0x02EC, 0x04EA, 0x06E4,",
        "0x02ED, 0x04EA, 0x06E4,",
    ),
    (
        "a scalar float constant (JAC_DAC_RATE)",
        "src/static/jaudio_NES/internal/rate.c",
        "f32 JAC_DAC_RATE     = 32028.5f;",
        "f32 JAC_DAC_RATE     = 32028.6f;",
    ),
    (
        "a scalar integer constant (JAC_SUBFRAMES)",
        "src/static/jaudio_NES/internal/rate.c",
        "u32 JAC_SUBFRAMES    = 7;",
        "u32 JAC_SUBFRAMES    = 8;",
    ),
    (
        "a fragment row's boolean (npc conv master anime)",
        "src/actor/npc/ac_npc_conv_master_anime.c",
        "{ aNPC_ANIM_WAIT1, FALSE },\n{ aNPC_ANIM_WALK1, TRUE },\n{ aNPC_ANIM_WAIT1, TRUE },",
        "{ aNPC_ANIM_WAIT1, TRUE },\n{ aNPC_ANIM_WALK1, TRUE },\n{ aNPC_ANIM_WAIT1, TRUE },",
    ),
    (
        "a non-array aggregate's first member (iam_weather_fine)",
        "src/actor/ac_weather_fine.c",
        "aWeather_Profile_c iam_weather_fine = {\n    NULL,",
        "aWeather_Profile_c iam_weather_fine = {\n    NULL, /* touched */ NULL,",
    ),
]


def copy_tree(destination: Path) -> Path:
    workspace = destination / "repo"
    (workspace / "rust").mkdir(parents=True)
    shutil.copytree(
        CRATE,
        workspace / "rust" / CRATE.name,
        ignore=shutil.ignore_patterns("target"),
    )
    shutil.copytree(ROOT / "src", workspace / "src")
    (workspace / "rust" / "Cargo.toml").write_text(
        '[workspace]\n'
        'resolver = "2"\n'
        f'members = ["{CRATE.name}"]\n'
        '\n'
        '[workspace.package]\n'
        'edition = "2024"\n'
        'license = "MIT"\n'
        'rust-version = "1.85"\n'
    )
    return workspace


def run_gate(workspace: Path) -> tuple[bool, str]:
    result = subprocess.run(
        ["cargo", "test", "--test", "parity"],
        cwd=workspace / "rust" / CRATE.name,
        capture_output=True,
        text=True,
        check=False,
        env={**os.environ, "CARGO_TARGET_DIR": str(workspace / "target")},
    )
    return result.returncode == 0, result.stdout + result.stderr


def main() -> int:
    failures: list[str] = []
    with tempfile.TemporaryDirectory(prefix="data-tables-control-") as temp:
        workspace = copy_tree(Path(temp))
        passed, output = run_gate(workspace)
        if not passed:
            print("UNEXPECTED: the unmutated copy already fails", file=sys.stderr)
            print(output[-4000:], file=sys.stderr)
            return 1
        print("baseline copy: gate passes")

        for description, relative, old, new in MUTATIONS:
            target = workspace / relative
            original = target.read_text()
            if original.count(old) != 1:
                failures.append(
                    f"{description}: anchor appeared {original.count(old)} times, expected 1"
                )
                continue
            target.write_text(original.replace(old, new, 1))

            passed_mutated, mutated_output = run_gate(workspace)
            if passed_mutated:
                failures.append(f"{description}: gate PASSED on mutated input (it must fail)")
            else:
                kind = (
                    "value mismatch"
                    if "mismatch" in mutated_output
                    else "other"
                )
                print(f"mutation caught ({kind}): {description}")

            target.write_text(original)
            passed_restored, _ = run_gate(workspace)
            if not passed_restored:
                failures.append(f"{description}: gate still fails after restoring the byte")

    if failures:
        print("\nNEGATIVE CONTROL FAILED:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print(
        f"\nnegative control passed: {len(MUTATIONS)} mutations each failed the gate and recovered"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
