#!/usr/bin/env python3
"""The honest pure-Rust production gate.

This gate answers one question and refuses to soften it: **does the production
build still compile C/C++ game sources?** It fails while `${GAME_C_SOURCES}`
remains in `CMakeLists.txt`, because that set is the C game path and compiling it
means the shipped application is not pure Rust.

That failure is the ledger row, not a regression. The gate exists so the claim
"the port is complete" cannot be made while C is still on the production path.
Never weaken, bypass or special-case it to reach green -- the correct way to make
it pass is to finish the port and delete the C set, which `docs/PORT_CLEANUP_LEDGER.md`
governs.

Checks, all required to pass:

1. `CMakeLists.txt` contains no `${GAME_C_SOURCES}` reference.
2. Every `file(GLOB ... "src/*.c")` collector for game sources is gone.
3. The production executable's link rule does not name a C/C++ game object.
4. `src/` contains no `.c` file that is neither disc-derived nor explicitly
   recorded in a Rust data crate.

Exit codes: 0 = pure Rust on the production path, 1 = C still on the production
path, 2 = the gate could not evaluate its inputs (treated as failure).

Usage:
    python3 tools/pure-rust-production-gate.py
    python3 tools/pure-rust-production-gate.py --json
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
CMAKE = ROOT / "CMakeLists.txt"

# Every crate manifest that records which C sources it represents.
DATA_MANIFESTS = (
    "rust/nookery-field-data/SOURCE_MANIFEST.toml",
    "rust/nookery-item-data/SOURCE_MANIFEST.toml",
    "rust/nookery-npc-data/SOURCE_MANIFEST.toml",
    "rust/nookery-model-data/SOURCE_MANIFEST.toml",
    "rust/nookery-scene-data/SCENE_SOURCE_MANIFEST.toml",
    "rust/nookery-data-tables/SOURCE_MANIFEST.toml",
)
FURNITURE_GENERATED = "rust/nookery-scene-data/src/generated/furniture_part3.rs"


def check_cmake_game_sources() -> tuple[bool, str, int]:
    if not CMAKE.is_file():
        return False, "CMakeLists.txt is missing", 2
    text = CMAKE.read_text(encoding="utf-8", errors="strict")
    references = len(re.findall(r"\$\{GAME_C_SOURCES\}", text))
    if references:
        return (
            False,
            f"{references} ${{GAME_C_SOURCES}} reference(s) remain in CMakeLists.txt; "
            "the C game path is still compiled",
            references,
        )
    return True, "no ${GAME_C_SOURCES} reference in CMakeLists.txt", 0


def check_cmake_globs() -> tuple[bool, str, int]:
    text = CMAKE.read_text(encoding="utf-8", errors="strict")
    globs = re.findall(r'file\s*\(\s*GLOB\w*\s+[^)]*"\$\{DECOMP_ROOT\}/src/\*\.(?:c|cpp)"', text)
    if globs:
        return (
            False,
            f"{len(globs)} game-source GLOB collector(s) remain in CMakeLists.txt",
            len(globs),
        )
    return True, "no game-source GLOB collector in CMakeLists.txt", 0


def check_no_game_c_objects() -> tuple[bool, str, int]:
    """A linked C object from `src/` means C is on the production path."""
    text = CMAKE.read_text(encoding="utf-8", errors="strict")
    # Any target_link / add_executable line naming a decomp src/*.c object.
    offenders = re.findall(r"[\w${}/.\-]*\$\{DECOMP_ROOT\}/src/[\w/.\-]+\.c\b", text)
    if offenders:
        return (
            False,
            f"{len(offenders)} decomp src/*.c object(s) still referenced by CMake",
            len(offenders),
        )
    return True, "no decomp src/*.c object referenced by CMake", 0


def represented_sources() -> set[str]:
    represented: set[str] = set()
    for relative in DATA_MANIFESTS:
        path = ROOT / relative
        if not path.is_file():
            continue
        text = path.read_text(encoding="utf-8", errors="strict")
        for match in re.findall(r'^(?:path|source_path)\s*=\s*"([^"]+)"', text, re.M):
            represented.add(match)
        for group in re.findall(r"^(?:payloads)\s*=\s*\[(.*?)\]", text, re.M):
            for match in re.findall(r'"([^"]+)"', group):
                represented.add(match)
    furniture = ROOT / FURNITURE_GENERATED
    if furniture.is_file():
        text = furniture.read_text(encoding="utf-8", errors="strict")
        for match in re.findall(r'source_path:\s*"([^"]+)"', text):
            represented.add(match)
    return represented


def check_no_unrepresented_c() -> tuple[bool, str, int]:
    represented = represented_sources()
    unrepresented = 0
    for path in (ROOT / "src").rglob("*.c"):
        relative = path.relative_to(ROOT).as_posix()
        try:
            text = path.read_text(encoding="utf-8", errors="strict")
        except (UnicodeDecodeError, OSError):
            continue
        if '#include "assets/' in text:
            continue  # disc-derived payload, not portable source
        if relative in represented:
            continue
        unrepresented += 1
    if unrepresented:
        return (
            False,
            f"{unrepresented} portable C unit(s) under src/ are not represented in any "
            "Rust data crate and not yet ported",
            unrepresented,
        )
    return True, "every portable C unit is either ported or disc-derived", 0


CHECKS = (
    ("cmake_game_c_sources", check_cmake_game_sources),
    ("cmake_game_globs", check_cmake_globs),
    ("cmake_game_c_objects", check_no_game_c_objects),
    ("unrepresented_c", check_no_unrepresented_c),
)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--json", action="store_true", help="emit a machine-readable report")
    args = parser.parse_args()

    results = []
    failed = False
    unevaluable = False
    for name, check in CHECKS:
        try:
            passed, detail, count = check()
        except Exception as error:  # a gate that cannot run must not pass
            passed, detail, count = False, f"could not evaluate: {error}", 0
            unevaluable = True
        results.append(
            {"check": name, "passed": passed, "detail": detail, "count": count}
        )
        failed = failed or not passed

    if args.json:
        print(
            json.dumps(
                {
                    "pure_rust_production": not failed,
                    "ledger_row": "C remains on the production path" if failed else None,
                    "checks": results,
                },
                indent=2,
            )
        )
    else:
        print("Nookery-RS pure-Rust production gate")
        print("=" * 44)
        for result in results:
            print(f"[{'PASS' if result['passed'] else 'FAIL'}] {result['check']}: {result['detail']}")
        print("=" * 44)
        if failed:
            print(
                "RESULT: FAIL -- the production build still compiles C/C++ game sources.\n"
                "        This is the PORT_CLEANUP_LEDGER row, not a regression."
            )
        else:
            print("RESULT: PASS -- no C/C++ game source remains on the production path.")

    if unevaluable:
        return 2
    return 1 if failed else 0


if __name__ == "__main__":
    raise SystemExit(main())
