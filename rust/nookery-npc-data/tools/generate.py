#!/usr/bin/env python3
"""Generate the Rust NPC-data tables from the portable C data sources.

`src/data/npc/*.c` holds source-order C initializers for villager animation
descriptors, sound-effect tables, feel-effect tables and the default/house/grow
lists.  Setting aside the `model/` payload tree (whose `.inc` includes are
generated from the disc image), these files carry no generated payload, so the
initializers themselves are portable.

The generator emits a complete literal transcription of every declaration in
source order (see `crate::Value`).  It refuses to skip anything: an
unrecognised form raises, because a silently dropped declaration would leave a
green crate that is missing data.  Element-level parity is enforced separately
by `tests/parity.rs`, which re-reads the same C with an independent parser.
"""

from __future__ import annotations

import hashlib
import json
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
SOURCE_ROOT = ROOT / "src/data/npc"
CRATE_ROOT = ROOT / "rust/nookery-npc-data"
OUT = CRATE_ROOT / "src/generated.rs"
MANIFEST = CRATE_ROOT / "SOURCE_MANIFEST.toml"

# Every `src/data/npc/*.c` file is expected to be portable.  The `model/`
# subtree is disc-derived and deliberately excluded, not silently tolerated.
EXPECTED_PORTABLE = 248
EXPECTED_DISC_DERIVED = 348

STORAGE_QUALIFIERS = ("static", "extern", "const", "volatile", "register")


def strip_comments(source: str) -> str:
    """Remove C comments, preserving nothing but the token stream."""
    out: list[str] = []
    index = 0
    size = len(source)
    while index < size:
        if source.startswith("/*", index):
            end = source.find("*/", index + 2)
            if end < 0:
                raise ValueError("unterminated block comment")
            out.append(" ")
            index = end + 2
        elif source.startswith("//", index):
            end = source.find("\n", index + 2)
            if end < 0:
                index = size
            else:
                out.append(" ")
                index = end
        elif source[index] == '"':
            # Keep string literals verbatim: a comment marker inside one is data.
            out.append(source[index])
            index += 1
            while index < size:
                if source[index] == "\\":
                    out.append(source[index : index + 2])
                    index += 2
                    continue
                out.append(source[index])
                if source[index] == '"':
                    index += 1
                    break
                index += 1
        else:
            out.append(source[index])
            index += 1
    return "".join(out)


def split_top_level(body: str) -> list[str]:
    """Split an initializer body on commas that are not nested or quoted."""
    parts: list[str] = []
    current: list[str] = []
    braces = brackets = parens = 0
    index = 0
    size = len(body)
    quote: str | None = None
    while index < size:
        char = body[index]
        if quote is not None:
            current.append(char)
            if char == "\\" and index + 1 < size:
                current.append(body[index + 1])
                index += 2
                continue
            if char == quote:
                quote = None
            index += 1
            continue
        if char in "\"'":
            quote = char
            current.append(char)
        elif char == "{":
            braces += 1
            current.append(char)
        elif char == "}":
            braces -= 1
            current.append(char)
        elif char == "[":
            brackets += 1
            current.append(char)
        elif char == "]":
            brackets -= 1
            current.append(char)
        elif char == "(":
            parens += 1
            current.append(char)
        elif char == ")":
            parens -= 1
            current.append(char)
        elif char == "," and braces == 0 and brackets == 0 and parens == 0:
            parts.append("".join(current))
            current = []
        else:
            current.append(char)
        index += 1
    parts.append("".join(current))
    return [part.strip() for part in parts if part.strip()]


def parse_value(text: str) -> dict:
    """Parse one initializer element into an integer, float, token or list."""
    text = text.strip()
    if not text:
        raise ValueError("empty initializer element")
    if text.startswith("{"):
        if not text.endswith("}"):
            raise ValueError(f"unbalanced nested initializer: {text[:60]!r}")
        inner = text[1:-1]
        items = [parse_value(part) for part in split_top_level(inner)]
        return {"list": items}
    if re.fullmatch(r"[+-]?0[xX][0-9a-fA-F]+[uUlL]*", text):
        digits = re.sub(r"[uUlL]+$", "", text)
        return {"integer": int(digits, 16)}
    if re.fullmatch(r"[+-]?[0-9]+[uUlL]*", text):
        digits = re.sub(r"[uUlL]+$", "", text)
        return {"integer": int(digits, 10)}
    if re.fullmatch(r"[+-]?(?:[0-9]+\.[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?[fF]?", text):
        return {"float": text}
    return {"token": text}


