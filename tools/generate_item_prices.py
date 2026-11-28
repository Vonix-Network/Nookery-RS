#!/usr/bin/env python3
"""Generate Rust item-price tables by strictly parsing the C oracle."""

from __future__ import annotations

import argparse
import hashlib
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
GENERATED = ROOT / "rust/nookery-item-data/src/generated.rs"
MANIFEST = ROOT / "rust/nookery-item-data/SOURCE_MANIFEST.toml"

# The seven price tables added after the first bounded slice.  They share the
# original slice's exact declaration shape, so they go through the same strict
# parser rather than a looser one.
PRICE_SOURCES = (
    ("src/data/item/md_price.c", "md_price_table"),
    ("src/data/item/plant_price.c", "plant_price_table"),
    ("src/data/item/insect_price.c", "insect_price_table"),
    ("src/data/item/fish_price.c", "fish_price_table"),
    ("src/data/item/food_price.c", "food_price_table"),
    ("src/data/item/binsen_price.c", "binsen_price_table"),
    ("src/data/item/carpet_price.c", "carpet_price_table"),
    ("src/data/item/cloth_price.c", "cloth_price_table"),
    ("src/data/item/diary_price.c", "diary_price_table"),
    ("src/data/item/ftr_price.c", "ftr_price_table"),
    ("src/data/item/tool_price.c", "tool_price_table"),
    ("src/data/item/wall_price.c", "wall_price_table"),
)

# The five item *list* sources.  These are not `unsigned short` at all: they hold
# `mActor_name_t` entries that mix bare hex ids, `FTR_START(...)` macro calls and
# the `EMPTY_NO` sentinel, plus interior comments and several declarations per
# file.  Recording them as source-order tokens keeps every entry and its exact
# spelling without inventing a numeric expansion for a macro this crate cannot
# evaluate against the real name table.
LIST_SOURCES = (
    "src/data/item/binsen_list.c",
    "src/data/item/carpet_list.c",
    "src/data/item/cloth_list.c",
    "src/data/item/ftr_list.c",
    "src/data/item/wall_list.c",
)

SOURCES = PRICE_SOURCES

DECLARATION = re.compile(
    r"\Aunsigned short\s+([A-Za-z_][A-Za-z0-9_]*)(?:\[(\d*)\])?\s*=\s*\{(.*)\};\s*\Z",
    re.DOTALL,
)
INTEGER = re.compile(r"\A-?[0-9]+\Z")

# Any `TYPE [storage] name[...] = { ... };` declaration in a list source.
LIST_DECLARATION = re.compile(
    r"(?m)^[ \t]*(?P<head>[A-Za-z_][A-Za-z0-9_ \t*]*?(?:\[[^\]]*\])*)\s*=\s*\{"
)


@dataclass(frozen=True)
class Table:
    path: str
    symbol: str
    declared_len: int | None
    source_bytes: int
    source_sha256: str
    values: tuple[int, ...]
    values_fnv1a64: int


@dataclass(frozen=True)
class ListEntry:
    """One item-list declaration, in source order."""

    path: str
    symbol: str
    c_type: str
    array_suffix: str
    source_sha256: str
    entries: tuple[str, ...]
    numeric: bool

    @property
    def rust_type(self) -> str:
        if not self.numeric:
            return "&[&str]"
        return "&[u8]" if self.c_type == "u8" else "&[i8]" if self.c_type == "s8" else "&[i64]"


def strip_c_comments(text: str) -> str:
    out: list[str] = []
    index = 0
    size = len(text)
    while index < size:
        if text.startswith("/*", index):
            end = text.find("*/", index + 2)
            if end < 0:
                raise ValueError("unterminated block comment")
            out.append(" ")
            index = end + 2
        elif text.startswith("//", index):
            end = text.find("\n", index + 2)
            index = size if end < 0 else end
        elif text[index] == '"':
            out.append(text[index])
            index += 1
            while index < size and text[index] != '"':
                if text[index] == "\\":
                    index += 1
                index += 1
            index += 1
        else:
            out.append(text[index])
            index += 1
    return "".join(out)


def matching_brace(text: str, open_index: int) -> int:
    depth = 0
    index = open_index
    while index < len(text):
        char = text[index]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return index
        elif char == '"':
            index += 1
            while index < len(text) and text[index] != '"':
                if text[index] == "\\":
                    index += 1
                index += 1
        index += 1
    raise ValueError(f"unclosed initializer at {open_index}")


def split_top_level_commas(body: str) -> list[str]:
    parts: list[str] = []
    current: list[str] = []
    depth = 0
    index = 0
    while index < len(body):
        char = body[index]
        if char in "{[(":
            depth += 1
        elif char in "}])":
            depth -= 1
        if char == "," and depth == 0:
            parts.append("".join(current))
            current = []
        else:
            current.append(char)
        index += 1
    parts.append("".join(current))
    return [part.strip() for part in parts if part.strip()]


