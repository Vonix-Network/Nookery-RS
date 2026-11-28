#!/usr/bin/env python3
"""Negative control for the NPC-data parity gate.

A parity test that cannot fail proves nothing.  This script copies the crate and
its C sources into a disposable tree, plants one mutation, and requires
`every_value_matches_the_c_source` to FAIL for that mutation.  It then restores
the byte and requires the gate to pass again, so a permanent failure cannot be
mistaken for a working control.

Run from the repository root:

    python3 rust/nookery-npc-data/tools/test_parity_mutation.py
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
CRATE = ROOT / "rust/nookery-npc-data"

# (description, relative source path, old text, new text)
MUTATIONS = [
    (
        "a scalar animation descriptor's frame count",
        "src/data/npc/npc_1_a1.c",
        "    1.0f,\n    9.0f,\n",
        "    1.0f,\n    8.0f,\n",
    ),
    (
        "one element inside a large keyframe table",
        "src/data/npc/npc_1_a1.c",
        "    9, 0,    142, 1, 0,    0, 9, 0,    0, 1, 0,    0,   4, 0,    0,     7, -150, 0,",
        "    9, 0,    143, 1, 0,    0, 9, 0,    0, 1, 0,    0,   4, 0,    0,     7, -150, 0,",
    ),
    (
        "a villager default-list cloth identifier",
        "src/data/npc/default_list.c",
        "{ ITM_CLOTH038, 0x0077, 0x00 }",
        "{ ITM_CLOTH039, 0x0077, 0x00 }",
    ),
]


def copy_tree(destination: Path) -> Path:
    """Recreate the minimal repo shape the crate needs to run its gate.

    `target/` is deliberately NOT copied: a prebuilt test binary has the original
    `CARGO_MANIFEST_DIR` baked in at compile time via `env!()`, so it would read
    the real repository and pass no matter what this copy contains.
    """
    workspace = destination / "repo"
    (workspace / "rust").mkdir(parents=True)
    shutil.copytree(
        CRATE,
        workspace / "rust" / CRATE.name,
        ignore=shutil.ignore_patterns("target"),
    )
    shutil.copytree(ROOT / "src" / "data" / "npc", workspace / "src" / "data" / "npc")
    return workspace


def run_gate(workspace: Path) -> tuple[bool, str]:
    result = subprocess.run(
        ["cargo", "test", "--test", "parity", "every_value_matches_the_c_source"],
        cwd=workspace / "rust" / CRATE.name,
        capture_output=True,
        text=True,
        check=False,
        env={**os.environ, "CARGO_TARGET_DIR": str(workspace / "target")},
    )
    return result.returncode == 0, result.stdout + result.stderr


def main() -> int:
    failures: list[str] = []
    with tempfile.TemporaryDirectory(prefix="npc-parity-control-") as temp:
        workspace = copy_tree(Path(temp))
        passed, output = run_gate(workspace)
        if not passed:
            print("UNEXPECTED: the unmutated copy already fails", file=sys.stderr)
            print(output[-3000:], file=sys.stderr)
            return 1
        print("baseline copy: gate passes")

        for description, relative, old, new in MUTATIONS:
            target = workspace / relative
            original = target.read_text()
            if original.count(old) != 1:
                failures.append(
                    f"{description}: anchor text appeared {original.count(old)} times, expected 1"
                )
                continue
            target.write_text(original.replace(old, new, 1))
            passed_mutated, mutated_output = run_gate(workspace)
            if passed_mutated:
                failures.append(f"{description}: gate PASSED on mutated input (it must fail)")
            else:
                reason = "value mismatch" if "value mismatch" in mutated_output else "other"
                print(f"mutation caught ({reason}): {description}")

            target.write_text(original)
            passed_restored, _ = run_gate(workspace)
            if not passed_restored:
                failures.append(f"{description}: gate still fails after restoring the byte")

    if failures:
        print("\nNEGATIVE CONTROL FAILED:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print(f"\nnegative control passed: {len(MUTATIONS)} mutations each failed the gate and recovered")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
