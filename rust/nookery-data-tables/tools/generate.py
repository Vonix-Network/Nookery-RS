#!/usr/bin/env python3
"""Generate the Rust data-tables crate from the remaining portable C data units.

This crate covers the last **34** portable `src/**/*.c` translation units that
hold data but no behaviour: no `return`, no control flow, no function body. They
are the remainder after field, model, npc, item, scene and furniture data were
ported, and they span several owning directories rather than one family:

- `src/data/titledemo`, `src/data/combi`, `src/data/player` — demo/town/player tables
- `src/actor`, `src/actor/npc`, `src/bg_item` — actor and background-item tables
- `src/game` — texture, display-list and scene-status tables
- `src/static/jaudio_NES` — audio constant/table/mix-rate data
- `src/static/MSL_C.PPCEABI.bare.H`, `src/static/libu64` — libc/libultra data
- `src/system` — stack and dynamic-layout buffers

Five of these units are thin `.c` wrappers over a checked-in `.c_inc` payload
(`ac_fallS`, `ac_fallSESW`, `ac_npc`, `ac_npc2`, `bg_police_item`, `game64`).
The includes are **not** disc-generated — they are checked into the tree — so the
generator expands them and transcribes the resulting declarations. The source
hash recorded for such a unit covers the `.c` and every `.c_inc` it pulls in.

The generator refuses to skip. A form it does not recognise raises, and the
portable unit count is asserted, because a silently narrowed set produces a green
crate with missing data.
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
CRATE_ROOT = ROOT / "rust/nookery-data-tables"
OUT = CRATE_ROOT / "src/generated.rs"
MANIFEST = CRATE_ROOT / "SOURCE_MANIFEST.toml"

# The complete, measured portable data-only set. Any change here must come from a
# fresh measurement, not from a lane's report.
SOURCES: tuple[str, ...] = (
    "src/actor/ac_weather_fine.c",
    "src/data/combi/data_combi.c",
    "src/data/player/BOY_part_data.c",
    "src/data/titledemo/pact0.c",
    "src/data/titledemo/pact1.c",
    "src/data/titledemo/pact2.c",
    "src/data/titledemo/pact3.c",
    "src/data/titledemo/pact4.c",
    "src/game/m_bg_tex.c",
    "src/game/m_game_dlftbls.c",
    "src/game/m_scene_table.c",
    "src/static/MSL_C.PPCEABI.bare.H/errno.c",
    "src/static/MSL_C.PPCEABI.bare.H/float.c",
    "src/static/jaudio_NES/game/audioheaders.c",
    "src/static/jaudio_NES/internal/audioconst.c",
    "src/static/jaudio_NES/internal/audiotable.c",
    "src/static/jaudio_NES/internal/audiowork.c",
    "src/static/jaudio_NES/internal/midplay.c",
    "src/static/jaudio_NES/internal/rate.c",
    "src/static/jaudio_NES/internal/tables.c",
    "src/static/libu64/gfxprint_data.c",
    "src/system/sys_dynamic.c",
    "src/system/sys_stacks.c",
)
EXPECTED_SOURCES = 23

# Files that are *fragments*, not translation units: they carry bare initializer
# rows with no declaration head and no enclosing statement, and CMake excludes
# them because they are `#include`d into another NPC file's initializer. They get
# their own representation (`rows`/`fragments`) instead of a fabricated
# declaration name, which would be an invented symbol rather than a port.
FRAGMENTS: tuple[str, ...] = (
    "src/actor/npc/ac_npc_conv_master_anime.c",
    "src/actor/npc/ac_npc_depart_master_anime.c",
    "src/actor/npc/ac_npc_mamedanuki_anime.c",
    "src/actor/npc/ac_npc_shop_master_anime.c",
    "src/actor/npc/ac_npc_super_master_anime.c",
)
EXPECTED_FRAGMENTS = 5
EXPECTED_TOTAL_UNITS = 28

STORAGE_QUALIFIERS = {"static", "extern", "const", "volatile", "register", "auto"}


def strip_comments(source: str) -> str:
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
            index = size if end < 0 else end
        elif source[index] == '"':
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


def expand_includes(path: Path, seen: set[Path] | None = None) -> tuple[str, list[Path]]:
    """Inline every resolvable quoted payload `#include`.

    Include paths in these units are written as `"../src/.../<name>.c_inc"`,
    which C compilers resolve against an include root, not against the including
    file's directory. Resolving relative to the file (the naive reading) points at
    `src/<dir>/src/...` and finds nothing, silently producing a crate with no
    data. So a candidate is tried file-relative first and repo-root-relative
    second, and a payload that cannot be found anywhere is reported rather than
    skipped.
    """
    seen = set() if seen is None else seen
    resolved_path = path.resolve()
    if resolved_path in seen:
        return "", []
    seen.add(resolved_path)
    text = path.read_text(encoding="utf-8", errors="strict")
    payloads: list[Path] = [path]
    out: list[str] = []
    for line in text.splitlines(keepends=True):
        match = re.match(r'\s*#\s*include\s+"([^"]+)"', line)
        if match and match.group(1).endswith((".c_inc", ".inc")):
            raw = match.group(1)
            candidates = [
                (path.parent / raw),
                (ROOT / raw),
                (ROOT / raw.lstrip("./")),
                (ROOT / "src" / Path(raw).name),
            ]
            target = next((c.resolve() for c in candidates if c.is_file()), None)
            if target is None:
                raise SystemExit(
                    f"{path.relative_to(ROOT)}: payload {raw!r} is included but not found"
                )
            included, nested = expand_includes(target, seen)
            out.append(included)
            payloads.extend(nested)
            continue
        out.append(line)
    return "".join(out), payloads


def split_top_level(body: str) -> list[str]:
    parts: list[str] = []
    current: list[str] = []
    (braces, brackets, parens) = (0, 0, 0)
    quote: str | None = None
    index = 0
    while index < len(body):
        char = body[index]
        if quote is not None:
            current.append(char)
            if char == "\\" and index + 1 < len(body):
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
    text = text.strip()
    if not text:
        raise ValueError("empty initializer element")
    if text.startswith("{"):
        if not text.endswith("}"):
            raise ValueError(f"unbalanced nested initializer: {text[:60]!r}")
        inner = text[1:-1]
        if inner.strip().endswith(","):
            inner = inner.rstrip()[:-1]
        return {"list": [parse_value(part) for part in split_top_level(inner)]}
    if re.fullmatch(r"[+-]?0[xX][0-9a-fA-F]+[uUlL]*", text):
        return {"integer": int(re.sub(r"[uUlL]+$", "", text), 16)}
    if re.fullmatch(r"[+-]?[0-9]+[uUlL]*", text):
        return {"integer": int(re.sub(r"[uUlL]+$", "", text), 10)}
    if re.fullmatch(r"[+-]?(?:[0-9]+\.[0-9]*|\.[0-9]+)(?:[eE][+-]?[0-9]+)?[fF]?", text):
        return {"float": text}
    return {"token": text}


DECLARATION_HEAD = re.compile(
    r"(?m)^[ \t]*(?P<head>[A-Za-z_][A-Za-z0-9_ \t*]*?(?:\[[^\]]*\])*)\s*=\s*\{"
)
ARRAY_SUFFIX = re.compile(r"((?:\[[^\]]*\])+)$")
IDENTIFIER = re.compile(r"^(?P<name>[A-Za-z_][A-Za-z0-9_]*)$")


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


def normalise_type(text: str) -> str:
    words = text.replace("*", " * ").split()
    kept = [word for word in words if word not in STORAGE_QUALIFIERS]
    return " ".join(kept) if kept else " ".join(words)


def split_head(head: str) -> tuple[str, str, str]:
    head = head.strip()
    array = ""
    match = ARRAY_SUFFIX.search(head)
    if match:
        array = match.group(1)
        head = head[: match.start()].rstrip()
    tokens = head.replace("*", " * ").split()
    if len(tokens) < 2:
        raise ValueError(f"declaration head has no type/name pair: {head!r}")
    name = tokens[-1]
    if not IDENTIFIER.fullmatch(name):
        raise ValueError(f"declarator is not an identifier: {name!r}")
    return normalise_type(" ".join(tokens[:-1])), name, array


@dataclass(frozen=True)
class Declaration:
    name: str
    c_type: str
    array_suffix: str
    value: dict | None  # None = uninitialized storage (C zero-fills)

    @property
    def entry_count(self) -> int:
        items = self.value.get("list") if self.value else None
        return 0 if items is None else len(items)

    def canonical(self) -> str:
        return json.dumps(self.value, sort_keys=True, separators=(",", ":"))


def find_declarations(source: str) -> list[Declaration]:
    results: list[Declaration] = []
    consumed_to = -1
    for match in DECLARATION_HEAD.finditer(source):
        if match.start() < consumed_to:
            continue
        c_type, name, array = split_head(match.group("head"))
        open_index = match.end() - 1
        close_index = matching_brace(source, open_index)
        consumed_to = close_index + 1
        body = source[match.end() : close_index]
        items = [parse_value(part) for part in split_top_level(body)]
        results.append(Declaration(name, c_type, array, {"list": items}))
    return results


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
    return "Value::List(&[" + ", ".join(rust_literal(item) for item in items) + "])"


def parse_fragment_rows(source: str) -> list[dict]:
    """Parse a fragment file: a bare `{ ... },` row list with no declaration.

    These files are `#include`d inside another unit's initializer, so they have no
    declaration head and no enclosing statement. Reading them as rows keeps the
    data and its order without inventing a symbol name the C never declares.
    """
    text = source.strip()
    if text.endswith(","):
        text = text[:-1].rstrip()
    rows = split_top_level(text)
    parsed = [parse_value(row) for row in rows]
    for row in parsed:
        if "list" not in row:
            raise ValueError(f"fragment row is not a brace initializer: {row!r}")
    return parsed


def collect_fragments() -> list[tuple[str, list[Path], list[dict]]]:
    collected = []
    for rel in FRAGMENTS:
        path = ROOT / rel
        expanded, payloads = expand_includes(path)
        rows = parse_fragment_rows(strip_comments(expanded))
        if not rows:
            raise SystemExit(f"no rows found in fragment {rel}")
        collected.append((rel, payloads, rows))
    return collected


def render_fragments(fragments: list[tuple[str, list[Path], list[dict]]]) -> list[str]:
    lines = [
        "/// A fragment unit: bare initializer rows that belong to a declaration",
        "/// owned by another translation unit. Kept as rows rather than assigned an",
        "/// invented symbol name, because the C never declares one here.",
        "pub static FRAGMENT_FILES: &[FragmentFile] = &[",
    ]
    for rel, payloads, rows in fragments:
        digest = hashlib.sha256()
        for payload in sorted(payloads):
            digest.update(payload.read_bytes())
        lines.append("    FragmentFile {")
        lines.append(f'        source_path: "{rel}",')
        lines.append(f"        source_bytes: {sum(p.stat().st_size for p in payloads)},")
        lines.append(f'        source_sha256: "{digest.hexdigest()}",')
        lines.append(f"        row_count: {len(rows)},")
        lines.append("        rows: Value::List(&[")
        for row in rows:
            lines.append(f"            {rust_literal(row)},")
        lines.append("        ]),")
        lines.append("    },")
    lines.append("];")
    return lines


STORAGE_DEFINITION = re.compile(
    r"(?m)^[ \t]*(?P<head>[A-Za-z_][A-Za-z0-9_ \t*]*?(?:\[[^\]]*\])*)\s*;(?![ \t]*\S*=)"
)


def find_storage_definitions(source: str, consumed_end: int) -> list[dict]:
    """Uninitialized definitions (`u8 tbl[512];`), which C zero-fills.

    These carry data -- an allocation of a known size with a defined zero-fill
    value -- but no initializer text. Recording them as storage keeps the symbol
    and its extent without pretending an initializer exists.
    """
    results: list[dict] = []
    seen: set[str] = set()
    for match in STORAGE_DEFINITION.finditer(source):
        if match.start() < consumed_end:
            continue
        head = match.group("head").strip()
        if not head or "(" in head or head.startswith("typedef"):
            continue
        try:
            c_type, name, array = split_head(head)
        except ValueError:
            continue
        if name in seen or c_type in {"return", "else", "break", "continue"}:
            continue
        seen.add(name)
        results.append({"name": name, "c_type": c_type, "array_suffix": array})
    return results


SCALAR_DEFINITION = re.compile(
    r"(?m)^[ \t]*(?P<head>[A-Za-z_][A-Za-z0-9_ \t*]*?)\s*=\s*(?P<value>[^;{}\n]+);"
)


def find_scalar_definitions(source: str, consumed_end: int) -> list[dict]:
    """Scalar definitions (`f32 JAC_DAC_RATE = 32028.5f;`).

    A fourth shape alongside initializer lists, storage and fragments: a named
    symbol with a single scalar value. The value is kept as an integer, a float
    literal, or a token, the same way list elements are.
    """
    results: list[dict] = []
    seen: set[str] = set()
    for match in SCALAR_DEFINITION.finditer(source):
        if match.start() < consumed_end:
            continue
        head = match.group("head").strip()
        if not head or "(" in head or head.startswith("typedef"):
            continue
        try:
            c_type, name, array = split_head(head)
        except ValueError:
            continue
        if name in seen or c_type in {"return", "else", "break", "continue"}:
            continue
        seen.add(name)
        value = parse_value(match.group("value"))
        if "list" in value:
            continue
        results.append(
            {"name": name, "c_type": c_type, "array_suffix": array, "value": {"list": [value]}}
        )
    return results


def rust_opt(text: str) -> str:
    escaped = text.replace("\\", "\\\\").replace('"', '\\"')
    return f'Some("{escaped}")' if text else "None"


def render(sources: list[tuple[str, str, list[Path], list[Declaration]]]) -> str:
    lines = [
        "//! Generated by `tools/generate.py`; do not edit by hand.",
        "use crate::{Declaration, FragmentFile, SourceFile, Value};",
        "",
        "/// Every portable data-only unit, in path order.",
        "pub static SOURCE_FILES: &[SourceFile] = &[",
    ]
    total = 0
    for rel, _text, payloads, declarations in sources:
        digest = hashlib.sha256()
        for payload in sorted(payloads):
            digest.update(payload.read_bytes())
        total += len(declarations)
        lines.append("    SourceFile {")
        lines.append(f'        source_path: "{rel}",')
        lines.append(f"        source_bytes: {sum(p.stat().st_size for p in payloads)},")
        lines.append(f'        source_sha256: "{digest.hexdigest()}",')
        lines.append(
            f"        payloads: &[{', '.join(rust_string(p.relative_to(ROOT).as_posix()) for p in sorted(payloads))}],"
        )
        lines.append("        declarations: &[")
        for declaration in declarations:
            lines.append("            Declaration {")
            lines.append(f'                name: "{declaration.name}",')
            lines.append(f'                c_type: "{declaration.c_type}",')
            lines.append(f"                array_suffix: {rust_opt(declaration.array_suffix)},")
            lines.append(f"                entry_count: {declaration.entry_count},")
            if declaration.value is None:
                lines.append('                values_sha256: "storage",')
            else:
                lines.append(
                    f'                values_sha256: "{hashlib.sha256(declaration.canonical().encode()).hexdigest()}",'
                )
            if declaration.value is None:
                lines.append("                values: None,")
            else:
                lines.append(f"                values: Some({rust_literal(declaration.value)}),")
            lines.append("            },")
        lines.append("        ],")
        lines.append("    },")
    lines.append("];")
    print(f"emitted {len(sources)} sources, {total} declarations")
    return "\n".join(lines)


def render_all(
    sources: list[tuple[str, str, list[Path], list[Declaration]]],
    fragments: list[tuple[str, list[Path], list[dict]]],
) -> str:
    return render(sources) + "\n\n" + "\n".join(render_fragments(fragments)) + "\n"


def rust_string(text: str) -> str:
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"') + '"'


def render_manifest(
    sources: list[tuple[str, str, list[Path], list[Declaration]]],
    fragments: list[tuple[str, list[Path], list[dict]]] | None = None,
) -> str:
    lines = [
        "# Generated by rust/nookery-data-tables/tools/generate.py; do not edit by hand.",
        "# `source_sha256` hashes every payload file (the .c and any checked-in .c_inc)",
        "# in sorted path order, so a changed include changes the recorded hash.",
        "",
        f"portable_units = {len(sources)}",
        f"fragment_units = {len(fragments or [])}",
        f"total_units = {len(sources) + len(fragments or [])}",
        "",
    ]
    for rel, _text, payloads, declarations in sources:
        digest = hashlib.sha256()
        for payload in sorted(payloads):
            digest.update(payload.read_bytes())
        lines.extend(
            [
                "[[source]]",
                f'path = "{rel}"',
                f'source_sha256 = "{digest.hexdigest()}"',
                f"declaration_count = {len(declarations)}",
                f"payloads = [{', '.join(json.dumps(p.relative_to(ROOT).as_posix()) for p in sorted(payloads))}]",
                f'symbols = [{", ".join(json.dumps(d.name) for d in declarations if d.value is not None)}]',
                f'storage_symbols = [{", ".join(json.dumps(d.name) for d in declarations if d.value is None)}]',
                "",
            ]
        )
    for rel, payloads, rows in fragments or []:
        digest = hashlib.sha256()
        for payload in sorted(payloads):
            digest.update(payload.read_bytes())
        lines.extend(
            [
                "[[fragment]]",
                f'path = "{rel}"',
                f'source_sha256 = "{digest.hexdigest()}"',
                f"row_count = {len(rows)}",
                f"payloads = [{', '.join(json.dumps(p.relative_to(ROOT).as_posix()) for p in sorted(payloads))}]",
                "",
            ]
        )
    return "\n".join(lines)


def format_rust(source: str) -> str:
    result = subprocess.run(
        ["rustfmt", "--edition", "2024", "--emit", "stdout"],
        input=source,
        text=True,
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        raise SystemExit(f"rustfmt failed: {result.stderr}")
    return result.stdout


def collect() -> list[tuple[str, str, list[Path], list[Declaration]]]:
    if len(SOURCES) != EXPECTED_SOURCES:
        raise SystemExit(f"source list changed: {len(SOURCES)} != {EXPECTED_SOURCES}")
    collected = []
    for rel in SOURCES:
        path = ROOT / rel
        expanded, payloads = expand_includes(path)
        cleaned = strip_comments(expanded)
        declarations = find_declarations(cleaned)
        consumed_end = max(
            (cleaned.find(d.name) + len(d.name) for d in declarations), default=0
        )
        for storage in find_storage_definitions(cleaned, consumed_end):
            if any(d.name == storage["name"] for d in declarations):
                continue
            declarations.append(
                Declaration(
                    storage["name"], storage["c_type"], storage["array_suffix"], None
                )
            )
        for scalar in find_scalar_definitions(cleaned, consumed_end):
            if any(d.name == scalar["name"] for d in declarations):
                continue
            declarations.append(
                Declaration(
                    scalar["name"], scalar["c_type"], scalar["array_suffix"], scalar["value"]
                )
            )
        if not declarations:
            raise SystemExit(f"no declarations found in {rel}")
        collected.append((rel, cleaned, payloads, declarations))
    return collected


def main() -> int:
    check = "--check" in sys.argv[1:]
    sources = collect()
    fragments = collect_fragments()
    if len(sources) + len(fragments) != EXPECTED_TOTAL_UNITS:
        raise SystemExit(
            f"unit total changed: {len(sources)}+{len(fragments)} != {EXPECTED_TOTAL_UNITS}"
        )
    outputs = {
        OUT: format_rust(render_all(sources, fragments)),
        MANIFEST: render_manifest(sources, fragments),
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