DECLARATION = re.compile(
    r"(?P<type>(?:[A-Za-z_][A-Za-z0-9_]*[ \t*]+)+?)"
    r"(?P<name>[A-Za-z_][A-Za-z0-9_]*)"
    r"\s*(?P<array>(?:\[[^\]]*\])+)"
    r"\s*=\s*\{",
)

# A declaration head is everything before the `= {`: it can only contain the
# type words, the declarator name, pointer stars and array suffixes.  Greedy at
# the tail and parsed in code, because a lazy type capture happily splits
# `static u8` into a type of `static` and a name of `u8`.
DECLARATION_HEAD = re.compile(
    r"(?m)^[ \t]*(?P<head>[A-Za-z_][A-Za-z0-9_ \t*]*?(?:\[[^\]]*\])*)\s*=\s*\{"
)
ARRAY_SUFFIX = re.compile(r"((?:\[[^\]]*\])+)$")
IDENTIFIER = re.compile(r"^(?P<name>[A-Za-z_][A-Za-z0-9_]*)$")


def normalise_type(text: str) -> str:
    words = text.replace("*", " * ").split()
    kept = [word for word in words if word not in STORAGE_QUALIFIERS]
    return " ".join(kept) if kept else " ".join(words)


def split_declaration_head(head: str) -> tuple[str, str, str]:
    """Split `static const u8 *name[2][3]` into (type, name, array_suffix)."""
    head = head.strip()
    array = ""
    match = ARRAY_SUFFIX.search(head)
    if match:
        array = match.group(1)
        head = head[: match.start()].rstrip()
    # The declarator is the trailing identifier; everything before it is type.
    tokens = head.replace("*", " * ").split()
    if len(tokens) < 2:
        raise ValueError(f"declaration head has no type/name pair: {head!r}")
    name = tokens[-1]
    if not IDENTIFIER.fullmatch(name):
        raise ValueError(f"declarator is not an identifier: {name!r}")
    type_text = " ".join(tokens[:-1])
    return normalise_type(type_text), name, array


def find_declarations(source: str) -> list[tuple[str, str, str, dict]]:
    """Return (c_type, name, array_suffix, value) for every declaration."""
    results: list[tuple[str, str, str, dict]] = []
    consumed_to = -1
    for match in DECLARATION_HEAD.finditer(source):
        if match.start() < consumed_to:
            # Inside an initializer already transcribed: not a new declaration.
            continue
        c_type, name, array = split_declaration_head(match.group("head"))
        open_index = match.end() - 1
        close_index = matching_brace(source, open_index)
        consumed_to = close_index + 1
        body = source[match.end() : close_index]
        items = [parse_value(part) for part in split_top_level(body)]
        results.append((c_type, name, array, {"list": items}))
    return results


def matching_brace(source: str, open_index: int) -> int:
    depth = 0
    index = open_index
    size = len(source)
    while index < size:
        char = source[index]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return index
        elif char == '"':
            index += 1
            while index < size and source[index] != '"':
                if source[index] == "\\":
                    index += 1
                index += 1
        index += 1
    raise ValueError(f"unclosed initializer at byte {open_index}")


def canonical(value: dict) -> str:
    """Deterministic serialisation used for the per-declaration digest."""
    return json.dumps(value, sort_keys=True, separators=(",", ":"))


def classify() -> tuple[list[Path], list[Path]]:
    eligible: list[Path] = []
    disc_derived: list[Path] = []
    for path in sorted(SOURCE_ROOT.glob("*.c")):
        if '#include "assets/' in path.read_text():
            disc_derived.append(path)
        else:
            eligible.append(path)
    for path in sorted((SOURCE_ROOT / "model").rglob("*.c")):
        disc_derived.append(path)

    if len(eligible) != EXPECTED_PORTABLE:
        raise SystemExit(
            f"portable NPC source count changed: {len(eligible)} != {EXPECTED_PORTABLE}"
        )
    if len(disc_derived) != EXPECTED_DISC_DERIVED:
        raise SystemExit(
            f"disc-derived NPC source count changed: {len(disc_derived)} != {EXPECTED_DISC_DERIVED}"
        )
    return eligible, disc_derived


