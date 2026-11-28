#!/usr/bin/env python3
"""Negative control for the full-scope item-data parity gate.

`tests/full_scope.rs` claims to compare every element of all 12 price tables and
all 58 list declarations against the C.  This control proves that claim: it plants
one mutation per family in a disposable copy and requires the gate to fail for
each, then restores the byte and requires a pass.

Traps this control avoids, all of which would make it vacuous:

- It does not copy `target/`.  A prebuilt test binary bakes `CARGO_MANIFEST_DIR`
  in via `env!()`, so it would read the real repository and pass regardless of
  what the copy contains.
- It uses an isolated `CARGO_TARGET_DIR` so the copied tree is compiled fresh.
- Each mutation anchor is asserted to appear exactly once before the write, so a
  silently-missed anchor fails the control instead of passing it.

Run from the repository root:

    python3 rust/nookery-item-data/tools/test_full_scope_mutation.py
"""

from __future__ import annotations

import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
CRATE = ROOT / "rust/nookery-item-data"

MUTATIONS = [
    (
        "a mid-table price element (ftr_price_table, 1267 entries)",
        "src/data/item/ftr_price.c",
        "    41240,\n    2560,\n",
        "    41240,\n    2561,\n",
    ),
    (
        "a single-element price table (food_price_table)",
        "src/data/item/food_price.c",
        "    20000,\n",
        "    20001,\n",
    ),
    (
        "an item list macro entry (ftr_listA)",
        "src/data/item/ftr_list.c",
        "FTR_START(FTR_SUM_CONT_CHEST02),",
        "FTR_START(FTR_SUM_CONT_CHEST03),",
    ),
    (
        "a hex item-list entry (cloth_listA)",
        "src/data/item/cloth_list.c",
        "    0x2403,\n",
        "    0x2404,\n",
    ),
    (
        "the numeric cloth season counts",
        "src/data/item/cloth_list.c",
        "u8 cloth_season_cnt[] = { 32, 10, 11, 9, 9 };",
        "u8 cloth_season_cnt[] = { 32, 10, 11, 9, 10 };",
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
    shutil.copytree(ROOT / "src" / "data" / "item", workspace / "src" / "data" / "item")
    # The crate inherits `edition`/`license`/`rust-version` from the workspace
    # root manifest.  Copying the real root would reference 29 sibling members
    # that are not in the fixture, so write the minimal equivalent instead.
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
        ["cargo", "test", "--test", "full_scope"],
        cwd=workspace / "rust" / CRATE.name,
        capture_output=True,
        text=True,
        check=False,
        env={**os.environ, "CARGO_TARGET_DIR": str(workspace / "target")},
    )
    return result.returncode == 0, result.stdout + result.stderr


def first_integer(text: str) -> str | None:
    """The first `    NN,` line inside an initializer, as an anchor."""
    for line in text.splitlines():
        stripped = line.strip()
        if stripped.endswith(",") and stripped[:-1].isdigit():
            return line + "\n"
    return None


def main() -> int:
    failures: list[str] = []
    with tempfile.TemporaryDirectory(prefix="item-scope-control-") as temp:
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
            anchor = old if old is not None else first_integer(original)
            if anchor is None:
                failures.append(f"{description}: no anchor could be derived")
                continue
            if original.count(anchor) != 1:
                failures.append(
                    f"{description}: anchor appeared {original.count(anchor)} times, expected 1"
                )
                continue
            replacement = new if new is not None else anchor.replace(
                anchor.strip().rstrip(","), str(int(anchor.strip().rstrip(',')) + 1)
            ) + "\n"
            target.write_text(original.replace(anchor, replacement, 1))

            passed_mutated, mutated_output = run_gate(workspace)
            if passed_mutated:
                failures.append(f"{description}: gate PASSED on mutated input (it must fail)")
            else:
                kind = "element mismatch" if "mismatch" in mutated_output or "panicked" in mutated_output else "other"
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
    print(f"\nnegative control passed: {len(MUTATIONS)} mutations each failed the gate and recovered")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
