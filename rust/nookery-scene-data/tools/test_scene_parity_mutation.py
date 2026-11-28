#!/usr/bin/env python3
"""Negative control for the scene-data parity gate.

`tests/parity.rs` in `nookery-scene-data` claims to compare scene values element
by element.  This control proves it by mutating a scene source in a disposable
copy and requiring the gate to fail, then restoring the byte and requiring a pass.

Traps avoided (each would make the control vacuous):

- `target/` is not copied: a prebuilt test binary bakes `CARGO_MANIFEST_DIR` in
  via `env!()`, so it would read the real repository and pass regardless.
- An isolated `CARGO_TARGET_DIR` forces a fresh compile of the fixture.
- The fixture gets a minimal workspace root, because the crate inherits
  `edition`/`license` and the real root references 29 absent siblings.
- Each anchor is asserted to appear exactly once before the write.

Run from the repository root:

    python3 rust/nookery-scene-data/tools/test_scene_parity_mutation.py
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
CRATE = ROOT / "rust/nookery-scene-data"

# (description, relative source, old text, new text)
MUTATIONS = [
    (
        "an actor position row in BG_TEST01_player_data",
        "src/data/scene/BG_TEST01.c",
        "{ 340, 0, 430 }",
        "{ 341, 0, 430 }",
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
    shutil.copytree(ROOT / "src" / "data" / "scene", workspace / "src" / "data" / "scene")
    shutil.copytree(ROOT / "include", workspace / "include")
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
    with tempfile.TemporaryDirectory(prefix="scene-parity-control-") as temp:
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
                    f"{description}: anchor appeared {original.count(old)} times, expected 1"
                )
                continue
            target.write_text(original.replace(old, new, 1))

            passed_mutated, mutated_output = run_gate(workspace)
            if passed_mutated:
                failures.append(f"{description}: gate PASSED on mutated input (it must fail)")
            else:
                print(f"mutation caught: {description}")

            target.write_text(original)
            passed_restored, _ = run_gate(workspace)
            if not passed_restored:
                failures.append(f"{description}: gate still fails after restoring the byte")

    if failures:
        print("\nNEGATIVE CONTROL FAILED:", file=sys.stderr)
        for failure in failures:
            print(f"  - {failure}", file=sys.stderr)
        return 1
    print(f"\nnegative control passed: {len(MUTATIONS)} mutation(s) failed the gate and recovered")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