def rust_literal(value: dict) -> str:
    if "integer" in value:
        return f"Value::Integer({value['integer']}_i128)"
    if "float" in value:
        return f'Value::Float("{value["float"]}")'
    if "token" in value:
        token = value["token"].replace("\\", "\\\\").replace('"', '\\"')
        return f'Value::Token("{token}")'
    items = value["list"]
    if not items:
        return "Value::List(&[])"
    inner = ", ".join(rust_literal(item) for item in items)
    return f"Value::List(&[{inner}])"


def render(sources: list[Path]) -> str:
    lines = [
        "//! Generated by `tools/generate.py`; do not edit by hand.",
        "use crate::{Declaration, SourceFile, Value};",
        "",
        "/// Every portable NPC source, in path order.",
        "pub static SOURCE_FILES: &[SourceFile] = &[",
    ]
    total_declarations = 0
    for path in sources:
        raw = path.read_bytes()
        text = strip_comments(raw.decode("utf-8", errors="strict"))
        declarations = find_declarations(text)
        if not declarations:
            raise SystemExit(f"no declarations found in {path}")
        total_declarations += len(declarations)
        rel = path.relative_to(ROOT).as_posix()
        lines.append("    SourceFile {")
        lines.append(f'        source_path: "{rel}",')
        lines.append(f"        source_bytes: {len(raw)},")
        lines.append(f'        source_sha256: "{hashlib.sha256(raw).hexdigest()}",')
        lines.append("        declarations: &[")
        for c_type, name, array, value in declarations:
            digest = hashlib.sha256(canonical(value).encode()).hexdigest()
            lines.append("            Declaration {")
            lines.append(f'                name: "{name}",')
            lines.append(f'                c_type: "{c_type}",')
            lines.append(f"                array_suffix: {rust_string(array)},")
            lines.append(f"                entry_count: {len(value['list'])},")
            lines.append(f'                values_sha256: "{digest}",')
            lines.append(f"                values: {rust_literal(value)},")
            lines.append("            },")
        lines.append("        ],")
        lines.append("    },")
    lines.append("];")
    lines.append("")
    print(f"emitted {len(sources)} sources, {total_declarations} declarations")
    return "\n".join(lines)


def rust_string(text: str) -> str:
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    return f'Some("{escaped}")' if text else "None"


def render_manifest(sources: list[Path], disc_derived: list[Path]) -> str:
    lines = [
        "# Generated by rust/nookery-npc-data/tools/generate.py; do not edit by hand.",
        "# `source_sha256` hashes the exact C bytes of the portable translation unit.",
        "# Every declaration in each source is transcribed in source order.",
        "",
        f"portable_sources = {len(sources)}",
        f"disc_derived_sources = {len(disc_derived)}",
        "",
    ]
    for path in sources:
        raw = path.read_bytes()
        text = strip_comments(raw.decode("utf-8", errors="strict"))
        declarations = find_declarations(text)
        rel = path.relative_to(ROOT).as_posix()
        lines.extend(
            [
                "[[source]]",
                f'path = "{rel}"',
                f"source_bytes = {len(raw)}",
                f'source_sha256 = "{hashlib.sha256(raw).hexdigest()}"',
                f"declaration_count = {len(declarations)}",
                f'symbols = [{", ".join(json.dumps(name) for _t, name, _a, _v in declarations)}]',
                "",
            ]
        )
    return "\n".join(lines)


def format_rust(source: str, path: Path) -> str:
    """Format generated Rust so `cargo fmt --check` and `--check` agree."""
    result = subprocess.run(
        ["rustfmt", "--edition", "2024", "--emit", "stdout"],
        input=source,
        text=True,
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        raise SystemExit(f"rustfmt failed on {path}: {result.stderr}")
    return result.stdout


def main() -> int:
    check = "--check" in sys.argv[1:]
    eligible, disc_derived = classify()
    outputs = {
        OUT: format_rust(render(eligible), OUT),
        MANIFEST: render_manifest(eligible, disc_derived),
    }
    stale = False
    for path, content in outputs.items():
        if check:
            if not path.is_file() or path.read_text() != content:
                print(f"stale generated file: {path}", file=sys.stderr)
                stale = True
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(content)
            print(f"wrote {path}")
    return 1 if stale else 0


if __name__ == "__main__":
    raise SystemExit(main())