def parse_list_source(relative_path: str) -> list[ListEntry]:
    path = ROOT / relative_path
    raw = path.read_bytes()
    cleaned = strip_c_comments(raw.decode("utf-8"))
    entries: list[ListEntry] = []
    consumed_to = -1
    for match in LIST_DECLARATION.finditer(cleaned):
        if match.start() < consumed_to:
            continue
        open_index = match.end() - 1
        close_index = matching_brace(cleaned, open_index)
        consumed_to = close_index + 1
        head = match.group("head").strip()
        array_suffix = ""
        suffix = re.search(r"((?:\[[^\]]*\])+)$", head)
        if suffix:
            array_suffix = suffix.group(1)
            head = head[: suffix.start()].rstrip()
        tokens = head.replace("*", " * ").split()
        symbol = tokens[-1]
        c_type = " ".join(token for token in tokens[:-1])
        body = cleaned[open_index + 1 : close_index]
        values = split_top_level_commas(body)
        if not values:
            raise ValueError(f"{relative_path}: list `{symbol}` is empty")
        # A declaration whose every entry is a plain integer is a numeric table
        # (`u8 cloth_season_cnt[] = { 32, 10, ... }`), not a symbol list.  Emitting
        # it as strings would quietly change its type.
        numeric = all(re.fullmatch(r"-?(?:0[xX][0-9a-fA-F]+|[0-9]+)[uUlL]*", value) for value in values)
        entries.append(
            ListEntry(
                path=relative_path,
                symbol=symbol,
                c_type=c_type,
                array_suffix=array_suffix,
                source_sha256=hashlib.sha256(raw).hexdigest(),
                entries=tuple(" ".join(value.split()) for value in values),
                numeric=numeric,
            )
        )
    if not entries:
        raise ValueError(f"{relative_path}: no list declarations found")
    return entries


def list_tables() -> tuple[ListEntry, ...]:
    parsed: list[ListEntry] = []
    for relative_path in LIST_SOURCES:
        parsed.extend(parse_list_source(relative_path))
    return tuple(parsed)


def fnv1a64(data: bytes) -> int:
    value = 0xCBF29CE484222325
    for byte in data:
        value ^= byte
        value = (value * 0x100000001B3) & 0xFFFFFFFFFFFFFFFF
    return value


def parse_table(relative_path: str, expected_symbol: str) -> Table:
    path = ROOT / relative_path
    raw = path.read_bytes()
    match = DECLARATION.fullmatch(raw.decode("ascii"))
    if match is None:
        raise ValueError(f"{relative_path}: not a supported unsigned-short table declaration")
    symbol, declared_len_text, body = match.groups()
    if symbol != expected_symbol:
        raise ValueError(f"{relative_path}: expected {expected_symbol}, found {symbol}")

    tokens = [token.strip() for token in body.split(",")]
    if tokens and tokens[-1] == "":
        tokens.pop()
    if not tokens or any(not INTEGER.fullmatch(token) for token in tokens):
        raise ValueError(f"{relative_path}: initializer contains a non-integer token")
    source_values = tuple(int(token) for token in tokens)
    if source_values[-1] != -1:
        raise ValueError(f"{relative_path}: missing terminating -1 sentinel")
    if -1 in source_values[:-1]:
        raise ValueError(f"{relative_path}: -1 sentinel appears before the final entry")
    if any(value < -1 or value > 0xFFFF for value in source_values):
        raise ValueError(f"{relative_path}: value outside unsigned-short range")
    values = tuple(0xFFFF if value == -1 else value for value in source_values)
    declared_len = int(declared_len_text) if declared_len_text else None
    if declared_len is not None and declared_len != len(values):
        raise ValueError(
            f"{relative_path}: declaration length {declared_len} != {len(values)} initializers"
        )
    value_bytes = b"".join(value.to_bytes(2, "little") for value in values)
    return Table(
        path=relative_path,
        symbol=symbol,
        declared_len=declared_len,
        source_bytes=len(raw),
        source_sha256=hashlib.sha256(raw).hexdigest(),
        values=values,
        values_fnv1a64=fnv1a64(value_bytes),
    )


def tables() -> tuple[Table, ...]:
    return tuple(parse_table(path, symbol) for path, symbol in SOURCES)


def rust_table_name(symbol: str) -> str:
    return symbol.upper()


