#!/usr/bin/env python3
"""Negative control for the gu-math differential gate.

`tests/differential.rs` compares this crate against the real `libultra/gu` C. This
control proves the comparison can fail: it plants one mutation per numeric class in a
disposable copy of the crate, requires the differential to reject each, then restores
the source and requires a pass.

Traps avoided, each of which would make the control vacuous:

- `target/` is not copied: a prebuilt test binary bakes `CARGO_MANIFEST_DIR` in via
  `env!()` and would read the real crate regardless of the copy.
- An isolated `CARGO_TARGET_DIR` forces a fresh compile.
- A minimal workspace root is written, because the crate inherits
  `edition`/`license`/`rust-version`.
- Each anchor is asserted to appear exactly once before the write.

Run from the repository root:

    python3 rust/nookery-gu-math/parity/test_mutation.py
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
CRATE = ROOT / "rust/nookery-gu-math"

# (description, old text, new text)
MUTATIONS = [
    (
        "fixed-point truncation offset by one unit",
        "    (value * FIX32_SCALE) as i32\n",
        "    ((value * FIX32_SCALE) as i32) + 1\n",
    ),
    (
        "identity diagonal weakened",
        "        row[index] = 1.0;",
        "        row[index] = 1.000_001;",
    ),
    (
        "translate written to the wrong row",
        "    m[3][0] = x;",
        "    m[0][3] = x;",
    ),
    (
        "look-at look vector loses its negation",
        "    let len = -1.0f32 / len;",
        "    let len = 1.0f32 / len;",
    ),
    (
        "perspective normalisation branch inverted",
        "    let persp_norm = if near + far <= 2.0 {",
        "    let persp_norm = if near + far > 2.0 {",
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
        ["cargo", "test", "--test", "differential"],
        cwd=workspace / "rust" / CRATE.name,
        capture_output=True,
        text=True,
        check=False,
        env={**os.environ, "CARGO_TARGET_DIR": str(workspace / "target")},
    )
    return result.returncode == 0, result.stdout + result.stderr


def main() -> int:
    failures: list[str] = []
    with tempfile.TemporaryDirectory(prefix="gu-math-control-") as temp:
        workspace = copy_tree(Path(temp))
        passed, output = run_gate(workspace)
        if not passed:
            print("UNEXPECTED: the unmutated copy already fails", file=sys.stderr)
            print(output[-4000:], file=sys.stderr)
            return 1
        print("baseline copy: differential gate passes")

        source = workspace / "rust" / CRATE.name / "src" / "lib.rs"
        original = source.read_text()
        for description, old, new in MUTATIONS:
            if original.count(old) != 1:
                failures.append(
                    f"{description}: anchor appeared {original.count(old)} times, expected 1"
                )
                continue
            source.write_text(original.replace(old, new, 1))

            passed_mutated, mutated_output = run_gate(workspace)
            if passed_mutated:
                failures.append(f"{description}: differential PASSED on mutated input")
            else:
                print(f"mutation caught: {description}")

            source.write_text(original)
            passed_restored, _ = run_gate(workspace)
            if not passed_restored:
                failures.append(f"{description}: gate still fails after restoring")

    if failures:
        print("\nNEGATIVE CONTROL FAILED:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print(f"\nnegative control passed: {len(MUTATIONS)} mutations each failed the gate and recovered")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