def render_rust(parsed: tuple[Table, ...], lists: tuple[ListEntry, ...]) -> str:
    lines = [
        "//! Generated by tools/generate_item_prices.py; do not edit by hand.",
        "",
        "/// Exact source and generated-value metadata for one C price table.",
        "#[derive(Clone, Copy, Debug, Eq, PartialEq)]",
        "pub struct SourceManifest {",
        "    pub source_path: &'static str,",
        "    pub symbol: &'static str,",
        "    pub declared_len: Option<usize>,",
        "    pub entry_count: usize,",
        "    pub source_bytes: usize,",
        "    pub source_sha256: &'static str,",
        "    pub values_fnv1a64: u64,",
        "}",
        "",
        "/// One source-order item-list declaration (`mActor_name_t[]`).",
        "///",
        "/// Entries keep their exact C spelling: bare hex ids, `FTR_START(...)` macro",
        "/// calls and the `EMPTY_NO` sentinel all appear verbatim.  A macro call is not",
        "/// expanded here, because expanding it would require the real name table and",
        "/// would turn a symbol identity into a number this crate did not derive.",
        "#[derive(Clone, Copy, Debug, Eq, PartialEq)]",
        "pub struct ListManifest {",
        "    pub source_path: &'static str,",
        "    pub symbol: &'static str,",
        "    pub c_type: &'static str,",
        "    pub array_suffix: &'static str,",
        "    pub entry_count: usize,",
        "    pub source_sha256: &'static str,",
        "    pub entries: &'static [&'static str],",
        "    pub numeric: bool,",
        "}",
        "",
    ]
    for table in parsed:
        lines.extend(
            [
                "#[allow(non_upper_case_globals)]",
                f"pub const {table.symbol}: &[u16] = &[",
                *[f"    {value}," for value in table.values],
                "];",
                f"pub const {rust_table_name(table.symbol)}: &[u16] = {table.symbol};",
                "",
            ]
        )
    for entry in lists:
        lines.extend(
            [
                "#[allow(non_upper_case_globals)]",
                f"pub const {entry.symbol}: {entry.rust_type} = &[",
                *[
                    (f"    {value}," if entry.numeric else f'    "{value}",')
                    for value in entry.entries
                ],
                "];",
                "",
            ]
        )
    lines.extend(
        [
            "pub const SOURCE_MANIFEST: &[SourceManifest] = &[",
            *[
                "    SourceManifest {\n"
                f"        source_path: \"{table.path}\",\n"
                f"        symbol: \"{table.symbol}\",\n"
                f"        declared_len: {'Some(' + str(table.declared_len) + ')' if table.declared_len is not None else 'None'},\n"
                f"        entry_count: {len(table.values)},\n"
                f"        source_bytes: {table.source_bytes},\n"
                f"        source_sha256: \"{table.source_sha256}\",\n"
                f"        values_fnv1a64: 0x{table.values_fnv1a64:016x},\n"
                "    },"
                for table in parsed
            ],
            "];",
            "",
            "pub const LIST_MANIFEST: &[ListManifest] = &[",
            *[
                "    ListManifest {\n"
                f"        source_path: \"{entry.path}\",\n"
                f"        symbol: \"{entry.symbol}\",\n"
                f"        c_type: \"{entry.c_type}\",\n"
                f"        array_suffix: \"{entry.array_suffix}\",\n"
                f"        entry_count: {len(entry.entries)},\n"
                f"        source_sha256: \"{entry.source_sha256}\",\n"
                f"        entries: {('&[]' if entry.numeric else entry.symbol)},\n"
                f"        numeric: {str(entry.numeric).lower()},\n"
                "    },"
                for entry in lists
            ],
            "];",
            "",
        ]
    )
    return "\n".join(lines)


def render_manifest(parsed: tuple[Table, ...], lists: tuple[ListEntry, ...]) -> str:
    lines = [
        "# Generated by tools/generate_item_prices.py; do not edit by hand.",
        "# source_sha256 hashes the exact C bytes; values_fnv1a64 hashes little-endian u16 values.",
        "",
    ]
    for table in parsed:
        lines.extend(
            [
                "[[table]]",
                f'source_path = "{table.path}"',
                f'symbol = "{table.symbol}"',
                f"declared_len = {table.declared_len if table.declared_len is not None else 0}",
                f"declared_len_is_explicit = {str(table.declared_len is not None).lower()}",
                f"entry_count = {len(table.values)}",
                f"source_bytes = {table.source_bytes}",
                f'source_sha256 = "{table.source_sha256}"',
                f'values_fnv1a64 = "{table.values_fnv1a64:016x}"',
                "",
            ]
        )
    for entry in lists:
        lines.extend(
            [
                "[[list]]",
                f'source_path = "{entry.path}"',
                f'symbol = "{entry.symbol}"',
                f'c_type = "{entry.c_type}"',
                f'array_suffix = "{entry.array_suffix}"',
                f"entry_count = {len(entry.entries)}",
                f'source_sha256 = "{entry.source_sha256}"',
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
        raise RuntimeError(f"rustfmt failed: {result.stderr}")
    return result.stdout


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true", help="fail if generated files are stale")
    args = parser.parse_args()
    parsed = tables()
    lists = list_tables()
    expected = {
        GENERATED: format_rust(render_rust(parsed, lists)),
        MANIFEST: render_manifest(parsed, lists),
    }
    stale = False
    for path, content in expected.items():
        if args.check:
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
